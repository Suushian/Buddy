//! Checks the platform layer without showing anything: `buddy --selftest`.

use crate::dpi;
use crate::overlay::{HitArea, Overlay, OverlayOptions};
use crate::screen;
use crate::single::Instance;
use crate::tray::Tray;
use windows::core::*;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, IsWindowVisible, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

fn fail(message: &'static str) -> Error {
    Error::new(E_FAIL, message)
}

/// Runs the platform checks and returns the names of those that passed.
pub fn run() -> Result<Vec<&'static str>> {
    let mut checks = Vec::new();

    dpi::enable_per_monitor_v2()?;
    checks.push("per-monitor DPI awareness");

    let monitor = screen::primary_monitor()?;
    let scale = monitor.scale();
    if monitor.bounds.width <= 0
        || monitor.bounds.height <= 0
        || monitor.work.width <= 0
        || monitor.work.height <= 0
        || !(0.5..=8.0).contains(&scale)
    {
        return Err(fail(
            "the primary monitor reported an implausible size or scale",
        ));
    }
    checks.push("primary monitor geometry and scale");

    let name = w!("Local\\Buddy.Selftest.SingleInstance");
    let first = Instance::acquire_named(name)?
        .ok_or_else(|| fail("the single-instance mutex was already held"))?;
    if Instance::acquire_named(name)?.is_some() {
        return Err(fail("a second instance acquired the single-instance mutex"));
    }
    drop(first);
    if Instance::acquire_named(name)?.is_none() {
        return Err(fail("the single-instance mutex was not released"));
    }
    checks.push("single instance");

    let mut overlay = Overlay::new(OverlayOptions::default())?;
    let bounds = overlay.bounds();
    if bounds.width <= 0 || bounds.height <= 0 {
        return Err(fail("the overlay has an empty window"));
    }
    let style = unsafe { GetWindowLongPtrW(overlay.hwnd(), GWL_EXSTYLE) } as u32;
    let wanted =
        WS_EX_NOACTIVATE.0 | WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0;
    if style & wanted != wanted {
        return Err(fail("the overlay is missing its click-through styles"));
    }
    overlay.set_hit_area(HitArea::new(120.0, 8.0, 120.0, 36.0, 18.0))?;
    overlay.show()?;
    if !overlay.is_visible() || !unsafe { IsWindowVisible(overlay.hwnd()) }.as_bool() {
        return Err(fail("the overlay did not become visible"));
    }
    overlay.set_extended(true)?;
    if !overlay.is_extended() {
        return Err(fail("the overlay did not start watching outside clicks"));
    }
    overlay.set_extended(false)?;
    overlay.hide()?;
    if overlay.is_visible() || unsafe { IsWindowVisible(overlay.hwnd()) }.as_bool() {
        return Err(fail("the overlay did not hide"));
    }
    drop(overlay);
    checks.push("overlay window, hit area and click-through styles");

    let media = crate::media::Media::start()?;
    drop(media);
    checks.push("SMTC session manager");

    let (power, _network) = crate::status::sample();
    if power.percent.is_some_and(|percent| percent > 100) {
        return Err(fail("the battery reading is out of range"));
    }
    checks.push("power and network status");

    let tray = Tray::new()?;
    drop(tray);
    checks.push("tray icon");

    Ok(checks)
}
