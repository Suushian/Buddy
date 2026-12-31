//! One Buddy per desktop session: a named mutex held for the life of the process.

use windows::core::*;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;

const NAME: PCWSTR = w!("Local\\Buddy.SingleInstance");

/// Holds the single-instance mutex; releasing it lets the next Buddy start.
pub struct Instance {
    handle: HANDLE,
}

impl Instance {
    /// Takes the single-instance mutex, or returns `None` when another Buddy already has it.
    pub fn acquire() -> Result<Option<Self>> {
        Self::acquire_named(NAME)
    }

    pub(crate) fn acquire_named(name: PCWSTR) -> Result<Option<Self>> {
        unsafe {
            let handle = CreateMutexW(None, false, name)?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                Ok(None)
            } else {
                Ok(Some(Self { handle }))
            }
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_instance_is_refused_until_the_first_is_dropped() {
        let name = w!("Local\\Buddy.Test.SingleInstance");
        let first = Instance::acquire_named(name).expect("first mutex");
        assert!(first.is_some());
        assert!(Instance::acquire_named(name)
            .expect("second mutex")
            .is_none());
        drop(first);
        let again = Instance::acquire_named(name).expect("third mutex");
        assert!(again.is_some());
    }
}
