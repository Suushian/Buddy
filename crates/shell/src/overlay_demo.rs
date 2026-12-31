//! A working preview of the overlay: `buddy --demo-overlay`.
//!
//! The compact capsule shows a clock; resting the pointer on it or clicking opens the
//! extended preview. Leaving closes it, clicking outside closes it, and the tray icon
//! offers Show and Quit.

use buddy_compose::{Align, Backdrop, Gfx, Glass, GlassStyle, Layer, Shape, TextStyle};
use buddy_core::{Input, State, View};
use buddy_motion::Motion;
use buddy_platform::{
    dpi, HitArea, Instance, Overlay, OverlayEvent, OverlayOptions, Tray, TrayCommand, TrayEvent,
};
use buddy_shapes::{rect, rgb, Palette};
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PostQuitMessage, TranslateMessage, MSG,
};
use windows::UI::Composition::ContainerVisual;

const OVERLAY: (f32, f32) = (360.0, 200.0);
const MARGIN_TOP: f32 = 6.0;

/// `x`, `y`, `w`, `h`, radius in logical pixels.
const COMPACT: (f32, f32, f32, f32, f32) = (120.0, 8.0, 120.0, 36.0, 18.0);
const EXTENDED: (f32, f32, f32, f32, f32) = (20.0, 8.0, 320.0, 150.0, 26.0);
const ACCENT: u32 = 0x6c8cff;

fn hit_for(view: View) -> HitArea {
    let (x, y, w, h, r) = if view.extended() { EXTENDED } else { COMPACT };
    HitArea::new(x, y, w, h, r)
}

fn shape_for(view: View, scale: f32) -> Shape {
    let (x, y, w, h, r) = if view.extended() { EXTENDED } else { COMPACT };
    Shape::new(x * scale, y * scale, w * scale, h * scale, r * scale)
}

fn attach(gfx: &Rc<Gfx>, hwnd: windows::Win32::Foundation::HWND) -> Result<ContainerVisual> {
    unsafe {
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let target = gfx
            .compositor
            .cast::<ICompositorDesktopInterop>()?
            .CreateDesktopWindowTarget(hwnd, false)?;
        let root = gfx.compositor.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        Ok(root)
    }
}

struct Preview {
    gfx: Rc<Gfx>,
    glass: Glass,
    compact: Layer,
    extended: Layer,
    palette: Palette,
}

impl Preview {
    fn new(overlay: &Overlay) -> Result<Self> {
        let gfx = Gfx::new()?;
        let root = attach(&gfx, overlay.hwnd())?;
        let scale = overlay.scale();
        let palette = Palette::new(true, rgb(ACCENT), 0.62);

        let overlay_size = (OVERLAY.0 * scale, OVERLAY.1 * scale);
        let style = GlassStyle::new(&gfx, Backdrop::Live, scale, 0.65)?;
        let glass = Glass::new(&gfx, overlay_size)?;
        glass.style(&style, &palette)?;

        let compact = gfx.layer()?;
        let extended = gfx.layer()?;
        paint_compact(&compact, scale, &palette)?;
        paint_extended(&extended, scale, &palette)?;
        glass.content.Children()?.InsertAtTop(&compact.visual)?;
        glass.content.Children()?.InsertAtTop(&extended.visual)?;
        glass.show()?;
        root.Children()?.InsertAtTop(&glass.root)?;

        Ok(Self {
            gfx,
            glass,
            compact,
            extended,
            palette,
        })
    }

    fn show_view(&mut self, view: View, scale: f32, motion: &Motion, animate: bool) -> Result<()> {
        let shape = shape_for(view, scale);
        if animate {
            let spring = if view.extended() {
                motion.open()
            } else {
                motion.close()
            };
            self.glass.move_to(shape, spring)?;
        } else {
            self.glass.set_shape(shape)?;
        }
        self.compact.visual.SetIsVisible(!view.extended())?;
        self.extended.visual.SetIsVisible(view.extended())?;
        Ok(())
    }

    fn repaint(&mut self, scale: f32) -> Result<()> {
        paint_compact(&self.compact, scale, &self.palette)?;
        paint_extended(&self.extended, scale, &self.palette)?;
        self.glass
            .resize_overlay(OVERLAY.0 * scale, OVERLAY.1 * scale)?;
        let style = GlassStyle::new(&self.gfx, Backdrop::Live, scale, 0.65)?;
        self.glass.style(&style, &self.palette)?;
        Ok(())
    }
}

fn paint_compact(layer: &Layer, scale: f32, palette: &Palette) -> Result<()> {
    layer.paint(120.0, 36.0, scale, |p| {
        p.text(
            "12:34",
            rect(0.0, 7.0, 120.0, 24.0),
            TextStyle::new(16.0, 600, palette.text).align(Align::Center),
        );
    })
}

