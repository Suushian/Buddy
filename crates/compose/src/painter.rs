//! A small drawing vocabulary for Buddy's painted layers.
//!
//! Every coordinate is in logical pixels. Text is set in Segoe UI Variable (falling back to Segoe
//! UI) through DirectWrite, and shapes are drawn with Direct2D.

use crate::gfx::Gfx;
use buddy_shapes::{rect, Color, Rect};
use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    /// DirectWrite weight, 400 regular and 600 semibold are the ones Buddy uses.
    pub weight: u16,
    pub align: Align,
    pub color: Color,
}

impl TextStyle {
    pub fn new(size: f32, weight: u16, color: Color) -> Self {
        Self {
            size,
            weight,
            align: Align::Left,
            color,
        }
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }
}

type FormatKey = (u32, u16, Align);

type WidthKey = (String, u32, u16);
type TextSize = (f32, f32);

/// Fonts and stroke styles shared by every surface of one device.
pub struct Shared {
    dwrite: IDWriteFactory,
    formats: RefCell<HashMap<FormatKey, IDWriteTextFormat>>,
    round: ID2D1StrokeStyle,
    widths: RefCell<HashMap<WidthKey, TextSize>>,
}

impl Shared {
    pub(crate) fn new(factory: &ID2D1Factory1) -> Result<Self> {
        unsafe {
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 1.0,
                ..Default::default()
            };
            let round = factory
                .cast::<ID2D1Factory>()?
                .CreateStrokeStyle(&props, None)?;
            Ok(Self {
                dwrite,
                formats: RefCell::new(HashMap::new()),
                round,
                widths: RefCell::new(HashMap::new()),
            })
        }
    }

    fn format(&self, size: f32, weight: u16, align: Align) -> Result<IDWriteTextFormat> {
        let key = ((size * 100.0) as u32, weight, align);
        if let Some(format) = self.formats.borrow().get(&key) {
            return Ok(format.clone());
        }
        unsafe {
            let style = DWRITE_FONT_STYLE_NORMAL;
            let stretch = DWRITE_FONT_STRETCH_NORMAL;
            let weight = DWRITE_FONT_WEIGHT(weight as i32);
            let locale = HSTRING::from("en-us");
            let make = |family: &HSTRING| {
                self.dwrite
                    .CreateTextFormat(family, None, weight, style, stretch, size, &locale)
            };
            let format = make(&HSTRING::from("Segoe UI Variable Text"))
                .or_else(|_| make(&HSTRING::from("Segoe UI")))?;
            format.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let ellipsis = self.dwrite.CreateEllipsisTrimmingSign(&format)?;
            format.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                },
                &ellipsis,
            )?;
            self.formats.borrow_mut().insert(key, format.clone());
            Ok(format)
        }
    }

    /// Width and height of one line of text.
    pub fn measure(&self, text: &str, size: f32, weight: u16) -> (f32, f32) {
        let key = (text.to_owned(), (size * 100.0) as u32, weight);
        if let Some(size) = self.widths.borrow().get(&key) {
            return *size;
        }
        let mut metrics = DWRITE_TEXT_METRICS::default();
        let measured = (|| -> Result<()> {
            unsafe {
                let format = self.format(size, weight, Align::Left)?;
                let wide: Vec<u16> = text.encode_utf16().collect();
                let layout = self.dwrite.CreateTextLayout(&wide, &format, 1e5, 1e5)?;
                layout.GetMetrics(&mut metrics)?;
                Ok(())
            }
        })();
        let size = if measured.is_ok() {
            (metrics.widthIncludingTrailingWhitespace, metrics.height)
        } else {
            (0.0, 0.0)
        };
        let mut widths = self.widths.borrow_mut();
        if widths.len() >= 1024 {
            widths.clear();
        }
        widths.insert(key, size);
        size
    }
}

/// An RGBA image in main memory, uploaded to the device once per rendering generation.
///
/// Pixels are premultiplied BGRA, exactly as WIC (with `Premultiplied` alpha mode) and the
/// offscreen painter produce them.
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    bgra: Vec<u8>,
    uploaded: RefCell<Option<(u64, ID2D1Bitmap1)>>,
}

impl Bitmap {
    pub fn new(w: u32, h: u32, bgra: Vec<u8>) -> Rc<Self> {
        assert_eq!(bgra.len(), (w * h * 4) as usize, "bitmap pixel count");
        Rc::new(Self {
            w,
            h,
            bgra,
            uploaded: RefCell::new(None),
        })
    }

