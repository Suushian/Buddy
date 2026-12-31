//! Monitor geometry in physical pixels.

use crate::dpi;
use windows::core::*;
use windows::Win32::Foundation::{E_FAIL, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

/// A rectangle in physical screen pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Bounds {
    pub fn from_rect(rect: RECT) -> Self {
        Self {
            x: rect.left,
            y: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
        }
    }

    pub fn right(self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(self) -> i32 {
        self.y + self.height
    }

    /// The x coordinate that centres a strip `width` pixels wide in this rectangle.
    pub fn centered_x(self, width: i32) -> i32 {
        self.x + (self.width - width) / 2
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
}

/// One display: its full area, its work area and its DPI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    pub bounds: Bounds,
    pub work: Bounds,
    pub dpi: u32,
}

impl Monitor {
    pub fn scale(&self) -> f32 {
        dpi::scale_of(self.dpi)
    }
}

fn describe(monitor: HMONITOR) -> Result<Monitor> {
    if monitor.0.is_null() {
        return Err(Error::from_hresult(E_FAIL));
    }
    unsafe {
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT::default(),
            rcWork: RECT::default(),
            dwFlags: 0,
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return Err(Error::from_thread());
        }
        let mut x = 0u32;
        let mut y = 0u32;
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y)?;
        Ok(Monitor {
            bounds: Bounds::from_rect(info.rcMonitor),
            work: Bounds::from_rect(info.rcWork),
            dpi: x.max(1),
        })
    }
}

/// The primary display.
pub fn primary_monitor() -> Result<Monitor> {
    let monitor = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    describe(monitor)
}

/// The display a window is on, or the nearest one.
pub fn monitor_from_window(hwnd: HWND) -> Result<Monitor> {
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    describe(monitor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_convert_and_centre() {
        let bounds = Bounds::from_rect(RECT {
            left: 100,
            top: 20,
            right: 2020,
            bottom: 1100,
        });
        assert_eq!(
            bounds,
            Bounds {
                x: 100,
                y: 20,
                width: 1920,
                height: 1080,
            }
        );
        assert_eq!(bounds.right(), 2020);
        assert_eq!(bounds.bottom(), 1100);
        assert_eq!(bounds.centered_x(120), 1000);
        assert!(bounds.contains(100, 20));
        assert!(bounds.contains(2019, 1099));
        assert!(!bounds.contains(2020, 20));
        assert!(!bounds.contains(100, 1100));
    }

    #[test]
    fn negative_coordinates_are_handled() {
        let bounds = Bounds {
            x: -1920,
            y: 0,
            width: 1920,
            height: 1080,
        };
        assert_eq!(bounds.centered_x(120), -1020);
        assert!(bounds.contains(-1000, 10));
        assert!(!bounds.contains(0, 10));
    }
}
