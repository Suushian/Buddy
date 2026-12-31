//! Per-monitor DPI awareness and logical-to-physical conversion.

use windows::core::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::UI::HiDpi::{
    AreDpiAwarenessContextsEqual, GetDpiForMonitor, GetDpiForWindow, GetThreadDpiAwarenessContext,
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};

/// Logical pixels are defined at 96 DPI, as in Direct2D and CSS.
pub const BASE_DPI: u32 = 96;

/// Makes this process per-monitor DPI aware (v2). Calling it again is harmless.
pub fn enable_per_monitor_v2() -> Result<()> {
    unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_ok() {
            return Ok(());
        }
        let error = Error::from_thread();
        let current = GetThreadDpiAwarenessContext();
        if AreDpiAwarenessContextsEqual(current, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            .as_bool()
        {
            Ok(())
        } else {
            Err(error)
        }
    }
}

/// Display scale for a DPI: `96` is `1.0`, `144` is `1.5`.
pub fn scale_of(dpi: u32) -> f32 {
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / BASE_DPI as f32
    }
}

/// Display scale of a window, from its own DPI.
pub fn scale_for_window(hwnd: HWND) -> f32 {
    scale_of(unsafe { GetDpiForWindow(hwnd) })
}

/// Display scale of a monitor.
pub fn scale_for_monitor(monitor: HMONITOR) -> Result<f32> {
    let mut x = 0u32;
    let mut y = 0u32;
    unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y)? };
    Ok(scale_of(x))
}

/// Rounds a logical length to whole physical pixels.
pub fn to_pixels(logical: f32, scale: f32) -> i32 {
    (logical * scale).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_follow_the_system_dpi() {
        assert_eq!(scale_of(96), 1.0);
        assert_eq!(scale_of(120), 1.25);
        assert_eq!(scale_of(144), 1.5);
        assert_eq!(scale_of(192), 2.0);
        assert_eq!(scale_of(0), 1.0);
    }

    #[test]
    fn logical_lengths_round_to_pixels() {
        assert_eq!(to_pixels(120.0, 1.0), 120);
        assert_eq!(to_pixels(120.0, 1.5), 180);
        assert_eq!(to_pixels(10.5, 1.25), 13);
        assert_eq!(to_pixels(0.0, 2.0), 0);
    }
}
