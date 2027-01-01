//! A small window that shows the glass and painter at work: `buddy --demo-glass`.
//!
//! This is a development aid, not the island. It owns a plain popup window and a
//! `DesktopWindowTarget`; phase 4 replaces it with the real overlay pair.

use crate::gfx::Gfx;
use crate::glass::{Backdrop, Glass, GlassStyle, Shape};
use crate::painter::{Align, Painter, TextStyle};
use buddy_shapes::{rect, rgb, Palette, Rect};
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
use windows::Win32::Graphics::Gdi::{ValidateRect, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, LoadCursorW,
    PostQuitMessage, RegisterClassW, ShowWindow, TranslateMessage, SW_SHOW, WM_DESTROY, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_PAINT, WNDCLASSW, WNDCLASS_STYLES, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};
use windows::Win32::UI::WindowsAndMessaging::{HICON, IDC_ARROW};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows_numerics::Vector3;

const WINDOW_W: i32 = 420;
const WINDOW_H: i32 = 230;
const CAPSULE: Shape = Shape {
    rect: Rect {
        x: 50.0,
        y: 40.0,
        w: 320.0,
        h: 150.0,
    },
    radius: 26.0,
};

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_KEYDOWN if wparam.0 == 0x1B => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_PAINT => {
            let _ = ValidateRect(Some(hwnd), None);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

/// Opens the demo window and runs its message loop until the user closes it.
pub fn demo_glass() -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
        let gfx = Gfx::new()?;
        let instance = GetModuleHandleW(None)?;
        let class_name = w!("BuddyGlassDemo");
        let class = WNDCLASSW {
            style: WNDCLASS_STYLES(0),
            lpfnWndProc: Some(window_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance.into(),
            hIcon: HICON::default(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: HBRUSH::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: class_name,
        };
        if RegisterClassW(&class) == 0 {
            return Err(Error::from_thread());
        }

        let screen_w = windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
            windows::Win32::UI::WindowsAndMessaging::SM_CXSCREEN,
        );
        let screen_h = windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
            windows::Win32::UI::WindowsAndMessaging::SM_CYSCREEN,
        );
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class_name,
            w!("Buddy glass demo"),
            WS_POPUP | WS_VISIBLE,
            (screen_w - WINDOW_W) / 2,
            (screen_h - WINDOW_H) / 2,
            WINDOW_W,
            WINDOW_H,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        // Keep the desktop window target alive for the whole message loop.
        let _target = match present(&gfx, hwnd) {
            Ok(target) => target,
            Err(error) => {
                let _ = DestroyWindow(hwnd);
                return Err(error);
            }
        };
        let _ = ShowWindow(hwnd, SW_SHOW);

        let mut message = windows::Win32::UI::WindowsAndMessaging::MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        Ok(())
    }
}

fn present(gfx: &Rc<Gfx>, hwnd: HWND) -> Result<DesktopWindowTarget> {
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

        let palette = Palette::new(true, rgb(0x6c8cff), 0.62);
        let style = GlassStyle::new(gfx, Backdrop::Live, 1.0, 0.65)?;
        let glass = Glass::new(gfx, (WINDOW_W as f32, WINDOW_H as f32))?;
        glass.style(&style, &palette)?;
        glass.set_shape(CAPSULE)?;
        glass.show()?;

        let content = gfx.layer()?;
        content.paint(CAPSULE.rect.w, CAPSULE.rect.h, 1.0, |p| {
            paint_media(p, &palette);
        })?;
        glass.content.Children()?.InsertAtTop(&content.visual)?;

        let hint = gfx.layer()?;
        hint.paint(320.0, 20.0, 1.0, |p| {
            p.text(
                "Buddy glass demo - click or press Esc to close",
                p.area(),
                TextStyle::new(12.0, 400, palette.dim).align(Align::Center),
            );
        })?;
        hint.visual.SetOffset(Vector3 {
            X: CAPSULE.rect.x,
            Y: CAPSULE.rect.y + CAPSULE.rect.h + 12.0,
            Z: 0.0,
        })?;
        glass.above.Children()?.InsertAtTop(&hint.visual)?;

        root.Children()?.InsertAtTop(&glass.root)?;
        Ok(target)
    }
}

/// Draws the extended media view from the phase-2 layout coordinates.
fn paint_media(p: &mut Painter, palette: &Palette) {
    let art = rect(16.0, 14.0, 56.0, 56.0);
    p.fill(art, 12.0, palette.accent);
    p.circle(44.0, 34.0, 13.0, palette.on_accent.alpha(0.22));
    p.polygon(
        &[(39.0, 30.0), (39.0, 44.0), (52.0, 37.0)],
        palette.on_accent,
    );

    p.text(
        "Midnight City",
        rect(84.0, 16.0, 220.0, 22.0),
        TextStyle::new(15.5, 600, palette.text),
    );
    p.text(
        "M83",
        rect(84.0, 42.0, 220.0, 18.0),
        TextStyle::new(12.0, 400, palette.dim),
    );

    let bars = [
        0.18, 0.42, 0.72, 0.95, 0.55, 0.30, 0.62, 0.88, 0.46, 0.22, 0.38, 0.70, 1.0, 0.66, 0.34,
        0.52, 0.80, 0.58, 0.26, 0.44, 0.74, 0.92, 0.60, 0.36, 0.50, 0.82, 0.64, 0.28, 0.46, 0.56,
        0.32,
    ];
    p.wave(rect(16.0, 78.0, 288.0, 18.0), &bars, palette.accent);

    let progress = rect(16.0, 102.0, 288.0, 4.0);
    p.fill(progress, 2.0, palette.track);
    p.fill(rect(16.0, 102.0, 288.0 * 0.38, 4.0), 2.0, palette.accent);

    // Prev, play and next, laid out like `buddy_core::layout`.
    let cy = 126.0;
    let prev_cx = 134.0;
    p.fill(rect(prev_cx - 9.0, cy - 6.0, 2.5, 12.0), 1.2, palette.text);
    p.polygon(
        &[
            (prev_cx + 8.0, cy - 6.0),
            (prev_cx + 8.0, cy + 6.0),
            (prev_cx - 3.0, cy),
        ],
        palette.text,
    );
    let play_cx = 182.0;
    p.circle(play_cx, cy, 15.0, palette.raised);
    p.polygon(
        &[
            (play_cx - 4.0, cy - 7.0),
            (play_cx - 4.0, cy + 7.0),
            (play_cx + 7.0, cy),
        ],
        palette.text,
    );
    let next_cx = 230.0;
    p.polygon(
        &[
            (next_cx - 8.0, cy - 6.0),
            (next_cx - 8.0, cy + 6.0),
            (next_cx + 3.0, cy),
        ],
        palette.text,
    );
    p.fill(rect(next_cx + 6.5, cy - 6.0, 2.5, 12.0), 1.2, palette.text);
}