fn paint_extended(layer: &Layer, scale: f32, palette: &Palette) -> Result<()> {
    layer.paint(320.0, 150.0, scale, |p| {
        let art = rect(16.0, 14.0, 56.0, 56.0);
        p.fill(art, 12.0, palette.accent);
        p.circle(44.0, 42.0, 13.0, palette.on_accent.alpha(0.22));
        p.polygon(
            &[(39.0, 34.0), (39.0, 50.0), (53.0, 42.0)],
            palette.on_accent,
        );

        p.text(
            "Midnight City",
            rect(84.0, 14.0, 220.0, 24.0),
            TextStyle::new(15.5, 600, palette.text),
        );
        p.text(
            "M83",
            rect(84.0, 40.0, 220.0, 20.0),
            TextStyle::new(12.0, 400, palette.dim),
        );

        let bars = [
            0.18, 0.42, 0.72, 0.95, 0.55, 0.30, 0.62, 0.88, 0.46, 0.22, 0.38, 0.70, 1.0, 0.66,
            0.34, 0.52, 0.80, 0.58, 0.26, 0.44, 0.74, 0.92, 0.60, 0.36, 0.50, 0.82, 0.64, 0.28,
            0.46, 0.56, 0.32,
        ];
        p.wave(rect(16.0, 78.0, 288.0, 18.0), &bars, palette.accent);

        let progress = rect(16.0, 102.0, 288.0, 4.0);
        p.fill(progress, 2.0, palette.track);
        p.fill(rect(16.0, 102.0, 288.0 * 0.38, 4.0), 2.0, palette.accent);

        let cy = 126.0;
        let prev_cx = 112.0;
        p.fill(rect(prev_cx - 9.0, cy - 6.0, 2.5, 12.0), 1.2, palette.text);
        p.polygon(
            &[
                (prev_cx + 8.0, cy - 6.0),
                (prev_cx + 8.0, cy + 6.0),
                (prev_cx - 3.0, cy),
            ],
            palette.text,
        );
        let play_cx = 160.0;
        p.circle(play_cx, cy, 15.0, palette.raised);
        p.polygon(
            &[
                (play_cx - 4.0, cy - 7.0),
                (play_cx - 4.0, cy + 7.0),
                (play_cx + 7.0, cy),
            ],
            palette.text,
        );
        let next_cx = 208.0;
        p.polygon(
            &[
                (next_cx - 8.0, cy - 6.0),
                (next_cx - 8.0, cy + 6.0),
                (next_cx + 3.0, cy),
            ],
            palette.text,
        );
        p.fill(rect(next_cx + 6.5, cy - 6.0, 2.5, 12.0), 1.2, palette.text);
    })
}

/// Opens the demo overlay and runs its message loop until Quit in the tray menu.
pub fn run() -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    dpi::enable_per_monitor_v2()?;
    let Some(_instance) = Instance::acquire()? else {
        println!("buddy is already running");
        return Ok(());
    };

    let mut overlay = Overlay::new(OverlayOptions {
        width: OVERLAY.0,
        height: OVERLAY.1,
        margin_top: MARGIN_TOP,
    })?;
    let mut preview = Preview::new(&overlay)?;
    let mut state = State::new();
    let motion = Motion::default();
    let mut view = state.view();
    preview.show_view(view, overlay.scale(), &motion, false)?;
    overlay.set_hit_area(hit_for(view))?;
    overlay.show()?;
    let tray = Tray::new()?;

    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }

        while let Some(event) = overlay.poll() {
            match event {
                OverlayEvent::Hover(hovered) => {
                    state.apply(Input::Hover(hovered));
                }
                OverlayEvent::Click => {
                    state.apply(Input::Click);
                }
                OverlayEvent::OutsideClick => {
                    state.apply(Input::OutsideClick);
                }
                OverlayEvent::ScaleChanged(scale) => {
                    preview.repaint(scale)?;
                    view = state.view();
                    preview.show_view(view, scale, &motion, false)?;
                    overlay.set_hit_area(hit_for(view))?;
                }
            }
        }

        while let Some(event) = tray.poll() {
            match event {
                TrayEvent::Activate | TrayEvent::Command(TrayCommand::Show) => {
                    overlay.show()?;
                }
                TrayEvent::Command(TrayCommand::Quit) => unsafe {
                    PostQuitMessage(0);
                },
            }
        }

        let next = state.view();
        if next != view {
            view = next;
            let scale = overlay.scale();
            preview.show_view(view, scale, &motion, true)?;
            overlay.set_hit_area(hit_for(view))?;
            overlay.set_extended(view.extended())?;
        }
    }

    drop(tray);
    Ok(())
}
