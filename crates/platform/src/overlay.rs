//! The transparent, click-through window the island is drawn in.
//!
//! The window is topmost, never takes focus and never appears in the taskbar or
//! Alt+Tab. A rounded window region limits mouse input to the capsule, so clicks in
//! the transparent margin reach whatever is underneath. While the island is open, a
//! low-level mouse hook notices clicks outside the capsule without swallowing them.

use crate::dpi;
use crate::screen::{self, Bounds};
use std::cell::RefCell;
use std::mem::size_of;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use windows::core::*;
use windows::Win32::Foundation::{ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, KillTimer,
    LoadCursorW, RegisterClassW, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW,
    ShowWindow, UnhookWindowsHookEx, GWLP_USERDATA, HHOOK, HICON, HWND_TOPMOST, IDC_ARROW,
    MSLLHOOKSTRUCT, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, WH_MOUSE_LL,
    WINDOW_EX_STYLE, WM_DPICHANGED, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_NCDESTROY,
    WM_RBUTTONDOWN, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WNDCLASS_STYLES, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const CLASS_NAME: PCWSTR = w!("BuddyOverlay");
const HOVER_TIMER: usize = 1;
const HOVER_DELAY_MS: u32 = 80;

const EX_STYLE: WINDOW_EX_STYLE = WINDOW_EX_STYLE(
    WS_EX_NOACTIVATE.0 | WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0,
);

/// A capsule in logical pixels, relative to the overlay's top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitArea {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
}

impl HitArea {
    pub const fn new(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Self {
        Self { x, y, w, h, radius }
    }

    /// Whether a point is inside the rounded rectangle.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        if x < self.x || y < self.y || x > self.x + self.w || y > self.y + self.h {
            return false;
        }
        let radius = self.radius.max(0.0).min(self.w / 2.0).min(self.h / 2.0);
        let cx = x.clamp(self.x + radius, self.x + self.w - radius);
        let cy = y.clamp(self.y + radius, self.y + self.h - radius);
        let dx = x - cx;
        let dy = y - cy;
        dx * dx + dy * dy <= radius * radius
    }
}

/// Size and placement of the overlay window, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayOptions {
    /// Width of the whole overlay, including the shadow margin.
    pub width: f32,
    /// Height of the whole overlay, including the shadow margin.
    pub height: f32,
    /// Distance from the top of the monitor's work area to the window.
    pub margin_top: f32,
}

impl Default for OverlayOptions {
    fn default() -> Self {
        Self {
            width: 360.0,
            height: 200.0,
            margin_top: 0.0,
        }
    }
}

/// Something the user did to the overlay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OverlayEvent {
    /// The pointer rested on the capsule for about 80 ms (`true`), or left it (`false`).
    Hover(bool),
    /// The pointer moved over the capsule at `(x, y)` in logical pixels from the overlay's
    /// top-left corner.
    Move { x: f32, y: f32 },
    /// The capsule was clicked at `(x, y)` in logical pixels from the overlay's top-left corner.
    Click { x: f32, y: f32 },
    /// A click landed outside the capsule while the island was open.
    OutsideClick,
    /// The monitor's scale changed; the shell should repaint at this scale.
    ScaleChanged(f32),
    /// A system setting such as the app colour mode changed; the shell should refresh its palette.
    ThemeChanged,
}

#[derive(Clone, Copy)]
struct LayoutState {
    options: OverlayOptions,
    hit: Option<HitArea>,
    scale: f32,
    window: Bounds,
    hit_screen: Option<HitArea>,
}

impl LayoutState {
    fn hook_area(&self) -> HitArea {
        self.hit_screen.unwrap_or(HitArea {
            x: self.window.x as f32,
            y: self.window.y as f32,
            w: self.window.width as f32,
            h: self.window.height as f32,
            radius: 0.0,
        })
    }

