//! The background app: tray icon, widgets, and deciding what should be running right now.

use crate::{
    calendar, claude,
    cursor::Cursor,
    desktop, media, phone, spectrum, weather,
    widgets::{self, COVER, Data, Painter, Scene},
};
use chrono::{Local, Timelike};
use deskspace_core::{
    Config, MAIN_CLASS, Monitor, State, WM_RELOAD, Wallpaper, WidgetKind,
    config::{Follow, Phone, Position},
     layout::Zone,
    placed_monitors, secret,
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    io::Write,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        System::{
            LibraryLoader::GetModuleHandleW, Power::*, RemoteDesktop::*, SystemServices::GUID_CONSOLE_DISPLAY_STATE,
            Threading::*,
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook},
            Input::KeyboardAndMouse::*,
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, Result, w},
};

const WM_TRAY: u32 = WM_APP + 2;
/// A background thread has something new: lparam is a boxed `News`.
const WM_NEWS: u32 = WM_APP + 3;
const WM_MEDIA_CHANGED: u32 = WM_APP + 4;
/// The visualizer has new bars.
const WM_BARS: u32 = WM_APP + 8;
/// Something about power, the lock screen or the display changed. Posted, so it is never handled mid-change.
const WM_SYSTEM: u32 = WM_APP + 5;
/// A widget was clicked (lparam: where) or moved. wparam is its window.
const WM_CLICKED: u32 = WM_APP + 6;
const WM_MOVED: u32 = WM_APP + 7;

const TIMER_MINUTE: usize = 1;
const TIMER_WATCH: usize = 2;
const TIMER_REBUILD: usize = 3;
const TIMER_RESTACK: usize = 4;
const TIMER_SETTLED: usize = 5;

const HOTKEY_GOODNIGHT: i32 = 1;
const HOTKEY_CURSOR: i32 = 2;

const MENU_OPEN: usize = 1;
const MENU_GOODNIGHT: usize = 2;
const MENU_PAUSE: usize = 3;
const MENU_CURSOR: usize = 4;
const MENU_QUIT: usize = 5;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WIDGET_CLASS: PCWSTR = w!("DeskSpaceWidget");

enum News {
    Weather(std::result::Result<weather::Weather, String>),
    Calendar(std::result::Result<Vec<calendar::Event>, String>),
    Claude(std::result::Result<claude::Limits, String>),
    Media(Option<media::Media>),
    Phone(u8),
}

struct Widget {
    kind: WidgetKind,
    hwnd: HWND,
    monitor: usize,
}

