//! Whether Windows is using the light or dark app colour mode.
//!
//! The setting lives in `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize` as
//! `AppsUseLightTheme`. Dark is the safe default when the value cannot be read.

use windows::core::*;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

const PERSONALIZE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
const APPS_USE_LIGHT_THEME: PCWSTR = w!("AppsUseLightTheme");

/// Whether the app colour mode is dark. Defaults to dark when the setting cannot be read.
pub fn dark_mode() -> bool {
    match read_light_theme() {
        Some(light) => dark_from_light(light),
        None => true,
    }
}

fn read_light_theme() -> Option<u32> {
    let mut value: u32 = 1;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PERSONALIZE,
            APPS_USE_LIGHT_THEME,
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast::<std::ffi::c_void>()),
            Some(&mut size),
        )
    };
    (status == ERROR_SUCCESS && size as usize == std::mem::size_of::<u32>()).then_some(value)
}

fn dark_from_light(value: u32) -> bool {
    value != 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_means_dark_and_one_means_light() {
        assert!(dark_from_light(0));
        assert!(!dark_from_light(1));
        assert!(dark_from_light(2));
    }

    #[test]
    fn the_registry_reading_is_plausible() {
        if let Some(light) = read_light_theme() {
            assert!(light <= 1, "unexpected AppsUseLightTheme value {light}");
            assert_eq!(dark_mode(), dark_from_light(light));
        }
    }
}