    /// Re-reads the monitor, moves and resizes the window and renews its input region.
    fn refresh(&mut self, hwnd: HWND) -> Result<()> {
        let monitor = screen::monitor_from_window(hwnd)?;
        let scale = monitor.scale();
        let width = dpi::to_pixels(self.options.width, scale).max(1);
        let height = dpi::to_pixels(self.options.height, scale).max(1);
        let x = monitor.work.centered_x(width);
        let y = monitor.work.y + dpi::to_pixels(self.options.margin_top, scale);
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE,
            )?;
        }
        self.scale = scale;
        self.window = Bounds {
            x,
            y,
            width,
            height,
        };
        self.apply_hit(hwnd)
    }

    fn apply_hit(&mut self, hwnd: HWND) -> Result<()> {
        unsafe {
            if let Some(hit) = self.hit {
                let left = dpi::to_pixels(hit.x, self.scale).max(0);
                let top = dpi::to_pixels(hit.y, self.scale).max(0);
                let right = dpi::to_pixels(hit.x + hit.w, self.scale).max(left + 1);
                let bottom = dpi::to_pixels(hit.y + hit.h, self.scale).max(top + 1);
                let radius = dpi::to_pixels(hit.radius, self.scale).max(0);
                let region =
                    CreateRoundRectRgn(left, top, right + 1, bottom + 1, radius * 2, radius * 2);
                if region.is_invalid() {
                    return Err(Error::from_thread());
                }
                let _ = SetWindowRgn(hwnd, Some(region), true);
            } else {
                let _ = SetWindowRgn(hwnd, None, true);
            }
        }
        self.hit_screen = self.hit.map(|hit| HitArea {
            x: self.window.x as f32 + hit.x * self.scale,
            y: self.window.y as f32 + hit.y * self.scale,
            w: hit.w * self.scale,
            h: hit.h * self.scale,
            radius: hit.radius * self.scale,
        });
        update_hook_area(self.hook_area());
        Ok(())
    }
}

struct OverlayState {
    sender: Sender<OverlayEvent>,
    layout: Rc<RefCell<LayoutState>>,
    tracking: bool,
    timer_running: bool,
    hover_open: bool,
}

thread_local! {
    /// The open overlay's hook target and event sink. Low-level mouse hooks run on the
    /// thread that installed them, so a thread-local is enough.
    static HOOK: RefCell<Option<(Sender<OverlayEvent>, HitArea)>> = const { RefCell::new(None) };
}

fn update_hook_area(area: HitArea) {
    HOOK.with(|hook| {
        if let Some((_, current)) = hook.borrow_mut().as_mut() {
            *current = area;
        }
    });
}

/// The overlay window. Keep it on the UI thread and drop it before the thread exits.
pub struct Overlay {
    hwnd: HWND,
    sender: Sender<OverlayEvent>,
    events: Receiver<OverlayEvent>,
    layout: Rc<RefCell<LayoutState>>,
    extended: bool,
    hook: Option<HHOOK>,
    visible: bool,
}