struct App {
    hwnd: HWND,
    config: Config,
    state: State,
    mons: Vec<Monitor>,
    cursor: Option<Cursor>,
    cursor_off: bool,
    still: Option<Child>,
    player: Option<Child>,
    player_crashes: u32,
    moving: u8,
    all_covered_since: Option<Instant>,
    anchor: Option<HWND>,
    black: Vec<HWND>,
    goodnight: bool,
    paused: bool,
    locked: bool,
    display_off: bool,
    battery: bool,
    widgets: Vec<Widget>,
    painter: Option<Painter>,
    data: Data,
    due: BTreeMap<WidgetKind, Instant>,
    listener: Option<spectrum::Listener>,
    phone: Option<phone::Listener>,
    watching_media: bool,
    taskbar_created: u32,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

/// HWND isn't Send, though posting to a window from any thread is fine.
#[derive(Clone, Copy)]
struct Post(isize);
impl Post {
    fn news(self, news: News) {
        let raw = Box::into_raw(Box::new(news));
        unsafe {
            if PostMessageW(Some(HWND(self.0 as _)), WM_NEWS, WPARAM(0), LPARAM(raw as isize)).is_err() {
                drop(Box::from_raw(raw));
            }
        }
    }
    fn send(self, msg: u32) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.0 as _)), msg, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn run() -> Result<()> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        // Held until the process ends.
        let _only_one = CreateMutexW(None, true, w!("DeskSpaceRunning"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            open_settings();
            return Ok(());
        }
        let class_name = HSTRING::from(MAIN_CLASS);
        let class = |name, proc, cursor| WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hCursor: cursor,
            lpszClassName: name,
            ..Default::default()
        };
        let arrow = LoadCursorW(None, IDC_ARROW)?;
        RegisterClassExW(&class(PCWSTR(class_name.as_ptr()), main_proc, arrow));
        RegisterClassExW(&class(WIDGET_CLASS, widget_proc, arrow));
        desktop::register_wall_class()?;
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            &class_name,
            w!("DeskSpace"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;

        let first_run = !deskspace_core::config::dir().join("config.json").exists();
        let state = State::load();
        let app = App {
            hwnd,
            config: Config::load(),
            data: Data { phone: state.phone, ..Default::default() },
            state,
            mons: vec![],
            cursor: None,
            cursor_off: false,
            still: None,
            player: None,
            player_crashes: 0,
            moving: 0,
            all_covered_since: None,
            anchor: None,
            black: vec![],
            goodnight: false,
            paused: false,
            locked: false,
            display_off: false,
            battery: on_battery(),
            widgets: vec![],
            painter: None,
            due: BTreeMap::new(),
            listener: None,
            phone: None,
            watching_media: false,
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
        };
        app.tray_icon();
        APP.set(Some(app));
        with_app(App::rebuild);

        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        let _ = RegisterPowerSettingNotification(
            HANDLE(hwnd.0),
            &GUID_CONSOLE_DISPLAY_STATE,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(foreground_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        // Another app may own a shortcut already; the tray menu still works then.
        let _ = RegisterHotKey(Some(hwnd), HOTKEY_GOODNIGHT, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'G' as u32);
        let _ = RegisterHotKey(
            Some(hwnd),
            HOTKEY_CURSOR,
            MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
            b'M' as u32,
        );
        if first_run {
            open_settings();
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
        APP.with(|a| a.take().map(App::close));
    }
    Ok(())
}

fn on_battery() -> bool {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.is_ok() && (s.ACLineStatus == 0 || s.SystemStatusFlag == 1)
}

fn beside_us(name: &str) -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name(name)
}

fn open_settings() {
    if Command::new(beside_us("deskspace-settings.exe")).spawn().is_err() {
        unsafe {
            MessageBoxW(
                None,
                w!("deskspace-settings.exe should be in the same folder as deskspace.exe."),
                w!("DeskSpace"),
                MB_ICONWARNING,
            );
        }
    }
}

fn helper(mode: &str) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap_or_default());
    c.arg(mode).creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null());
    c
}

impl App {
    fn post(&self) -> Post {
        Post(self.hwnd.0 as isize)
    }

    fn animated(&self) -> bool {
        match self.config.wallpaper {
            Wallpaper::Windows => false,
            Wallpaper::Image { .. } => self.config.follow != Follow::Nothing,
            Wallpaper::Video { .. } | Wallpaper::Effect { .. } | Wallpaper::Scene { .. } => true,
        }
    }