    fn upload(&self, dc: &ID2D1DeviceContext, generation: u64) -> Result<ID2D1Bitmap1> {
        if let Some((at, bitmap)) = self.uploaded.borrow().as_ref() {
            if *at == generation {
                return Ok(bitmap.clone());
            }
        }
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        let bitmap = unsafe {
            dc.CreateBitmap(
                D2D_SIZE_U {
                    width: self.w,
                    height: self.h,
                },
                Some(self.bgra.as_ptr().cast()),
                self.w * 4,
                &props,
            )?
        };
        *self.uploaded.borrow_mut() = Some((generation, bitmap.clone()));
        Ok(bitmap)
    }
}

fn to_d2d(color: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: color.r,
        g: color.g,
        b: color.b,
        a: color.a,
    }
}

fn to_rect(area: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: area.x,
        top: area.y,
        right: area.right(),
        bottom: area.bottom(),
    }
}

fn point(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

pub struct Painter<'a> {
    dc: &'a ID2D1DeviceContext,
    gfx: &'a Gfx,
    pub scale: f32,
    pub size: (f32, f32),
    mirrored: bool,
}

impl<'a> Painter<'a> {
    pub(crate) fn new(
        dc: &'a ID2D1DeviceContext,
        gfx: &'a Gfx,
        base: Matrix3x2,
        scale: f32,
        size: (f32, f32),
    ) -> Self {
        unsafe {
            dc.SetTransform(&base);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
        Self {
            dc,
            gfx,
            scale,
            size,
            mirrored: false,
        }
    }

    pub fn area(&self) -> Rect {
        rect(0.0, 0.0, self.size.0, self.size.1)
    }

    pub fn shared(&self) -> &'a Shared {
        &self.gfx.shared
    }

    /// Draws what follows from the right edge to the left, for right-to-left layouts.
    pub fn set_mirrored(&mut self, on: bool) {
        self.mirrored = on;
    }

    /// Maps a rectangle from the current reading direction to the physical surface.
    pub fn physical(&self, area: Rect) -> Rect {
        if self.mirrored {
            area.mirror(self.size.0)
        } else {
            area
        }
    }

    fn x(&self, value: f32) -> f32 {
        if self.mirrored {
            self.size.0 - value
        } else {
            value
        }
    }

    fn brush(&self, color: Color) -> Option<ID2D1SolidColorBrush> {
        if color.a <= 0.0 {
            return None;
        }
        unsafe { self.dc.CreateSolidColorBrush(&to_d2d(color), None).ok() }
    }

    fn path(&self, points: &[(f32, f32)], closed: bool) -> Option<ID2D1PathGeometry> {
        let first = *points.first()?;
        let geometry: ID2D1PathGeometry =
            unsafe { self.gfx.factory.CreatePathGeometry().ok()?.cast().ok()? };
        let sink = unsafe { geometry.Open().ok()? };
        unsafe {
            sink.BeginFigure(point(self.x(first.0), first.1), D2D1_FIGURE_BEGIN_FILLED);
            let rest: Vec<Vector2> = points[1..]
                .iter()
                .map(|&(x, y)| point(self.x(x), y))
                .collect();
            if !rest.is_empty() {
                sink.AddLines(&rest);
            }
            sink.EndFigure(if closed {
                D2D1_FIGURE_END_CLOSED
            } else {
                D2D1_FIGURE_END_OPEN
            });
            let _ = sink.Close();
        }
        Some(geometry)
    }

    /// Fills a rectangle with rounded corners. `radius` is clamped to half the shorter side.
    pub fn fill(&self, area: Rect, radius: f32, color: Color) {
        if area.w <= 0.0 || area.h <= 0.0 {
            return;
        }
        let Some(brush) = self.brush(color) else {
            return;
        };
        let area = self.physical(area);
        let radius = radius.max(0.0).min(area.w / 2.0).min(area.h / 2.0);
        let rounded = D2D1_ROUNDED_RECT {
            rect: to_rect(area),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.dc.FillRoundedRectangle(&rounded, &brush);
        }
    }

    /// Outlines a rectangle with rounded corners.
    pub fn stroke(&self, area: Rect, radius: f32, width: f32, color: Color) {
        if area.w <= 0.0 || area.h <= 0.0 || width <= 0.0 {
            return;
        }
        let Some(brush) = self.brush(color) else {
            return;
        };
        let area = self.physical(area);
        let radius = radius.max(0.0).min(area.w / 2.0).min(area.h / 2.0);
        let rounded = D2D1_ROUNDED_RECT {
            rect: to_rect(area),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.dc
                .DrawRoundedRectangle(&rounded, &brush, width, &self.gfx.shared.round);
        }
    }

