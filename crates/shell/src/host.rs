//! Host plumbing shared by the Shell's windows: attaches the compositor to an overlay HWND.

use buddy_compose::Gfx;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::Controls::MARGINS;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

/// The compositor's drawing target for an HWND and the root visual under it.
///
/// Keep this value alive for as long as the window is used: dropping it closes the desktop
/// window target and invalidates [`Host::root`] with `RO_E_CLOSED`.
pub struct Host {
    _target: DesktopWindowTarget,
    pub root: ContainerVisual,
}

/// Gives the HWND a transparent, compositor-drawn root visual.
pub fn attach(gfx: &Rc<Gfx>, hwnd: HWND) -> Result<Host> {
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
        Ok(Host {
            _target: target,
            root,
        })
    }
}