    /// Starts over from the saved settings and the monitors connected now.
    fn rebuild(&mut self) {
        self.config = Config::load();
        self.mons = placed_monitors(&self.config);
        self.player_crashes = 0;
        self.stop_player();
        self.set_cursor();

        // Draw new stills only if something they show has changed.
        let file = match &self.config.wallpaper {
            Wallpaper::Image { path } | Wallpaper::Video { path } | Wallpaper::Scene { path } => {
                path.metadata().and_then(|m| m.modified()).ok()
            }
            _ => None,
        };
        let screens: Vec<_> = self.mons.iter().map(|m| (&m.path, m.px, m.mm)).collect();
        let follows = self.config.follow != Follow::Nothing;
        let still_of =
            format!("{:?} {:?} {follows} {file:?} {screens:?}", self.config.wallpaper, self.config.framing);
        let untouched = self.state.still_of.is_empty() && self.config.wallpaper == Wallpaper::Windows;
        if still_of != self.state.still_of && !untouched {
            if let Some(mut old) = self.still.take() {
                let _ = old.kill();
                let _ = old.wait();
            }
            self.still = helper("--still").spawn().ok();
            self.state.still_of = still_of;
            let _ = self.state.save();
        }
        unsafe {
            if let Some(old) = self.anchor.take() {
                let _ = DestroyWindow(old);
            }
        }
        self.anchor = desktop::anchor(&self.mons);
        if self.goodnight {
            self.blacken();
        }
        self.listen_for_phone();
        self.build_widgets();
        self.decide();
    }

    fn set_cursor(&mut self) {
        self.cursor = None; // unhooks first
        // With one monitor there is nothing to cross, so the mouse isn't touched at all.
        if self.config.cursor && !self.cursor_off && self.mons.len() > 1 {
            self.cursor = Cursor::start(self.mons.iter().map(|m| Zone { px: m.px, mm: m.mm }).collect());
        }
    }

    // Wallpaper

    /// Runs or stops the player, whichever fits the moment, and keeps the watch timer only while needed.
    fn decide(&mut self) {
        if let Some(still) = &mut self.still
            && !matches!(still.try_wait(), Ok(None))
        {
            let worked = self.still.take().is_some_and(|mut s| s.wait().is_ok_and(|s| s.success()));
            if !worked {
                self.state.still_of.clear(); // try again next time
                let _ = self.state.save();
            }
        }
        self.listen();
        let play = self.animated()
            && !(self.battery || self.locked || self.display_off || self.goodnight || self.paused)
            && self.still.is_none()
            && self.player_crashes < 3;
        if play {
            self.play();
        } else {
            self.stop_player();
        }
        unsafe {
            if self.still.is_some() {
                SetTimer(Some(self.hwnd), TIMER_WATCH, 200, None);
            } else if play {
                SetTimer(Some(self.hwnd), TIMER_WATCH, 1000, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_WATCH);
            }
        }
    }

    /// Listens for the visualizer only while someone could see it.
    fn listen(&mut self) {
        let widget = self.widgets.iter().find(|w| w.kind == WidgetKind::Visualizer);
        match widget.filter(|_| !(self.battery || self.locked || self.display_off || self.goodnight)) {
            Some(w) if self.listener.is_none() => {
                let post = self.post();
                self.listener =
                    Some(spectrum::Listener::start(self.mons[w.monitor].clone(), move || post.send(WM_BARS)));
            }
            None if self.listener.take().is_some() => {
                self.data.bars = Default::default();
                self.paint(|k| k == WidgetKind::Visualizer);
            }
            _ => {}
        }
    }

    /// Opens the port only while the widget is shown and set up.
    fn listen_for_phone(&mut self) {
        let key = self.config.phone.clone().filter(|_| self.config.widgets.contains_key(&WidgetKind::Phone));
        if self.phone.as_ref().map(|l| &l.key) == key.as_ref() {
            return;
        }
        self.phone = None; // frees the port first
        if let Some(key) = key {
            let post = self.post();
            self.phone = phone::Listener::start(key, move |level| post.news(News::Phone(level))).ok();
        }
        self.data.phone_listening = self.phone.is_some();
    }

