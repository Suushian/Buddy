//! Shared graphics devices and painted layers.
//!
//! Painting happens on the CPU with Direct2D on WARP. A layer is painted once and then lives in
//! the compositor as a surface, so moving it costs the graphics card nothing extra.

use crate::painter::{Painter, Shared};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use windows::core::*;
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::{HMODULE, POINT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Composition::{
    ICompositionDrawingSurfaceInterop, ICompositionGraphicsDeviceInterop, ICompositorInterop,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
};
use windows::UI::Composition::{
    CompositionDrawingSurface, CompositionGraphicsDevice, CompositionStretch,
    CompositionSurfaceBrush, Compositor, SpriteVisual,
};
use windows_numerics::{Matrix3x2, Vector2};

/// Creates the dispatcher queue the compositor needs on the calling thread.
///
/// The controller is owned by [`Gfx`] and must be dropped while the thread is still running, not
/// during thread teardown, or Windows fail-fasts the process.
fn make_dispatcher_queue() -> Result<DispatcherQueueController> {
    let options = DispatcherQueueOptions {
        dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
        threadType: DQTYPE_THREAD_CURRENT,
        apartmentType: DQTAT_COM_NONE,
    };
    unsafe { CreateDispatcherQueueController(options) }
}

/// Devices shared by every piece of one Buddy window.
pub struct Gfx {
    pub compositor: Compositor,
    pub factory: ID2D1Factory1,
    pub shared: Rc<Shared>,
    device: RefCell<ID2D1Device>,
    d3d: RefCell<ID3D11Device>,
    graphics: CompositionGraphicsDevice,
    /// Bumped whenever the rendering device is replaced, so old surfaces are known to be stale.
    generation: Cell<u64>,
    /// Declared last so it is dropped after every compositor object that uses it.
    _queue: DispatcherQueueController,
}

impl Gfx {
    /// Creates the compositor, the Direct2D factory and a WARP rendering device.
    ///
    /// The calling thread must have COM initialised. No window is needed: layers, glass and
    /// offscreen painting all work without one.
    pub fn new() -> Result<Rc<Self>> {
        let queue = make_dispatcher_queue()?;
        unsafe {
            let compositor = Compositor::new()?;
            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let shared = Rc::new(Shared::new(&factory)?);
            let d3d = make_d3d_device()?;
            let device = factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
            let graphics = compositor
                .cast::<ICompositorInterop>()?
                .CreateGraphicsDevice(&device)?;
            Ok(Rc::new(Self {
                compositor,
                factory,
                shared,
                device: RefCell::new(device),
                d3d: RefCell::new(d3d),
                graphics,
                generation: Cell::new(1),
                _queue: queue,
            }))
        }
    }

    /// Which generation of the rendering device surfaces must be painted with.
    pub fn generation(&self) -> u64 {
        self.generation.get()
    }

    /// Replaces the rendering device after a driver reset. Returns whether it was replaced and
    /// every surface must be repainted.
    pub fn recover(&self) -> bool {
        unsafe {
            if self.d3d.borrow().GetDeviceRemovedReason().is_ok() {
                return false;
            }
            let rebuilt = (|| -> Result<()> {
                let d3d = make_d3d_device()?;
                let device = self.factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
                self.graphics
                    .cast::<ICompositionGraphicsDeviceInterop>()?
                    .SetRenderingDevice(&device)?;
                *self.d3d.borrow_mut() = d3d;
                *self.device.borrow_mut() = device;
                Ok(())
            })();
            if rebuilt.is_ok() {
                self.generation.set(self.generation.get() + 1);
            }
            rebuilt.is_ok()
        }
    }

    /// Returns cached video memory when nothing is visible.
    pub fn trim(&self) {
        unsafe {
            self.device.borrow().ClearResources(0);
            if let Ok(dxgi) = self
                .d3d
                .borrow()
                .cast::<windows::Win32::Graphics::Dxgi::IDXGIDevice3>()
            {
                dxgi.Trim();
            }
        }
    }

    /// Creates a sprite visual backed by a surface this crate can paint into.
    pub fn layer(self: &Rc<Self>) -> Result<Layer> {
        Ok(Layer {
            visual: self.compositor.CreateSpriteVisual()?,
            brush: self.compositor.CreateSurfaceBrush()?,
            gfx: self.clone(),
            surface: RefCell::new(None),
            size: Cell::new((0, 0)),
            painted: Cell::new(0),
        })
    }

    /// Paints into memory instead of a compositor surface. The result is premultiplied BGRA,
    /// `w * h * 4` bytes, in logical pixels at `scale`.
    pub fn offscreen(
        &self,
        w: u32,
        h: u32,
        scale: f32,
        draw: impl FnOnce(&mut Painter),
    ) -> Result<Vec<u8>> {
        unsafe {
            let dc = self
                .device
                .borrow()
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let target_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                ..Default::default()
            };
            let size = D2D_SIZE_U {
                width: w,
                height: h,
            };
            let target = dc.CreateBitmap(size, None, 0, &target_props)?;
            let read_props = D2D1_BITMAP_PROPERTIES1 {
                bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..target_props
            };
            let readback = dc.CreateBitmap(size, None, 0, &read_props)?;

            dc.SetTarget(&target);
            dc.BeginDraw();
            dc.Clear(None);
            let base = Matrix3x2 {
                M11: scale,
                M12: 0.0,
                M21: 0.0,
                M22: scale,
                M31: 0.0,
                M32: 0.0,
            };
            let mut painter =
                Painter::new(&dc, self, base, scale, (w as f32 / scale, h as f32 / scale));
            draw(&mut painter);
            dc.EndDraw(None, None)?;

            readback.CopyFromBitmap(None, &target, None)?;
            let mapped = readback.Map(D2D1_MAP_OPTIONS_READ)?;
            let mut out = vec![0u8; (w * h * 4) as usize];
            for y in 0..h as usize {
                let src = std::slice::from_raw_parts(
                    mapped.bits.add(y * mapped.pitch as usize),
                    w as usize * 4,
                );
                out[y * w as usize * 4..(y + 1) * w as usize * 4].copy_from_slice(src);
            }
            readback.Unmap()?;
            Ok(out)
        }
    }
}

