#![windows_subsystem = "windows"]

mod app;
mod calendar;
mod claude;
mod cursor;
mod desktop;
mod figure;
mod gpu;
mod media;
mod phone;
mod player;
mod scene;
mod spectrum;
mod still;
mod video;
mod view;
mod vitals;
mod weather;
mod widgets;

fn main() {
    use windows::Win32::{System::Com::*, UI::HiDpi::*};
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let r = match std::env::args().nth(1).as_deref() {
        Some("--player") => player::run(),
        Some("--still") => still::run(),
        _ => app::run(),
    };
    if let Err(e) = r {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