    pub fn circle(&self, cx: f32, cy: f32, radius: f32, color: Color) {
        if radius <= 0.0 {
            return;
        }
        let Some(brush) = self.brush(color) else {
            return;
        };
        let ellipse = D2D1_ELLIPSE {
            point: Vector2 {
                X: self.x(cx),
                Y: cy,
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.dc.FillEllipse(&ellipse, &brush);
        }
    }

    pub fn ring(&self, cx: f32, cy: f32, radius: f32, width: f32, color: Color) {
        if radius <= 0.0 || width <= 0.0 {
            return;
        }
        let Some(brush) = self.brush(color) else {
            return;
        };
        let ellipse = D2D1_ELLIPSE {
            point: Vector2 {
                X: self.x(cx),
                Y: cy,
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.dc
                .DrawEllipse(&ellipse, &brush, width, &self.gfx.shared.round);
        }
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: Color) {
        if width <= 0.0 {
            return;
        }
        let Some(brush) = self.brush(color) else {
            return;
        };
        unsafe {
            self.dc.DrawLine(
                point(self.x(x1), y1),
                point(self.x(x2), y2),
                &brush,
                width,
                &self.gfx.shared.round,
            );
        }
    }

    /// Fills a closed polygon.
    pub fn polygon(&self, points: &[(f32, f32)], color: Color) {
        if points.len() < 3 {
            return;
        }
        let Some(brush) = self.brush(color) else {
            return;
        };
        let Some(geometry) = self.path(points, true) else {
            return;
        };
        unsafe {
            self.dc.FillGeometry(&geometry, &brush, None::<&ID2D1Brush>);
        }
    }

    /// Draws an open or closed polyline with round joins and caps.
    pub fn polyline(&self, points: &[(f32, f32)], width: f32, color: Color, closed: bool) {
        if points.len() < 2 || width <= 0.0 {
            return;
        }
        let Some(brush) = self.brush(color) else {
            return;
        };
        let Some(geometry) = self.path(points, closed) else {
            return;
        };
        unsafe {
            self.dc
                .DrawGeometry(&geometry, &brush, width, &self.gfx.shared.round);
        }
    }

    pub fn triangle(&self, a: (f32, f32), b: (f32, f32), c: (f32, f32), color: Color) {
        self.polygon(&[a, b, c], color);
    }

    /// One line of text inside `area`, vertically centred. Text that does not fit is cut with an
    /// ellipsis according to `style.align`.
    pub fn text(&self, text: &str, area: Rect, style: TextStyle) {
        if text.is_empty() || area.w <= 0.0 || area.h <= 0.0 {
            return;
        }
        let Some(brush) = self.brush(style.color) else {
            return;
        };
        let format = match self
            .gfx
            .shared
            .format(style.size, style.weight, style.align)
        {
            Ok(format) => format,
            Err(_) => return,
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let layout = match unsafe {
            self.gfx
                .shared
                .dwrite
                .CreateTextLayout(&wide, &format, area.w, area.h)
        } {
            Ok(layout) => layout,
            Err(_) => return,
        };
        let area = self.physical(area);
        unsafe {
            self.dc.DrawTextLayout(
                point(area.x, area.y),
                &layout,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    }

    /// Draws an image into `area` with rounded corners. The image is scaled to fill the whole
    /// area (its aspect ratio is not preserved by the painter; the caller picks the rectangle).
    pub fn image(&self, bitmap: &Rc<Bitmap>, area: Rect, radius: f32, opacity: f32) {
        if area.w <= 0.0 || area.h <= 0.0 || opacity <= 0.0 {
            return;
        }
        let bitmap = match bitmap.upload(self.dc, self.gfx.generation()) {
            Ok(bitmap) => bitmap,
            Err(_) => return,
        };
        let area = self.physical(area);
        let radius = radius.max(0.0).min(area.w / 2.0).min(area.h / 2.0);
        unsafe {
            let geometry = self
                .gfx
                .factory
                .CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                    rect: to_rect(area),
                    radiusX: radius,
                    radiusY: radius,
                })
                .ok();
            let mask = geometry
                .as_ref()
                .and_then(|geometry| geometry.cast::<ID2D1Geometry>().ok());
            let layer = if mask.is_some() {
                let params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: to_rect(area),
                    geometricMask: ManuallyDrop::new(mask),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2 {
                        M11: 1.0,
                        M12: 0.0,
                        M21: 0.0,
                        M22: 1.0,
                        M31: 0.0,
                        M32: 0.0,
                    },
                    opacity: 1.0,
                    opacityBrush: ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                match self.dc.CreateLayer(None) {
                    Ok(layer) => {
                        self.dc.PushLayer(&params, &layer);
                        Some(layer)
                    }
                    Err(_) => None,
                }
            } else {
                None
            };
            self.dc.DrawBitmap(
                &bitmap,
                Some(&to_rect(area)),
                opacity,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
            if layer.is_some() {
                self.dc.PopLayer();
            }
        }
    }

    /// A row of rounded vertical bars, the heights given as fractions of `area.h`.
    pub fn wave(&self, area: Rect, heights: &[f32], color: Color) {
        let count = heights.len();
        if count == 0 || area.w <= 0.0 || area.h <= 0.0 {
            return;
        }
        let step = area.w / count as f32;
        let bar = (step * 0.62).clamp(1.0, 4.0);
        let radius = bar / 2.0;
        for (i, &height) in heights.iter().enumerate() {
            let fraction = height.clamp(0.0, 1.0);
            let bar_height = (area.h * (0.18 + 0.82 * fraction)).max(bar);
            let x = area.x + i as f32 * step + (step - bar) / 2.0;
            let y = area.y + (area.h - bar_height) / 2.0;
            self.fill(rect(x, y, bar, bar_height), radius, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance_at(pixels: &[u8], w: u32, x: u32, y: u32) -> (u8, u8, u8, u8) {
        let i = ((y * w + x) * 4) as usize;
        (pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3])
    }

    #[test]
    fn wave_bars_stay_inside_their_area() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
        }
        let gfx = Gfx::new().expect("graphics");
        let (w, h) = (64u32, 24u32);
        let pixels = gfx
            .offscreen(w, h, 1.0, |p| {
                p.wave(
                    rect(4.0, 2.0, 56.0, 20.0),
                    &[0.0, 0.5, 1.0, 0.25, 0.75],
                    Color::WHITE,
                );
            })
            .unwrap();
        // Nothing is painted outside the wave area.
        assert_eq!(luminance_at(&pixels, w, 0, 0).3, 0);
        assert_eq!(luminance_at(&pixels, w, w - 1, h - 1).3, 0);
        // The middle bar reaches near the top and bottom of the wave area.
        assert!(luminance_at(&pixels, w, 31, 3).3 > 200);
        assert!(luminance_at(&pixels, w, 31, 20).3 > 200);
    }

    #[test]
    fn text_and_icons_paint_pixels() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
        }
        let gfx = Gfx::new().expect("graphics");
        let (w, h) = (120u32, 36u32);
        let pixels = gfx
            .offscreen(w, h, 1.0, |p| {
                let area = rect(0.0, 0.0, w as f32, h as f32);
                p.fill(area, 18.0, Color::BLACK);
                p.text(
                    "12:34",
                    rect(10.0, 0.0, 80.0, 36.0),
                    TextStyle::new(15.0, 600, Color::WHITE),
                );
                p.triangle((94.0, 12.0), (94.0, 24.0), (104.0, 18.0), Color::WHITE);
                p.line(108.0, 12.0, 108.0, 24.0, 2.0, Color::WHITE);
            })
            .unwrap();
        let bright = pixels
            .chunks_exact(4)
            .filter(|p| p[0] > 180 && p[1] > 180 && p[2] > 180)
            .count();
        assert!(bright > 40, "only {bright} bright pixels");
    }

    #[test]
    fn bitmaps_draw_with_rounded_corners() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
        }
        let gfx = Gfx::new().expect("graphics");
        let (w, h) = (16u32, 16u32);
        let image = Bitmap::new(w, h, vec![0x20; (w * h * 4) as usize]);
        let pixels = gfx
            .offscreen(40, 40, 1.0, |p| {
                p.image(&image, rect(12.0, 12.0, 16.0, 16.0), 8.0, 1.0);
            })
            .unwrap();
        assert_eq!(luminance_at(&pixels, 40, 20, 20).3, 0x20);
        assert_eq!(luminance_at(&pixels, 40, 12, 12).3, 0);
        assert_eq!(luminance_at(&pixels, 40, 0, 0).3, 0);
    }
}
