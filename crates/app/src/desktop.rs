//! Windows that live behind the desktop icons, and what is covering the desktop.

use deskspace_core::{Monitor, Px};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, PCWSTR, Result, w},
};

pub const WALL_CLASS: PCWSTR = w!("DeskSpaceWall");

pub fn progman() -> Option<HWND> {
    unsafe { FindWindowW(w!("Progman"), None).ok() }
}

/// Where wallpaper windows go: their parent, and the window they must sit just below (if any).
fn wallpaper_layer() -> Option<(HWND, Option<HWND>)> {
    unsafe {
        let progman = progman()?;
        // Asks Explorer to split the icons from the wallpaper. Undocumented, but what every such app uses.
        SendMessageTimeoutW(progman, 0x052C, WPARAM(0xD), LPARAM(1), SMTO_NORMAL, 1000, None);
        let find_icons = |parent| FindWindowExW(Some(parent), None, w!("SHELLDLL_DefView"), None).ok();
        // Windows 11 24H2 and later keep the icons inside Progman.
        let raised = GetWindowLongPtrW(progman, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP.0 != 0;
        if raised && let Some(icons) = find_icons(progman) {
            return Some((progman, Some(icons)));
        }
        // Before that, the wallpaper is the WorkerW after the one holding the icons.
        let mut after = None;
        while let Ok(worker) = FindWindowExW(None, after, w!("WorkerW"), None) {
            if find_icons(worker).is_some() {
                return FindWindowExW(None, Some(worker), w!("WorkerW"), None).ok().map(|h| (h, None));
            }
            after = Some(worker);
        }
        Some((progman, find_icons(progman)))
    }
}

unsafe extern "system" fn wall_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

pub fn register_wall_class() -> Result<()> {
    unsafe {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wall_proc),
            hInstance: GetModuleHandleW(None)?.into(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: WALL_CLASS,
            ..Default::default()
        };
        RegisterClassExW(&class);
    }
    Ok(())
}

/// Pure black over one monitor's desktop and icons, below every other window.
/// It can't go behind the icons: only what the GPU presents shows up there.
pub fn black_window(m: &Monitor) -> Result<HWND> {
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW,
            WALL_CLASS,
            None,
            WS_POPUP,
            m.px.x,
            m.px.y,
            m.px.w,
            m.px.h,
            // Owned by the desktop, so "show desktop" keeps it.
            progman(),
            None,
            Some(GetModuleHandleW(None)?.into()),
            None,
        )?;
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
        lower(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        Ok(hwnd)
    }
}

/// Puts a window just above the desktop, below anything lowered before it.
pub fn lower(hwnd: HWND) {
    unsafe {
        // Usually the desktop is at the bottom, but Show Desktop can lift it above open windows instead of
        // minimizing them, so it is looked for everywhere.
        let mut floor = GetDesktopWindow();
        let mut directly_above = false;
        let mut next = GetTopWindow(None).and_then(|top| GetWindow(top, GW_HWNDLAST));
        while let Ok(w) = next {
            let mut pid = 0;
            GetWindowThreadProcessId(w, Some(&mut pid));
            if IsWindowVisible(w).as_bool() && !IsIconic(w).as_bool() && pid != std::process::id() {
                // Desktop replacements keep a see-through window over the real desktop. Below it, ours would
                // still be seen but never clicked.
                directly_above = is_shell(w) || directly_above && is_desktop(w);
                if directly_above {
                    floor = w;
                }
            }
            next = GetWindow(w, GW_HWNDPREV);
        }
        let above = GetWindow(floor, GW_HWNDPREV).unwrap_or(HWND_BOTTOM);
        if above != hwnd {
            // Without NOOWNERZORDER everything else owned by the desktop would move along.
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            let _ = SetWindowPos(hwnd, Some(above), 0, 0, 0, 0, flags);
        }
    }
}

/// Explorer's own desktop.
fn is_shell(hwnd: HWND) -> bool {
    let mut class = [0u16; 32];
    let len = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
    matches!(String::from_utf16_lossy(&class[..len]).as_str(), "Progman" | "WorkerW")
}

