//! The few things the window asks of Windows.

use eframe::egui::IconData;
use std::{path::PathBuf, process::Command};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, WPARAM},
        Graphics::{DirectWrite::*, Dwm::*},
        System::{Com::*, Registry::*, SystemInformation::GetLocalTime},
        UI::{
            Shell::{Common::COMDLG_FILTERSPEC, *},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, HSTRING, PCWSTR, Result, w},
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

/// The installed font families that can write text, sorted.
pub fn fonts() -> Vec<String> {
    let list = || -> Result<Vec<String>> {
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut all = None;
            write.GetSystemFontCollection(&mut all, false)?;
            let Some(all) = all else { return Ok(vec![]) };
            let name = |i| -> Result<Option<String>> {
                let family = all.GetFontFamily(i)?;
                if family.GetFont(0)?.IsSymbolFont().as_bool() {
                    return Ok(None);
                }
                let names = family.GetFamilyNames()?;
                let (mut at, mut found) = (0, BOOL(0));
                names.FindLocaleName(w!("en-us"), &mut at, &mut found)?;
                let at = if found.as_bool() { at } else { 0 };
                let mut text = vec![0; names.GetStringLength(at)? as usize + 1];
                names.GetString(at, &mut text)?;
                Ok(Some(String::from_utf16_lossy(&text[..text.len() - 1])))
            };
            Ok((0..all.GetFontFamilyCount()).filter_map(|i| name(i).ok().flatten()).collect())
        }
    };
    let mut fonts = list().unwrap_or_default();
    fonts.sort_by_key(|f| f.to_lowercase());
    fonts
}

pub fn app_running(class: &str) -> bool {
    find(Some(class), None).is_some()
}

pub fn post(class: &str, msg: u32, value: u32) {
    if let Some(hwnd) = find(Some(class), None) {
        unsafe {
            let _ = PostMessageW(Some(hwnd), msg, WPARAM(value as usize), LPARAM(0));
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
        dialog.Show(find(None, Some(crate::TITLE))).ok()?;
        let path = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        text.map(PathBuf::from)
    })
    .join()
    .ok()?
}

/// Gives the window's title bar the colour of the page below it. Windows 10 keeps its own.
pub fn color_title_bar(title: &str, [r, g, b]: [u8; 3]) {
    let Some(hwnd) = find(None, Some(title)) else { return };
    let color = COLORREF(u32::from_le_bytes([r, g, b, 0]));
    unsafe {
        let size = size_of_val(&color) as u32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, (&raw const color).cast(), size);
    }
}

/// The colour chosen in Windows' settings, light enough to see, as the app uses it for its bars.
pub fn accent() -> [u8; 3] {
    let (mut color, mut size) = (0u32, 4);
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\DWM"),
            w!("AccentColor"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut color).cast()),
            Some(&mut size),
        )
    };
    // Stored as alpha, blue, green, red.
    let [r, g, b, _] = color.to_le_bytes();
    if read.is_ok() { visible([r, g, b]) } else { [86, 204, 164] }
}

/// Mixes in white until the colour is about as bright as mid grey, which keeps its hue.
pub fn visible(color: [u8; 3]) -> [u8; 3] {
    let [r, g, b] = color.map(|c| c as f32);
    let bright = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let white = ((128.0 - bright) / (255.0 - bright).max(1.0)).max(0.0);
    [r, g, b].map(|c| (c + (255.0 - c) * white).round() as u8)
}

/// Year, month and day.
pub fn today() -> (i32, u32, u32) {
    let now = unsafe { GetLocalTime() };
    (now.wYear as i32, now.wMonth as u32, now.wDay as u32)
}

/// This PC's address on Tailscale, if that is running, and on the network.
pub fn addresses() -> (Option<String>, Option<String>) {
    // Connecting a UDP socket only picks a route; nothing is sent.
    let towards = |there: &str| {
        let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.connect((there, 9)).ok()?;
        Some(socket.local_addr().ok()?.ip().to_string())
    };
    let network = towards("192.0.2.1");
    // Tailscale's own DNS address, which only Tailscale routes differently.
    (towards("100.100.100.100").filter(|a| Some(a) != network.as_ref()), network)
}
