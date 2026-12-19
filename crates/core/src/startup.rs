//! Starting with Windows, through the usual per-user Run key.

use std::path::Path;
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::*,
    },
    core::{HSTRING, PCWSTR, w},
};

const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("DeskSpace");

pub fn enabled() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, KEY, NAME, RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}

/// Returns whether it worked.
pub fn set(on: bool, exe: &Path) -> bool {
    unsafe {
        if on {
            let command = HSTRING::from(format!("\"{}\"", exe.display()));
            let bytes = (command.len() as u32 + 1) * 2;
            RegSetKeyValueW(HKEY_CURRENT_USER, KEY, NAME, REG_SZ.0, Some(command.as_ptr().cast()), bytes)
                == ERROR_SUCCESS
        } else {
            matches!(RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME), ERROR_SUCCESS | ERROR_FILE_NOT_FOUND)
        }
    }
}

#[cfg(test)]
mod tests {
    /// Changes the real setting for a moment, so it only runs when asked for.
    #[test]
    #[ignore]
    fn turns_on_and_off() {
        assert!(!super::enabled(), "already on; not touching it");
        assert!(super::set(true, std::path::Path::new(r"C:\a b\deskspace.exe")) && super::enabled());
        assert!(super::set(false, std::path::Path::new("")) && !super::enabled());
    }
}