/// Explorer's desktop, or a replacement: a tool window without a title bar that fills a monitor.
fn is_desktop(hwnd: HWND) -> bool {
    unsafe {
        if is_shell(hwnd) {
            return true;
        }
        let style = WINDOW_STYLE(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32);
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
        let mut r = RECT::default();
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetWindowRect(hwnd, &mut r).is_err()
            || !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool()
        {
            return false;
        }
        // They stop a pixel short of the monitor's edge, so as not to count as a fullscreen app.
        let m = info.rcMonitor;
        let fills = r.left <= m.left + 2 && r.top <= m.top + 2 && r.right >= m.right - 2 && r.bottom >= m.bottom - 2;
        fills && style & WS_CAPTION != WS_CAPTION && ex.contains(WS_EX_TOOLWINDOW) && !ex.contains(WS_EX_TOPMOST)
    }
}

/// After Win+D, Windows 11 draws the wallpaper over widgets unless a window covers the space behind the
/// icons. This is that window: see-through, across all monitors.
pub fn anchor(mons: &[Monitor]) -> Option<HWND> {
    let left = mons.iter().map(|m| m.px.x).min()?;
    let top = mons.iter().map(|m| m.px.y).min()?;
    let right = mons.iter().map(|m| m.px.right()).max()?;
    let bottom = mons.iter().map(|m| m.px.bottom()).max()?;
    let hwnd = wall_window(Px { x: left, y: top, w: right - left, h: bottom - top }).ok()?;
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        let _ = ShowWindow(hwnd, SW_SHOWNA);
    }
    Some(hwnd)
}

/// A hidden window behind the icons.
pub fn wall_window(px: Px) -> Result<HWND> {
    unsafe {
        let (parent, below) = wallpaper_layer().ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW,
            WALL_CLASS,
            None,
            WS_POPUP,
            px.x,
            px.y,
            px.w,
            px.h,
            None,
            None,
            Some(GetModuleHandleW(None)?.into()),
            None,
        )?;
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
        SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_CHILD | WS_CLIPSIBLINGS).0 as isize);
        SetParent(hwnd, Some(parent))?;
        let mut at = [POINT { x: px.x, y: px.y }];
        MapWindowPoints(None, Some(parent), &mut at);
        SetWindowPos(
            hwnd,
            Some(below.unwrap_or(HWND_TOP)),
            at[0].x,
            at[0].y,
            px.w,
            px.h,
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )?;
        Ok(hwnd)
    }
}

/// For each monitor, whether a maximized or fullscreen window hides its wallpaper.
pub fn covered(mons: &[Monitor]) -> Vec<bool> {
    struct Search<'a> {
        mons: &'a [Monitor],
        covered: Vec<bool>,
    }
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        let s = unsafe { &mut *(data.0 as *mut Search) };
        if let Some(r) = unsafe { covering_rect(hwnd) } {
            let center = ((r.x + r.right()) / 2, (r.y + r.bottom()) / 2);
            for (m, covered) in s.mons.iter().zip(&mut s.covered) {
                *covered |= m.px.contains(center);
            }
        }
        true.into()
    }
    let mut s = Search { mons, covered: vec![false; mons.len()] };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&raw mut s as isize));
    }
    s.covered
}

/// The window's rectangle, if it is a real one that fills a monitor.
unsafe fn covering_rect(hwnd: HWND) -> Option<Px> {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        if !IsZoomed(hwnd).as_bool() {
            // Not maximized: only an app filling a whole screen counts, not a see-through overlay.
            let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
            if ex.0 & (WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 != 0 {
                return None;
            }
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).ok().ok()?;
            let s = info.rcMonitor;
            if r.left > s.left || r.top > s.top || r.right < s.right || r.bottom < s.bottom {
                return None;
            }
        }
        // Windows on other virtual desktops and suspended store apps are "cloaked".
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        let mut class = [0u16; 32];
        let len = GetClassNameW(hwnd, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..len]);
        if cloaked != 0 || matches!(class.as_str(), "Progman" | "WorkerW") {
            return None;
        }
        Some(Px { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
    }
}