/// WARP first: a page is painted once, and a software device avoids waking a laptop's card.
fn make_d3d_device() -> Result<ID3D11Device> {
    unsafe {
        let mut device = None;
        let mut last = Error::empty();
        for kind in [D3D_DRIVER_TYPE_WARP, D3D_DRIVER_TYPE_HARDWARE] {
            let result = D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            );
            match result {
                Ok(()) => return Ok(device.expect("D3D11CreateDevice returned no device")),
                Err(error) => last = error,
            }
        }
        Err(last)
    }
}

/// A painted piece of interface: one sprite visual and one compositor surface.
pub struct Layer {
    pub visual: SpriteVisual,
    brush: CompositionSurfaceBrush,
    gfx: Rc<Gfx>,
    surface: RefCell<Option<CompositionDrawingSurface>>,
    size: Cell<(i32, i32)>,
    painted: Cell<u64>,
}

impl Layer {
    /// Paints `w`×`h` logical pixels at `scale`. The surface is recreated only when its pixel
    /// size changes.
    pub fn paint(&self, w: f32, h: f32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        let px = (
            (w * scale).ceil().max(1.0) as i32,
            (h * scale).ceil().max(1.0) as i32,
        );
        unsafe {
            let mut slot = self.surface.borrow_mut();
            if slot.is_none() {
                let surface = self.gfx.graphics.CreateDrawingSurface(
                    Size {
                        Width: px.0 as f32,
                        Height: px.1 as f32,
                    },
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    DirectXAlphaMode::Premultiplied,
                )?;
                self.brush.SetSurface(&surface)?;
                self.brush.SetStretch(CompositionStretch::None)?;
                self.brush.SetHorizontalAlignmentRatio(0.0)?;
                self.brush.SetVerticalAlignmentRatio(0.0)?;
                self.visual.SetBrush(&self.brush)?;
                *slot = Some(surface);
                self.size.set(px);
            }

            let interop: ICompositionDrawingSurfaceInterop =
                slot.as_ref().expect("surface was just created").cast()?;
            if self.size.get() != px {
                interop.Resize(SIZE { cx: px.0, cy: px.1 })?;
                self.size.set(px);
            }
            self.visual.SetSize(Vector2 {
                X: px.0 as f32,
                Y: px.1 as f32,
            })?;

            let mut offset = POINT::default();
            let dc: ID2D1DeviceContext = interop.BeginDraw(None, &mut offset)?;
            dc.SetDpi(96.0, 96.0);
            let base = Matrix3x2 {
                M11: scale,
                M12: 0.0,
                M21: 0.0,
                M22: scale,
                M31: offset.x as f32,
                M32: offset.y as f32,
            };
            dc.SetTransform(&base);
            dc.Clear(None);
            let mut painter = Painter::new(&dc, &self.gfx, base, scale, (w, h));
            draw(&mut painter);
            interop.EndDraw()?;
            self.painted.set(self.gfx.generation());
            Ok(())
        }
    }

    /// Lets the surface scale with its visual instead of staying at its painted pixel size.
    pub fn stretch(&self) -> Result<()> {
        self.brush.SetStretch(CompositionStretch::Fill)
    }

    /// Whether the rendering device changed since this layer was painted.
    pub fn stale(&self) -> bool {
        self.painted.get() != self.gfx.generation()
    }

    pub fn brush(&self) -> &CompositionSurfaceBrush {
        &self.brush
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use buddy_shapes::{rect, Color};

    #[test]
    fn offscreen_paints_a_rounded_capsule() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
        }
        let gfx = Gfx::new().expect("compositor and WARP device");
        let w = 120u32;
        let h = 36u32;
        let pixels = gfx
            .offscreen(w, h, 1.0, |p| {
                p.fill(rect(0.0, 0.0, w as f32, h as f32), 18.0, Color::WHITE);
            })
            .expect("offscreen paint");
        assert_eq!(pixels.len(), (w * h * 4) as usize);
        let at = |x: u32, y: u32| pixels[((y * w + x) * 4) as usize];
        // Premultiplied BGRA: white is 255 in every channel.
        assert_eq!(at(w / 2, h / 2), 255);
        // The rounded corners stay transparent.
        assert_eq!(at(0, 0), 0);
        assert_eq!(at(w - 1, h - 1), 0);
        // The straight edge of the capsule is opaque.
        assert!(at(w / 2, 0) > 200);
    }

    #[test]
    fn layer_paints_through_the_compositor_surface() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
        }
        let gfx = Gfx::new().expect("graphics");
        let layer = gfx.layer().expect("layer");
        layer
            .paint(40.0, 20.0, 1.0, |p| {
                p.fill(rect(0.0, 0.0, 40.0, 20.0), 6.0, Color::WHITE);
            })
            .expect("paint");
        assert!(!layer.stale());
        assert_eq!(layer.visual.Size().expect("size").X, 40.0);
    }
}