    fn play(&mut self) {
        let covered = desktop::covered(&self.mons);
        let mask = covered.iter().take(8).enumerate().fold(0, |m, (i, &c)| if c { m } else { m | 1 << i });
        if let Some(p) = &mut self.player
            && !matches!(p.try_wait(), Ok(None))
        {
            self.player = None;
            self.player_crashes += 1;
        }
        if mask == 0 {
            // Nothing to see. Pause at once; after a while give the memory back too.
            let since = *self.all_covered_since.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_secs(10) {
                self.stop_player();
                return;
            }
        } else {
            self.all_covered_since = None;
            if self.player.is_none() {
                self.player = helper("--player").stdin(Stdio::piped()).spawn().ok();
                self.moving = 0;
            }
        }
        if mask != self.moving
            && let Some(pipe) = self.player.as_mut().and_then(|p| p.stdin.as_mut())
            && pipe.write_all(&[mask]).and_then(|_| pipe.flush()).is_ok()
        {
            self.moving = mask;
        }
    }

    fn stop_player(&mut self) {
        if let Some(mut p) = self.player.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
    }

    // Goodnight

    fn set_goodnight(&mut self, on: bool) {
        self.goodnight = on;
        if on {
            self.blacken();
        } else {
            self.unblacken();
        }
        for w in &self.widgets {
            if w.kind != WidgetKind::Goodnight {
                unsafe {
                    let _ = ShowWindow(w.hwnd, if on { SW_HIDE } else { SW_SHOWNA });
                }
            }
        }
        self.restack();
        self.paint_all();
        self.decide();
        self.refresh();
    }

    fn blacken(&mut self) {
        self.unblacken();
        self.black = self.mons.iter().filter_map(|m| desktop::black_window(m).ok()).collect();
    }

