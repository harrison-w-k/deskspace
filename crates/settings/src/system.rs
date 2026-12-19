//! The few things the window asks of Windows.

use eframe::egui::IconData;
use std::{path::PathBuf, process::Command};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Com::*,
        UI::{
            Shell::{Common::COMDLG_FILTERSPEC, *},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

pub const VIDEOS: [&str; 7] = ["mp4", "m4v", "mov", "webm", "mkv", "wmv", "avi"];

fn find(class: Option<&str>, title: Option<&str>) -> Option<HWND> {
    let (class, title) = (class.map(HSTRING::from), title.map(HSTRING::from));
    let raw = |s: &Option<HSTRING>| s.as_ref().map_or(PCWSTR::null(), |s| PCWSTR(s.as_ptr()));
    unsafe { FindWindowW(raw(&class), raw(&title)).ok() }
}

pub fn focus_existing(title: &str) -> bool {
    let Some(hwnd) = find(None, Some(title)) else { return false };
    unsafe {
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = SetForegroundWindow(hwnd);
    }
    true
}

pub fn app_running(class: &str) -> bool {
    find(Some(class), None).is_some()
}

pub fn post(class: &str, msg: u32) {
    if let Some(hwnd) = find(Some(class), None) {
        unsafe {
            let _ = PostMessageW(Some(hwnd), msg, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn start_app() -> bool {
    let exe = std::env::current_exe().unwrap_or_default().with_file_name("deskspace.exe");
    Command::new(exe).spawn().is_ok()
}

/// The taskbar icon: the 256 px image in deskspace.ico is a PNG at the end of the file.
pub fn icon() -> IconData {
    let ico = include_bytes!("../../../assets/deskspace.ico");
    let last = 6 + 16 * (u16::from_le_bytes([ico[4], ico[5]]) as usize - 1);
    let offset = u32::from_le_bytes(ico[last + 12..last + 16].try_into().unwrap()) as usize;
    eframe::icon_data::from_png_bytes(&ico[offset..]).unwrap_or_default()
}

/// Windows' file picker. Runs on its own thread because it needs a different COM mode than the window.
pub fn pick_file() -> Option<PathBuf> {
    std::thread::spawn(|| unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let videos = VIDEOS.map(|e| format!("*.{e}")).join(";");
        let pictures = "*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.gif;*.tif;*.tiff;*.heic;*.avif";
        let all = HSTRING::from(format!("{pictures};{videos}"));
        dialog
            .SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Pictures and videos"), pszSpec: PCWSTR(all.as_ptr()) }])
            .ok()?;
        dialog.Show(find(None, Some(super::TITLE))).ok()?;
        let path = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        text.map(PathBuf::from)
    })
    .join()
    .ok()?
}
