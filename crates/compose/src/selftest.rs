//! Checks the compositor stack without showing a window.
//!
//! `buddy --selftest` runs this on a real Windows desktop: it creates the graphics devices,
//! paints offscreen, paints a compositor surface and builds a styled piece of glass. Each check
//! that passes is named in the returned list; the first failure is returned as text.

use crate::gfx::Gfx;
use crate::glass::{Backdrop, Glass, GlassStyle, Shape};
use crate::painter::TextStyle;
use buddy_motion::Spring;
use buddy_shapes::{rect, Color, Palette};
use std::time::Instant;

pub fn run() -> Result<Vec<&'static str>, String> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let gfx = Gfx::new().map_err(|e| format!("compositor and WARP device: {e}"))?;
    let mut passed = vec!["compositor and WARP device"];

    check_capsule(&gfx)?;
    passed.push("offscreen rounded capsule");
    check_text(&gfx)?;
    passed.push("offscreen text and wave");
    check_bitmap(&gfx)?;
    passed.push("offscreen bitmap with rounded corners");
    check_surface(&gfx)?;
    passed.push("compositor surface layer");
    check_glass(&gfx)?;
    passed.push("glass property set, expressions and spring");
    Ok(passed)
}

fn check_capsule(gfx: &Gfx) -> Result<(), String> {
    let (w, h) = (120u32, 36u32);
    let pixels = gfx
        .offscreen(w, h, 1.0, |p| {
            p.fill(rect(0.0, 0.0, w as f32, h as f32), 18.0, Color::WHITE);
        })
        .map_err(|e| format!("offscreen capsule: {e}"))?;
    let at = |x: u32, y: u32| pixels[((y * w + x) * 4 + 3) as usize];
    if at(w / 2, h / 2) != 255 {
        return Err("capsule centre is not opaque".into());
    }
    if at(0, 0) != 0 || at(w - 1, h - 1) != 0 {
        return Err("capsule corners are not transparent".into());
    }
    Ok(())
}

fn check_text(gfx: &Gfx) -> Result<(), String> {
    let (w, h) = (248u32, 36u32);
    let pixels = gfx
        .offscreen(w, h, 2.0, |p| {
            p.text(
                "12:34",
                rect(8.0, 0.0, 120.0, 36.0),
                TextStyle::new(15.0, 600, Color::WHITE),
            );
            let bars = [0.2, 0.6, 0.9, 0.4, 0.75, 0.3, 0.55];
            p.wave(rect(150.0, 8.0, 60.0, 20.0), &bars, Color::WHITE);
        })
        .map_err(|e| format!("offscreen text: {e}"))?;
    let lit = pixels.chunks_exact(4).filter(|p| p[3] > 0).count();
    if lit < 200 {
        return Err(format!("text and wave painted only {lit} pixels"));
    }
    let width = gfx.shared.measure("12:34", 15.0, 600).0;
    if !(20.0..120.0).contains(&width) {
        return Err(format!("text measurement is odd: {width}"));
    }
    Ok(())
}

fn check_bitmap(gfx: &Gfx) -> Result<(), String> {
    let image = crate::painter::Bitmap::new(8, 8, vec![0x80; 8 * 8 * 4]);
    let pixels = gfx
        .offscreen(32, 32, 1.0, |p| {
            p.image(&image, rect(8.0, 8.0, 16.0, 16.0), 8.0, 1.0);
        })
        .map_err(|e| format!("offscreen bitmap: {e}"))?;
    let alpha = |x: u32, y: u32| pixels[((y * 32 + x) * 4 + 3) as usize];
    if alpha(16, 16) != 0x80 || alpha(8, 8) != 0 {
        return Err("bitmap was not clipped to its rounded corners".into());
    }
    Ok(())
}

fn check_surface(gfx: &std::rc::Rc<Gfx>) -> Result<(), String> {
    let layer = gfx.layer().map_err(|e| format!("layer: {e}"))?;
    layer
        .paint(120.0, 36.0, 2.0, |p| {
            p.fill(rect(0.0, 0.0, 120.0, 36.0), 18.0, Color::WHITE);
        })
        .map_err(|e| format!("layer paint: {e}"))?;
    if layer.stale() {
        return Err("layer is stale right after painting".into());
    }
    Ok(())
}

fn check_glass(gfx: &std::rc::Rc<Gfx>) -> Result<(), String> {
    let glass = Glass::new(gfx, (320.0, 150.0)).map_err(|e| format!("glass: {e}"))?;
    let style =
        GlassStyle::new(gfx, Backdrop::Solid, 1.0, 0.6).map_err(|e| format!("glass style: {e}"))?;
    glass
        .style(&style, &Palette::neutral(true))
        .map_err(|e| format!("glass palette: {e}"))?;
    glass
        .set_shape(Shape::new(16.0, 20.0, 248.0, 36.0, 18.0))
        .map_err(|e| format!("glass shape: {e}"))?;
    let spring = Spring::new(18.0, 0.78);
    glass
        .move_to(Shape::new(36.0, 60.0, 320.0, 150.0, 26.0), Some(spring))
        .map_err(|e| format!("glass spring: {e}"))?;
    if glass.settled(Instant::now()) {
        return Err("spring finished without moving".into());
    }
    let target = Shape::new(36.0, 60.0, 320.0, 150.0, 26.0);
    if glass.target() != target {
        return Err("glass target does not match".into());
    }
    glass.show().map_err(|e| format!("glass show: {e}"))?;
    Ok(())
}
