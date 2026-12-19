//! Moves the cursor between monitors the way they physically sit, through a low-level mouse hook.

use deskspace_core::layout::{Zone, cross};
use std::{cell::RefCell, sync::mpsc, thread::JoinHandle};
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, POINT, RECT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::WindowsAndMessaging::*,
};

thread_local!(static ZONES: RefCell<Vec<Zone>> = const { RefCell::new(vec![]) });

/// The hook, on a thread of its own so nothing else in the app can delay the mouse. Dropping it unhooks.
pub struct Cursor {
    thread: u32,
    join: Option<JoinHandle<()>>,
}

impl Cursor {
    pub fn start(zones: Vec<Zone>) -> Option<Self> {
        let (tx, rx) = mpsc::channel();
        let join = std::thread::Builder::new()
            .stack_size(128 * 1024)
            .spawn(move || unsafe {
                ZONES.set(zones);
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
                let module = GetModuleHandleW(None).ok().map(Into::into);
                let Ok(hook) = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0) else { return };
                let _ = tx.send(GetCurrentThreadId());
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
                let _ = UnhookWindowsHookEx(hook);
            })
            .ok()?;
        Some(Self { thread: rx.recv().ok()?, join: Some(join) })
    }
}

impl Drop for Cursor {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        let _ = self.join.take().map(JoinHandle::join);
    }
}

/// A game or app is holding the cursor inside an area of its own.
fn confined() -> bool {
    let mut clip = RECT::default();
    unsafe {
        GetClipCursor(&mut clip).is_ok()
            && (clip.right - clip.left < GetSystemMetrics(SM_CXVIRTUALSCREEN)
                || clip.bottom - clip.top < GetSystemMetrics(SM_CYVIRTUALSCREEN))
    }
}

unsafe extern "system" fn on_mouse(code: i32, msg: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && msg.0 == WM_MOUSEMOVE as usize {
        let info = unsafe { &*(data.0 as *const MSLLHOOKSTRUCT) };
        let mut at = POINT::default();
        // Injected moves (remote control, ShadowDesk) already say exactly where they want to be.
        if info.flags & LLMHF_INJECTED == 0 && unsafe { GetCursorPos(&mut at) }.is_ok() {
            let to = ZONES.with_borrow(|z| cross(z, (at.x, at.y), (info.pt.x, info.pt.y)));
            if let Some((x, y)) = to
                && !confined()
            {
                unsafe {
                    let _ = SetCursorPos(x, y);
                }
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, msg, data) }
}