    fn unblacken(&mut self) {
        for hwnd in self.black.drain(..) {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }

    // Widgets

    fn build_widgets(&mut self) {
        self.listener = None; // its monitor may have changed
        for w in self.widgets.drain(..) {
            unsafe {
                let _ = DestroyWindow(w.hwnd);
            }
        }
        // Drawing needs fonts and Direct2D, which cost memory: only load them if there are widgets.
        self.painter = if self.config.widgets.is_empty() { None } else { Painter::new().ok() };
        let primary = self.mons.iter().position(|m| m.primary).unwrap_or(0);
        for (&kind, assigned) in &self.config.widgets {
            let find = |key: &String| self.mons.iter().position(|m| m.key == *key);
            let dragged = self.state.positions.get(&kind).filter(|p| p.assigned == *assigned);
            let monitor = dragged
                .and_then(|p| find(&p.monitor))
                .or_else(|| assigned.as_ref().and_then(find))
                .unwrap_or(primary);
            let made = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    WIDGET_CLASS,
                    &HSTRING::from(kind.label()),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    // Owned by the desktop, so "show desktop" keeps it.
                    desktop::progman(),
                    None,
                    GetModuleHandleW(None).ok().map(Into::into),
                    None,
                )
            };
            if let Ok(hwnd) = made
                && !self.mons.is_empty()
            {
                self.widgets.push(Widget { kind, hwnd, monitor });
            }
        }
        self.due.clear();
        self.paint_all();
        self.place_widgets();
        for w in &self.widgets {
            if !self.goodnight || w.kind == WidgetKind::Goodnight {
                unsafe {
                    let _ = ShowWindow(w.hwnd, SW_SHOWNA);
                }
            }
        }
        let wants_media = self.config.widgets.contains_key(&WidgetKind::Media);
        if wants_media != self.watching_media {
            self.watching_media = wants_media;
            if wants_media {
                let post = self.post();
                background(move || {
                    let _ = media::watch(move || post.send(WM_MEDIA_CHANGED));
                });
            } else {
                media::unwatch();
            }
        }
        self.refresh();
    }

    /// Where each widget goes: where it was dragged, or in a column down the right side.
    fn place_widgets(&self) {
        let mut column = vec![24.0f32; self.mons.len()];
        for w in &self.widgets {
            let m = &self.mons[w.monitor];
            let (dw, dh) = widgets::size(w.kind, &self.data);
            let (pw, ph) = ((dw * m.scale) as i32, (dh * m.scale) as i32);
            let dragged = self.state.positions.get(&w.kind).filter(|p| {
                p.monitor == m.key && Some(&p.assigned) == self.config.widgets.get(&w.kind)
            });
            let (x, y) = match dragged {
                Some(p) => (m.px.x + (p.x * m.px.w as f64) as i32, m.px.y + (p.y * m.px.h as f64) as i32),
                None => {
                    let y = column[w.monitor];
                    column[w.monitor] += dh + 12.0;
                    (m.px.right() - pw - (24.0 * m.scale) as i32, m.px.y + (y * m.scale) as i32)
                }
            };
            let x = x.clamp(m.px.x, (m.px.right() - pw).max(m.px.x));
            let y = y.clamp(m.px.y, (m.px.bottom() - ph).max(m.px.y));
            unsafe {
                let _ = SetWindowPos(w.hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
        self.restack();
    }

    /// Widgets just above the desktop, with goodnight's black between the two.
    fn restack(&self) {
        for &hwnd in self.widgets.iter().map(|w| &w.hwnd).chain(&self.black) {
            desktop::lower(hwnd);
        }
    }

    fn paint(&self, only: impl Fn(WidgetKind) -> bool) {
        let Some(painter) = &self.painter else { return };
        let scene =
            Scene { config: &self.config, data: &self.data, now: Local::now(), goodnight: self.goodnight };
        for w in &self.widgets {
            if only(w.kind) && (!self.goodnight || w.kind == WidgetKind::Goodnight) {
                let _ = painter.paint(w.hwnd, w.kind, self.mons[w.monitor].scale, &scene);
            }
        }
    }

    fn paint_all(&self) {
        self.paint(|_| true);
    }

    /// Fetches whatever is due, and sets the clock to wake at the next minute.
    fn refresh(&mut self) {
        let now = Local::now();
        unsafe {
            let to_next_minute = 60_000 - (now.second() * 1000 + now.timestamp_subsec_millis().min(999));
            SetTimer(Some(self.hwnd), TIMER_MINUTE, to_next_minute + 20, None);
        }
        if self.goodnight || self.locked || self.display_off {
            return; // nobody is looking; waking up refreshes
        }
        // On battery everything is looked up a quarter as often.
        let slower = if self.battery { 4 } else { 1 };
        for (kind, minutes) in [(WidgetKind::Weather, 15), (WidgetKind::Calendar, 5), (WidgetKind::Claude, 10)] {
            let shown = self.config.widgets.contains_key(&kind);
            if !shown || self.due.get(&kind).is_some_and(|&at| Instant::now() < at) {
                continue;
            }
            self.due.insert(kind, Instant::now() + Duration::from_secs(minutes * 60 * slower - 5));
            let post = self.post();
            match kind {
                WidgetKind::Weather => {
                    let (Some(city), f) = (self.config.city.clone(), self.config.fahrenheit) else { continue };
                    background(move || post.news(News::Weather(weather::fetch(&city, f))));
                }
                WidgetKind::Calendar => {
                    let Some(hidden) = self.config.calendar.clone() else { continue };
                    background(move || {
                        let url = secret::unprotect(&hidden).ok_or("add the address again in DeskSpace".to_string());
                        post.news(News::Calendar(url.and_then(|u| calendar::fetch(&u, now))));
                    });
                }
                _ => background(move || post.news(News::Claude(claude::fetch()))),
            }
        }
    }

    fn receive(&mut self, news: News) {
        let soon = Instant::now() + Duration::from_secs(50);
        let kind = match news {
            News::Weather(w) => {
                if w.is_err() {
                    self.due.insert(WidgetKind::Weather, soon);
                }
                // Old weather beats an error while the connection is briefly gone.
                if w.is_ok() || !matches!(self.data.weather, Some(Ok(_))) {
                    self.data.weather = Some(w);
                }
                WidgetKind::Weather
            }
            News::Calendar(c) => {
                if c.is_err() {
                    self.due.insert(WidgetKind::Calendar, soon);
                }
                if c.is_ok() || !matches!(self.data.calendar, Some(Ok(_))) {
                    self.data.calendar = Some(c);
                }
                WidgetKind::Calendar
            }
            News::Claude(c) => {
                // Ask again as soon as a limit has reset.
                if let Some(wait) = c.as_ref().ok().and_then(|l| l.next_reset()).map(|t| t - Local::now())
                    && let Ok(wait) = (wait + chrono::Duration::seconds(5)).to_std()
                    && let Some(due) = self.due.get_mut(&WidgetKind::Claude)
                {
                    *due = (*due).min(Instant::now() + wait);
                }
                // A failed look-up leaves the last answer up, until a reset makes it wrong.
                let holds = |l: &claude::Limits| l.next_reset().is_some_and(|t| t > Local::now());
                if c.is_ok() || !matches!(&self.data.claude, Some(Ok(l)) if holds(l)) {
                    self.data.claude = Some(c);
                }
                WidgetKind::Claude
            }
            News::Media(m) => {
                self.data.media = m;
                WidgetKind::Media
            }
            News::Phone(level) => {
                self.data.phone = Some(Phone { level, at: Local::now().timestamp() });
                self.state.phone = self.data.phone;
                let _ = self.state.save();
                WidgetKind::Phone
            }
        };
        self.paint(|k| k == kind);
        if matches!(kind, WidgetKind::Calendar | WidgetKind::Claude | WidgetKind::Phone) {
            self.place_widgets(); // their height follows what they show
        }
    }

    fn read_media(&self) {
        let Some(w) = self.widgets.iter().find(|w| w.kind == WidgetKind::Media) else { return };
        let (post, size) = (self.post(), (COVER * self.mons[w.monitor].scale) as u32);
        background(move || post.news(News::Media(media::read(size))));
    }

    fn every_minute(&mut self) {
        // Events end and start while the list itself is unchanged.
        if let Some(Ok(events)) = &mut self.data.calendar {
            let (before, now) = (events.len(), Local::now());
            events.retain(|e| e.end > now);
            if events.len() != before {
                self.place_widgets();
            }
        }
        use WidgetKind::*;
        self.paint(|k| matches!(k, Clock | Date | Calendar | Claude | Phone));
        self.refresh();
    }

    fn clicked(&mut self, hwnd: HWND, at: LPARAM) {
        let Some(w) = self.widgets.iter().find(|w| w.hwnd == hwnd) else { return };
        let scale = self.mons[w.monitor].scale;
        let (x, y) = ((at.0 & 0xFFFF) as f32 / scale, (at.0 >> 16 & 0xFFFF) as f32 / scale);
        match w.kind {
            WidgetKind::Goodnight => self.set_goodnight(!self.goodnight),
            WidgetKind::Media => {
                if let Some(command) = widgets::media_button(x, y) {
                    background(move || media::send(command));
                }
            }
            WidgetKind::Weather if self.config.city.is_none() => open_settings(),
            WidgetKind::Calendar if self.config.calendar.is_none() => open_settings(),
            WidgetKind::Phone if self.config.phone.is_none() => open_settings(),
            _ => {}
        }
    }

    fn moved(&mut self, hwnd: HWND) {
        let mut r = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut r) }.is_err() {
            return;
        }
        let center = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let Some(w) = self.widgets.iter_mut().find(|w| w.hwnd == hwnd) else { return };
        if let Some(i) = self.mons.iter().position(|m| m.px.contains(center)) {
            w.monitor = i;
        }
        let (m, kind) = (&self.mons[w.monitor], w.kind);
        let place = Position {
            assigned: self.config.widgets.get(&kind).cloned().flatten(),
            monitor: m.key.clone(),
            x: (r.left - m.px.x) as f64 / m.px.w as f64,
            y: (r.top - m.px.y) as f64 / m.px.h as f64,
        };
        self.state.positions.insert(kind, place);
        let _ = self.state.save();
        if kind == WidgetKind::Visualizer {
            self.listener = None;
            self.listen();
        }
        self.paint(|k| k == kind); // the monitor's scaling may differ
        self.place_widgets();
    }

    // Tray

    fn tray(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            ..Default::default()
        }
    }

    fn tray_icon(&self) {
        unsafe {
            let mut icon = NOTIFYICONDATAW {
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
                uCallbackMessage: WM_TRAY,
                // winresource gives the first icon the number 1.
                hIcon: GetModuleHandleW(None)
                    .and_then(|m| LoadIconW(Some(m.into()), PCWSTR(1 as _)))
                    .unwrap_or_default(),
                ..self.tray()
            };
            for (to, from) in icon.szTip.iter_mut().zip("DeskSpace".encode_utf16()) {
                *to = from;
            }
            let _ = Shell_NotifyIconW(NIM_ADD, &icon);
        }
    }

    fn system_changed(&mut self) {
        let battery = on_battery();
        if battery != self.battery {
            self.battery = battery;
        }
        self.decide();
        if !self.locked && !self.display_off {
            self.paint_all();
            self.refresh();
        }
    }

    fn close(mut self) {
        self.stop_player();
        self.unblacken();
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.tray());
        }
    }
}

