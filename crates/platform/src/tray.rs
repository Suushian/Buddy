//! The notification-area icon and its menu.

use std::mem::size_of;
use std::sync::mpsc::{self, Receiver, Sender};
use windows::core::*;
use windows::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, E_FAIL, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::Graphics::Gdi::HBRUSH;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_SETVERSION, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetCursorPos, GetWindowLongPtrW, LoadIconW, PostMessageW, RegisterClassW,
    RegisterWindowMessageW, SetForegroundWindow, SetWindowLongPtrW, TrackPopupMenu, GWLP_USERDATA,
    HCURSOR, HICON, IDI_APPLICATION, MF_SEPARATOR, MF_STRING, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WM_APP, WM_CONTEXTMENU, WM_LBUTTONUP, WM_NCDESTROY, WM_NULL, WNDCLASSW,
    WNDCLASS_STYLES, WS_EX_TOOLWINDOW, WS_POPUP,
};

const CLASS_NAME: PCWSTR = w!("BuddyTray");
const ICON_ID: u32 = 1;
const TRAY_MESSAGE: u32 = WM_APP + 1;
const MENU_SHOW: u32 = 1;
const MENU_QUIT: u32 = 2;

/// What the user picked from the tray menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    Show,
    Quit,
}

/// Something the user did to the tray icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    /// The icon was clicked; the island should become visible.
    Activate,
    /// A menu item was chosen.
    Command(TrayCommand),
}

struct TrayState {
    sender: Sender<TrayEvent>,
    taskbar_created: u32,
}

/// An icon in the notification area, alive until dropped.
pub struct Tray {
    hwnd: HWND,
    events: Receiver<TrayEvent>,
}

impl Tray {
    /// Adds the icon. The tray needs a running Explorer shell.
    pub fn new() -> Result<Self> {
        let (sender, events) = mpsc::channel();
        let hwnd = unsafe {
            register_class()?;
            let instance = GetModuleHandleW(None)?;
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS_NAME,
                w!("Buddy tray"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            let state = Box::new(TrayState {
                sender,
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
            if let Err(error) = add_icon(hwnd) {
                let _ = DestroyWindow(hwnd);
                return Err(error);
            }
            hwnd
        };
        Ok(Self { hwnd, events })
    }

    /// Returns the next event, if any is waiting.
    pub fn poll(&self) -> Option<TrayEvent> {
        self.events.try_recv().ok()
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let data = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: ICON_ID,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn register_class() -> Result<()> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            style: WNDCLASS_STYLES(0),
            lpfnWndProc: Some(tray_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance.into(),
            hIcon: HICON::default(),
            hCursor: HCURSOR::default(),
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

fn add_icon(hwnd: HWND) -> Result<()> {
    unsafe {
        let icon = LoadIconW(None, IDI_APPLICATION)?;
        let mut tip = [0u16; 128];
        for (slot, unit) in tip.iter_mut().zip("Buddy".encode_utf16()) {
            *slot = unit;
        }
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: TRAY_MESSAGE,
            hIcon: icon,
            szTip: tip,
            ..Default::default()
        };
        if !Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
            return Err(Error::new(
                E_FAIL,
                "the notification-area icon could not be added",
            ));
        }
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
        Ok(())
    }
}

unsafe fn show_menu(hwnd: HWND, sender: &Sender<TrayEvent>) {
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let _ = AppendMenuW(menu, MF_STRING, MENU_SHOW as usize, w!("Show Buddy"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT as usize, w!("Quit Buddy"));
    let mut cursor = POINT::default();
    let _ = GetCursorPos(&mut cursor);
    let _ = SetForegroundWindow(hwnd);
    let chosen = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
        cursor.x,
        cursor.y,
        None,
        hwnd,
        None,
    );
    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(menu);
    if let Some(command) = command_from_id(chosen.0 as u32 & 0xFFFF) {
        let _ = sender.send(TrayEvent::Command(command));
    }
}

unsafe extern "system" fn tray_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCDESTROY {
        let state = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        if state != 0 {
            drop(Box::from_raw(state as *mut TrayState));
        }
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayState;
    if state.is_null() {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let state = &*state;
    if state.taskbar_created != 0 && message == state.taskbar_created {
        let _ = add_icon(hwnd);
        return LRESULT(0);
    }
    if message == TRAY_MESSAGE {
        let event = (lparam.0 & 0xFFFF) as u32;
        match event {
            WM_CONTEXTMENU => show_menu(hwnd, &state.sender),
            NIN_SELECT | WM_LBUTTONUP => {
                let _ = state.sender.send(TrayEvent::Activate);
            }
            _ => {}
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}

fn command_from_id(id: u32) -> Option<TrayCommand> {
    match id {
        MENU_SHOW => Some(TrayCommand::Show),
        MENU_QUIT => Some(TrayCommand::Quit),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_ids_map_to_commands() {
        assert_eq!(command_from_id(MENU_SHOW), Some(TrayCommand::Show));
        assert_eq!(command_from_id(MENU_QUIT), Some(TrayCommand::Quit));
        assert_eq!(command_from_id(0), None);
        assert_eq!(command_from_id(99), None);
    }
}
