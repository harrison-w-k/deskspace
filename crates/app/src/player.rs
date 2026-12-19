//! `deskspace --player`: plays the video or effect behind the icons.
//!
//! A process of its own, so ending it gives back every byte the GPU driver and decoder took, and a
//! crash in either can't touch the mouse. The main app sends one byte whenever it changes which
//! monitors should move (bit per monitor) or how the wallpaper looks in the settings, and closing the pipe ends the player.

use crate::{
    desktop,
    gpu::{EFFECT_START, Gpu, Part, Source, effect_look},
    video::SECOND,
    view::View,
};
use deskspace_core::{Config, State, placed_monitors};
use std::{
    io::Read,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND},
        Graphics::{
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
        System::Threading::*,
        UI::WindowsAndMessaging::*,
    },
    core::{Interface, PCWSTR, Result},
};

struct Screen {
    hwnd: HWND,
    part: Part,
    chain: IDXGISwapChain1,
    target: ID3D11RenderTargetView,
    shown: bool,
}

pub fn run() -> Result<()> {
    let (moving, told) = (Arc::new(AtomicU8::new(0)), Arc::new(AtomicBool::new(false)));
    let (byte, tell, main_thread) = (moving.clone(), told.clone(), unsafe { GetCurrentThreadId() });
    std::thread::spawn(move || {
        let mut buf = [0u8; 1];
        while std::io::stdin().read_exact(&mut buf).is_ok() {
            byte.store(buf[0], Relaxed);
            tell.store(true, Relaxed);
            unsafe {
                let _ = PostThreadMessageW(main_thread, WM_NULL, Default::default(), Default::default());
            }
        }
        std::process::exit(0);
    });

    let mut config = Config::load();
    config.wallpaper = config.showing(&State::load()).clone();
    let mons = placed_monitors(&config);
    let mut view = View::new(&config, &mons);
    let gpu = Gpu::new()?;
    let mut source = gpu.open(&config, &mons)?;
    desktop::register_wall_class()?;
    let mut screens = vec![];
    for m in &mons {
        let hwnd = desktop::wall_window(m.px)?;
        let part = Part::of(m, &mons, &source, &config, true);
        let chain = swap_chain(&gpu.device, hwnd, part.pixels)?;
        let target = gpu.target(&unsafe { chain.GetBuffer(0)? })?;
        screens.push(Screen { hwnd, part, chain, target, shown: false });
    }

    let timer = unsafe {
        CreateWaitableTimerExW(None, PCWSTR::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)?
    };
    let step = SECOND / config.fps.clamp(1, 240) as i64;
    // The wall-clock moment that is time zero in the video.
    let mut zero: Option<Instant> = None;
    let mut last = i64::MIN / 2;
    let mut frames = 0i64;
    // Seconds of the effect, which may run faster or slower.
    let mut played = 0f64;
    loop {
        if told.swap(false, Relaxed) {
            let config = Config { wallpaper: config.wallpaper.clone(), ..Config::load() };
            if let Source::Effect { look, .. } = &mut source {
                *look = effect_look(&config);
            }
            for (s, m) in screens.iter_mut().zip(&mons) {
                s.part.recolour(&config, m);
                s.shown = false; // draws it again, even a picture that is holding still
            }
        }
        let on = moving.load(Relaxed);
        if on == 0 {
            zero = None;
            view.rest();
            pump(None);
            continue;
        }
        let time = match &mut source {
            Source::Video(v) => {
                // Half a millisecond of slack, so a 30 fps cap keeps every frame of a 30 fps video.
                let due = |t: i64| t - last >= step - 5000;
                let (time, looped) = v.next(due)?;
                if looped {
                    zero = None;
                } else if !due(time) {
                    continue;
                }
                time
            }
            Source::Effect { time, look, .. } => {
                frames += 1;
                played += step as f64 / SECOND as f64 * look.speed as f64;
                *time = EFFECT_START + played as f32;
                frames * step
            }
            Source::Scene(scene) => {
                frames += 1;
                scene.time = EFFECT_START + (frames * step) as f32 / SECOND as f32;
                frames * step
            }
            Source::Image { .. } => {
                frames += 1;
                frames * step
            }
        };
        last = time;
        let now = Instant::now();
        let due = *zero.get_or_insert(now - Duration::from_nanos(time.max(0) as u64 * 100))
            + Duration::from_nanos(time.max(0) as u64 * 100);
        match due.checked_duration_since(now) {
            Some(wait) => wait_for(timer, wait),
            // Fell behind (sleep, a busy PC): carry on from here instead of racing to catch up.
            None if now - due > Duration::from_millis(250) => zero = None,
            None => {}
        }
        let turned = view.update();
        let moving = match &source {
            Source::Image { .. } => false,
            Source::Scene(s) => s.moving,
            Source::Effect { look, .. } => look.speed > 0.0,
            _ => true,
        };
        for (i, s) in screens.iter_mut().enumerate() {
            let seen = on & (1 << i.min(7)) != 0;
            // A picture only changes with the point of view.
            if seen && (turned || !s.shown || moving) {
                gpu.draw(&source, &s.part, view.eye(), &s.target)?;
                unsafe {
                    s.chain.Present(0, DXGI_PRESENT(0)).ok()?;
                    if !s.shown {
                        s.shown = true;
                        let _ = ShowWindow(s.hwnd, SW_SHOWNA);
                    }
                }
            }
        }
    }
}

fn swap_chain(device: &ID3D11Device, hwnd: HWND, (w, h): (u32, u32)) -> Result<IDXGISwapChain1> {
    unsafe {
        let factory: IDXGIFactory2 = device.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: w,
            Height: h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            ..Default::default()
        };
        factory.CreateSwapChainForHwnd(device, hwnd, &desc, None, None)
    }
}

/// Handles window messages until `timer` fires, or without one until any message comes.
fn pump(timer: Option<HANDLE>) {
    unsafe {
        let handles = timer.map(|t| [t]);
        let handles = handles.as_ref().map(|h| h.as_slice());
        loop {
            let woke = MsgWaitForMultipleObjectsEx(handles, INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            if timer.is_some() && woke.0 == 0 {
                return;
            }
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            if timer.is_none() {
                return;
            }
        }
    }
}

fn wait_for(timer: HANDLE, wait: Duration) {
    // Negative means "from now".
    let due = -(wait.as_nanos() as i64 / 100).max(1);
    if unsafe { SetWaitableTimer(timer, &due, 0, None, None, false) }.is_ok() {
        pump(Some(timer));
    }
}