fn background(work: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(work);
}

/// Shows the tray menu. Must not hold the app, since other messages arrive while it is open.
fn tray_menu(hwnd: HWND) {
    let Some((goodnight, paused, animated, cursor, several)) =
        with_app(|a| (a.goodnight, a.paused, a.animated(), a.cursor.is_some(), a.mons.len() > 1))
    else {
        return;
    };
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let flags = |checked, enabled| {
            (if checked { MF_CHECKED } else { MF_UNCHECKED }) | (if enabled { MF_ENABLED } else { MF_GRAYED })
        };
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN, w!("Open DeskSpace"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, flags(goodnight, true), MENU_GOODNIGHT, w!("Goodnight\tCtrl+Alt+G"));
        let _ = AppendMenuW(menu, flags(paused, animated), MENU_PAUSE, w!("Pause wallpaper"));
        let label = if several { w!("Align cursor\tCtrl+Alt+Shift+M") } else { w!("Align cursor (one monitor)") };
        let _ = AppendMenuW(menu, flags(cursor, several), MENU_CURSOR, label);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("Quit"));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Without this, clicking elsewhere wouldn't close the menu.
        let _ = SetForegroundWindow(hwnd);
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
        match picked.0 as usize {
            MENU_OPEN => open_settings(),
            MENU_GOODNIGHT => drop(with_app(|a| a.set_goodnight(!a.goodnight))),
            MENU_PAUSE => drop(with_app(|a| {
                a.paused = !a.paused;
                a.decide();
            })),
            MENU_CURSOR => drop(with_app(toggle_cursor)),
            MENU_QUIT => PostQuitMessage(0),
            _ => {}
        }
    }
}