impl Overlay {
    /// Creates the overlay on the primary monitor, hidden. Call [`Overlay::set_hit_area`]
    /// before [`Overlay::show`].
    pub fn new(options: OverlayOptions) -> Result<Self> {
        dpi::enable_per_monitor_v2()?;
        unsafe {
            register_class()?;
            let monitor = screen::primary_monitor()?;
            let scale = monitor.scale();
            let width = dpi::to_pixels(options.width, scale).max(1);
            let height = dpi::to_pixels(options.height, scale).max(1);
            let x = monitor.work.centered_x(width);
            let y = monitor.work.y + dpi::to_pixels(options.margin_top, scale);
            let instance = GetModuleHandleW(None)?;
            let hwnd = CreateWindowExW(
                EX_STYLE,
                CLASS_NAME,
                w!("Buddy"),
                WS_POPUP,
                x,
                y,
                width,
                height,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            let (sender, events) = mpsc::channel();
            let layout = Rc::new(RefCell::new(LayoutState {
                options,
                hit: None,
                scale,
                window: Bounds {
                    x,
                    y,
                    width,
                    height,
                },
                hit_screen: None,
            }));
            let state = Box::new(OverlayState {
                sender: sender.clone(),
                layout: layout.clone(),
                tracking: false,
                timer_running: false,
                hover_open: false,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
            let overlay = Self {
                hwnd,
                sender,
                events,
                layout,
                extended: false,
                hook: None,
                visible: false,
            };
            overlay.refresh()?;
            Ok(overlay)
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Current display scale.
    pub fn scale(&self) -> f32 {
        self.layout.borrow().scale
    }

    /// The window rectangle on screen, in physical pixels.
    pub fn bounds(&self) -> Bounds {
        self.layout.borrow().window
    }

    pub fn hit_area(&self) -> Option<HitArea> {
        self.layout.borrow().hit
    }

    /// Restricts mouse input to this capsule; everything else passes through the window.
    pub fn set_hit_area(&mut self, area: HitArea) -> Result<()> {
        let mut layout = self.layout.borrow_mut();
        layout.hit = Some(area);
        layout.apply_hit(self.hwnd)
    }

    /// Shows the overlay without activating it or taking focus.
    pub fn show(&mut self) -> Result<()> {
        unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
        }
        self.visible = true;
        Ok(())
    }

    /// Hides the overlay; its state is kept.
    pub fn hide(&mut self) -> Result<()> {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.visible = false;
        Ok(())
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn is_extended(&self) -> bool {
        self.extended
    }

    /// While extended, clicks outside the capsule arrive as [`OverlayEvent::OutsideClick`].
    pub fn set_extended(&mut self, extended: bool) -> Result<()> {
        if extended == self.extended {
            return Ok(());
        }
        if extended {
            let area = self.layout.borrow().hook_area();
            HOOK.with(|hook| {
                *hook.borrow_mut() = Some((self.sender.clone(), area));
            });
            let module = unsafe { GetModuleHandleW(None)? };
            match unsafe {
                SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), Some(module.into()), 0)
            } {
                Ok(hook) => {
                    self.hook = Some(hook);
                    self.extended = true;
                    Ok(())
                }
                Err(error) => {
                    HOOK.with(|hook| {
                        *hook.borrow_mut() = None;
                    });
                    Err(error)
                }
            }
        } else {
            self.remove_hook();
            self.extended = false;
            Ok(())
        }
    }

    /// Returns the next event, if any is waiting.
    pub fn poll(&self) -> Option<OverlayEvent> {
        self.events.try_recv().ok()
    }

    fn refresh(&self) -> Result<()> {
        self.layout.borrow_mut().refresh(self.hwnd)
    }

    fn remove_hook(&mut self) {
        if let Some(hook) = self.hook.take() {
            unsafe {
                let _ = UnhookWindowsHookEx(hook);
            }
        }
        HOOK.with(|hook| {
            *hook.borrow_mut() = None;
        });
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.remove_hook();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn register_class() -> Result<()> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            style: WNDCLASS_STYLES(0),
            lpfnWndProc: Some(overlay_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance.into(),
            hIcon: HICON::default(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: HBRUSH::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: CLASS_NAME,
        };
        if RegisterClassW(&class) == 0 {
            let error = Error::from_thread();
            if error.code() != HRESULT::from_win32(ERROR_CLASS_ALREADY_EXISTS.0) {
                return Err(error);
            }
        }
        Ok(())
    }
}

unsafe extern "system" fn overlay_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCDESTROY {
        let state = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        if state != 0 {
            drop(Box::from_raw(state as *mut OverlayState));
        }
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
    if state.is_null() {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let state = &mut *state;
    match message {
        WM_MOUSEMOVE => {
            if !state.tracking {
                state.tracking = true;
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut track);
                if SetTimer(Some(hwnd), HOVER_TIMER, HOVER_DELAY_MS, None) != 0 {
                    state.timer_running = true;
                }
            }
            let scale = state
                .layout
                .try_borrow()
                .map(|layout| layout.scale)
                .unwrap_or(1.0);
            let (x, y) = logical_position(lparam, scale);
            let _ = state.sender.send(OverlayEvent::Move { x, y });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            state.tracking = false;
            if state.timer_running {
                let _ = KillTimer(Some(hwnd), HOVER_TIMER);
                state.timer_running = false;
            }
            if state.hover_open {
                state.hover_open = false;
                let _ = state.sender.send(OverlayEvent::Hover(false));
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == HOVER_TIMER => {
            if state.timer_running {
                state.timer_running = false;
                let _ = KillTimer(Some(hwnd), HOVER_TIMER);
                if !state.hover_open {
                    state.hover_open = true;
                    let _ = state.sender.send(OverlayEvent::Hover(true));
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let scale = state
                .layout
                .try_borrow()
                .map(|layout| layout.scale)
                .unwrap_or(1.0);
            let (x, y) = logical_position(lparam, scale);
            let _ = state.sender.send(OverlayEvent::Click { x, y });
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let _ = state.sender.send(OverlayEvent::ThemeChanged);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let mut layout = match state.layout.try_borrow_mut() {
                Ok(layout) => layout,
                Err(_) => return LRESULT(0),
            };
            let before = layout.scale;
            if layout.refresh(hwnd).is_ok() && layout.scale != before {
                let _ = state.sender.send(OverlayEvent::ScaleChanged(layout.scale));
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

/// Client coordinates carried by a mouse message, converted to logical pixels.
fn logical_position(lparam: LPARAM, scale: f32) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
    let scale = if scale > 0.0 { scale } else { 1.0 };
    (x / scale, y / scale)
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let message = wparam.0 as u32;
        if matches!(message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            HOOK.with(|hook| {
                let hook = hook.borrow();
                if let Some((sender, area)) = hook.as_ref() {
                    if !area.contains(info.pt.x as f32, info.pt.y as f32) {
                        let _ = sender.send(OverlayEvent::OutsideClick);
                    }
                }
            });
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hit_area_is_a_rounded_capsule() {
        let area = HitArea::new(100.0, 10.0, 120.0, 36.0, 18.0);
        assert!(area.contains(160.0, 28.0));
        assert!(area.contains(100.0, 28.0));
        assert!(area.contains(160.0, 10.0));
        // The corners of the bounding box are outside the rounded shape.
        assert!(!area.contains(100.0, 10.0));
        assert!(!area.contains(220.0, 46.0));
        assert!(!area.contains(99.0, 28.0));
        assert!(!area.contains(160.0, 47.0));
        // A square corner radius keeps the full rectangle.
        let square = HitArea::new(0.0, 0.0, 10.0, 10.0, 0.0);
        assert!(square.contains(0.0, 0.0));
        assert!(square.contains(10.0, 10.0));
        assert!(!square.contains(10.1, 5.0));
    }

    #[test]
    fn clicks_are_reported_in_logical_pixels() {
        let packed =
            |x: i16, y: i16| LPARAM(((y as u16 as usize) << 16 | (x as u16 as usize)) as isize);
        assert_eq!(logical_position(packed(100, 40), 2.0), (50.0, 20.0));
        assert_eq!(logical_position(packed(120, 8), 1.0), (120.0, 8.0));
        assert_eq!(logical_position(packed(120, 8), 0.0), (120.0, 8.0));
    }

    #[test]
    fn the_default_overlay_is_the_island_workspace() {
        let options = OverlayOptions::default();
        assert_eq!((options.width, options.height), (360.0, 200.0));
        assert!(options.width >= 320.0 && options.height >= 150.0);
        assert_eq!(
            EX_STYLE.0,
            WS_EX_NOACTIVATE.0 | WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0
        );
    }
}