fn toggle_cursor(a: &mut App) {
    a.cursor_off = !a.cursor_off;
    a.set_cursor();
}

/// Showing the desktop and leaving it both reorder windows. Restack soon after, and again once
/// Windows has surely finished.
unsafe extern "system" fn foreground_changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    with_app(|a| unsafe {
        SetTimer(Some(a.hwnd), TIMER_RESTACK, 150, None);
        SetTimer(Some(a.hwnd), TIMER_SETTLED, 1000, None);
    });
}

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NEWS => {
                let news = Box::from_raw(l.0 as *mut News);
                with_app(|a| a.receive(*news));
            }
            WM_TIMER => match w.0 {
                TIMER_MINUTE => drop(with_app(App::every_minute)),
                TIMER_WATCH => drop(with_app(App::decide)),
                id @ (TIMER_RESTACK | TIMER_SETTLED) => {
                    let _ = KillTimer(Some(hwnd), id);
                    with_app(|a| a.restack());
                }
                _ => {
                    let _ = KillTimer(Some(hwnd), TIMER_REBUILD);
                    with_app(App::rebuild);
                }
            },
            WM_RELOAD => drop(SetTimer(Some(hwnd), TIMER_REBUILD, 50, None)),
            // Monitors come and go in bursts; wait for it to settle.
            WM_DISPLAYCHANGE => drop(SetTimer(Some(hwnd), TIMER_REBUILD, 1500, None)),
            WM_HOTKEY if w.0 as i32 == HOTKEY_GOODNIGHT => drop(with_app(|a| a.set_goodnight(!a.goodnight))),
            WM_HOTKEY => drop(with_app(toggle_cursor)),
            WM_TRAY => match l.0 as u32 {
                WM_LBUTTONUP => open_settings(),
                WM_RBUTTONUP => tray_menu(hwnd),
                _ => {}
            },
            WM_MEDIA_CHANGED => drop(with_app(|a| a.read_media())),
            WM_BARS => drop(with_app(|a| {
                if let Some(l) = &a.listener {
                    a.data.bars = l.bars();
                    a.paint(|k| k == WidgetKind::Visualizer);
                }
            })),
            WM_CLICKED => drop(with_app(|a| a.clicked(HWND(w.0 as _), l))),
            WM_MOVED => drop(with_app(|a| a.moved(HWND(w.0 as _)))),
            WM_SYSTEM => {
                with_app(|a| {
                    match w.0 as u32 {
                        WTS_SESSION_LOCK => a.locked = true,
                        WTS_SESSION_UNLOCK => a.locked = false,
                        // 100 and up: the display's state, 0 being off.
                        s @ 100.. => a.display_off = s == 100,
                        _ => {}
                    }
                    a.system_changed();
                });
            }
            WM_POWERBROADCAST => {
                let mut state = 0;
                if w.0 as u32 == PBT_POWERSETTINGCHANGE {
                    let setting = &*(l.0 as *const POWERBROADCAST_SETTING);
                    if setting.PowerSetting == GUID_CONSOLE_DISPLAY_STATE {
                        state = 100 + setting.Data[0] as usize;
                    }
                }
                let _ = PostMessageW(Some(hwnd), WM_SYSTEM, WPARAM(state), LPARAM(0));
                return LRESULT(1);
            }
            WM_WTSSESSION_CHANGE => drop(PostMessageW(Some(hwnd), WM_SYSTEM, w, LPARAM(0))),
            WM_DESTROY => PostQuitMessage(0),
            _ => {
                // Explorer restarted: the tray icon and everything behind the icons is gone.
                if with_app(|a| msg == a.taskbar_created).unwrap_or(false) {
                    with_app(|a| {
                        a.tray_icon();
                        a.black.clear();
                    });
                    SetTimer(Some(hwnd), TIMER_REBUILD, 1500, None);
                }
                return DefWindowProcW(hwnd, msg, w, l);
            }
        }
        LRESULT(0)
    }
}

unsafe extern "system" fn widget_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let main = || FindWindowW(&HSTRING::from(MAIN_CLASS), None).ok();
        match msg {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONDOWN => {
                let mut at = POINT::default();
                let _ = GetCursorPos(&mut at);
                if DragDetect(hwnd, at).as_bool() {
                    // Let Windows move it, as if by a title bar.
                    let _ = ReleaseCapture();
                    SendMessageW(hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
                } else {
                    let _ = PostMessageW(main(), WM_CLICKED, WPARAM(hwnd.0 as usize), l);
                }
                return LRESULT(0);
            }
            WM_EXITSIZEMOVE => {
                let _ = PostMessageW(main(), WM_MOVED, WPARAM(hwnd.0 as usize), LPARAM(0));
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}
