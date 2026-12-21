//! The background app: tray icon, widgets, and deciding what should be running right now.

use crate::{
    calendar, usage,
    cursor::Cursor,
    desktop,
    gpu::effect_look,
    lights, media, phone, spectrum, still, vitals, weather,
};
use chrono::{Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use deskspace_core::{
    Config, account, config::Ai, MAIN_CLASS, Monitor, State, Rect as Area, WM_ARRANGE, WM_RELOAD, Wallpaper, WidgetKind,
    config::{Align, Face, Follow, Health, Phone, Position, Style, Tone},
    layout::{Px, Zone},
    light::{Glow, Light, Lighting},
    place, placed_monitors, secret, snap,
};
use deskspace_widgets::{
    self as widgets, COVER, Data, Painters, Scene,
    data::{Limits, Weather},
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    hash::{BuildHasher, Hasher, RandomState},
    io::Write,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::atomic::Ordering::Relaxed,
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
/// A widget was clicked (lparam: where). wparam is its window.
const WM_CLICKED: u32 = WM_APP + 6;

const TIMER_MINUTE: usize = 1;
const TIMER_WATCH: usize = 2;
const TIMER_REBUILD: usize = 3;
const TIMER_RESTACK: usize = 4;
const TIMER_SETTLED: usize = 5;
const TIMER_SECOND: usize = 6;

const HOTKEY_GOODNIGHT: i32 = 1;
const HOTKEY_CURSOR: i32 = 2;

const MENU_OPEN: usize = 1;
const MENU_GOODNIGHT: usize = 2;
const MENU_PAUSE: usize = 3;
const MENU_CURSOR: usize = 4;
const MENU_QUIT: usize = 5;
const MENU_NEXT: usize = 6;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WIDGET_CLASS: PCWSTR = w!("DeskSpaceWidget");

enum News {
    Weather(std::result::Result<Weather, String>),
    Calendar(std::result::Result<calendar::Agenda, String>),
    /// One plan's limits.
    Usage(Ai, std::result::Result<Limits, String>),
    Media(Option<media::Media>),
    Phone(phone::Report),
    /// What the phone sent to the account server.
    Inbox(account::Inbox),
    Vitals(vitals::Vitals),
    /// The picture on the main monitor and its most striking colour.
    Tone(String, Option<u32>),
}

struct Widget {
    kind: WidgetKind,
    hwnd: HWND,
    monitor: usize,
    align: Align,
}

/// One widget, or several picked ones, being dragged on the desktop.
struct Drag {
    /// The one the pointer took hold of.
    hwnd: HWND,
    /// Where the pointer is on the box around them, from 0 to 1.
    grip: [f64; 2],
    held: snap::Held,
    /// The box around them.
    from: Px,
    at: Px,
    parts: Vec<Part>,
}

struct Part {
    hwnd: HWND,
    kind: WidgetKind,
    /// The screen it was on when taken hold of, and whether it is a copy there.
    was: usize,
    copy: bool,
    /// From the box's corner, in pixels at 100 % scaling, so it holds on a screen scaled differently.
    offset: [f64; 2],
    at: Px,
}

/// The box around these, and where each is from its corner.
fn group(of: &[Px], scale: f32) -> (Px, Vec<[f64; 2]>) {
    let x = of.iter().map(|p| p.x).min().unwrap_or(0);
    let y = of.iter().map(|p| p.y).min().unwrap_or(0);
    let w = of.iter().map(|p| p.x + p.w).max().unwrap_or(0) - x;
    let h = of.iter().map(|p| p.y + p.h).max().unwrap_or(0) - y;
    let offsets = of.iter().map(|p| [(p.x - x) as f64 / scale as f64, (p.y - y) as f64 / scale as f64]).collect();
    (Px { x, y, w: w.max(1), h: h.max(1) }, offsets)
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
    /// Which monitors the player was last told to move on. None: tell it again.
    moving: Option<u8>,
    all_covered_since: Option<Instant>,
    anchor: Option<HWND>,
    black: Vec<HWND>,
    goodnight: bool,
    paused: bool,
    locked: bool,
    display_off: bool,
    battery: bool,
    widgets: Vec<Widget>,
    /// The process for which widgets can be dragged on the desktop, or 0.
    arranging: u32,
    drag: Option<Drag>,
    /// Widgets picked with Ctrl or Shift on the desktop, to drag together.
    picked: Vec<WidgetKind>,
    painters: Option<Painters>,
    /// The highlight colours they were made with.
    tones: Vec<u32>,
    keyboard: Option<lights::Keyboard>,
    /// What the mouse was last told to show, the settings that came from and when that was.
    mouse: Option<(lights::Show, (Light, bool), Instant)>,
    data: Data,
    /// The day the widgets were last painted for.
    day: NaiveDate,
    due: BTreeMap<WidgetKind, Instant>,
    listener: Option<spectrum::Listener>,
    /// And whether it was started on battery.
    vitals: Option<(vitals::Watcher, bool)>,
    phone: Option<phone::Listener>,
    watching_media: bool,
    /// The clock shows seconds, and is painted at each.
    ticking: bool,
    /// What `News::Tone` last said.
    tone: (String, Option<u32>),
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
            data: Data { phone: state.phone, health: state.health, done: deskspace_core::config::load_done(), ..Default::default() },
            goodnight: state.goodnight,
            state,
            mons: vec![],
            cursor: None,
            cursor_off: false,
            still: None,
            player: None,
            player_crashes: 0,
            moving: None,
            all_covered_since: None,
            anchor: None,
            black: vec![],
            paused: false,
            locked: false,
            display_off: false,
            battery: on_battery(),
            widgets: vec![],
            arranging: 0,
            drag: None,
            picked: vec![],
            painters: None,
            tones: vec![],
            keyboard: None,
            mouse: None,
            day: Local::now().date_naive(),
            due: BTreeMap::new(),
            listener: None,
            vitals: None,
            phone: None,
            watching_media: false,
            ticking: false,
            tone: Default::default(),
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

/// What the goodnight hours (in minutes after midnight) ask for at a moment, given the last turning point that was
/// acted on: the turning point to remember, and goodnight on or off if one has passed since.
fn night_turn(
    hours: Option<(u16, u16)>,
    now: NaiveDateTime,
    last: Option<i64>,
) -> (Option<i64>, Option<bool>) {
    let time = |m: u16| NaiveTime::from_num_seconds_from_midnight_opt(m as u32 * 60, 0);
    let Some((from, to)) = hours.filter(|(from, to)| from != to).and_then(|(a, b)| Some((time(a)?, time(b)?))) else {
        return (None, None);
    };
    let latest = |t: NaiveTime| {
        let today = now.date().and_time(t);
        (if today > now { today - chrono::Duration::days(1) } else { today }).and_utc().timestamp()
    };
    let (start, end) = (latest(from), latest(to));
    let (turn, night) = (start.max(end), start > end);
    let set_back = last.map_or(0, |l| l - now.and_utc().timestamp());
    if last == Some(turn) || (1..=7200).contains(&set_back) {
        return (last, None);
    }
    // Hours set in the daytime shouldn't end a goodnight that was turned on by hand.
    (Some(turn), (night || last.is_some()).then_some(night))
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
        let follows = self.config.follow != Follow::Nothing;
        match self.config.wallpaper {
            Wallpaper::Windows | Wallpaper::Black => false,
            Wallpaper::Image { .. } => follows,
            Wallpaper::Effect { .. } => follows || effect_look(&self.config).speed > 0.0,
            Wallpaper::Video { .. } | Wallpaper::Scene { .. } => true,
        }
    }

    /// Starts over from the saved settings and the monitors connected now.
    fn rebuild(&mut self) {
        let old = std::mem::replace(&mut self.config, Config::load());
        let turns = &self.config.rotation;
        if turns.on && !turns.wallpapers.is_empty() {
            let now = self.config.showing(&self.state).clone();
            if self.state.turn.as_ref() != Some(&now) || !usable(&now) {
                let first = if usable(&now) { Some(now) } else { next_wallpaper(&turns.wallpapers, &now, None, usable) };
                (self.state.turn, self.state.turned) = (first, Local::now().timestamp());
                let _ = self.state.save();
            } else if !old.rotation.on {
                // Just turned on: what was shown last time gets its full time again.
                self.state.turned = Local::now().timestamp();
                let _ = self.state.save();
            }
        }
        // From here on it is simply the one whose turn it is.
        self.config.wallpaper = self.config.showing(&self.state).clone();
        let mons = placed_monitors(&self.config);
        // Moving a widget or changing colours needn't interrupt a playing wallpaper.
        let wall = |c: &Config| {
            format!("{:?}", (&c.wallpaper, &c.framing, c.fps, c.follow, c.depth, &c.camera_on, &c.tracker))
        };
        let plays_on = old != self.config && mons == self.mons && wall(&old) == wall(&self.config);
        self.mons = mons;
        if let Some(on) = self.night_turn() {
            (self.goodnight, self.state.goodnight) = (on, on);
            let _ = self.state.save();
        }
        if plays_on {
            self.moving = None; // told again, the player reads the settings again
        } else {
            self.player_crashes = 0;
            self.stop_player();
        }
        self.set_cursor();

        self.draw_still();
        if !plays_on {
            unsafe {
                if let Some(old) = self.anchor.take() {
                    let _ = DestroyWindow(old);
                }
            }
            self.anchor = desktop::anchor(&self.mons);
        }
        if self.goodnight {
            self.blacken();
        } else {
            self.unblacken();
        }
        self.listen_for_phone();
        self.build_widgets();
        self.decide();
    }

    /// Draws new stills, if something they show has changed.
    fn draw_still(&mut self) {
        let file = match &self.config.wallpaper {
            Wallpaper::Image { path } | Wallpaper::Video { path } | Wallpaper::Scene { path } => {
                path.metadata().and_then(|m| m.modified()).ok()
            }
            _ => None,
        };
        let screens: Vec<_> = self.mons.iter().map(|m| (&m.path, m.px, m.mm, m.angle, self.config.colors.get(&m.key))).collect();
        let follows = self.config.follow != Follow::Nothing;
        let mut still_of =
            format!("{:?} {:?} {follows} {file:?} {screens:?}", self.config.wallpaper, self.config.framing);
        if let Wallpaper::Effect { .. } = self.config.wallpaper {
            let look = effect_look(&self.config);
            still_of += &format!(" {} {:?} {}", look.amount, look.colors, env!("EFFECTS_VERSION"));
        }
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
    }

    /// Shows the wallpaper whose turn is next. Widgets stay as they are.
    fn next_turn(&mut self) {
        let turns = &self.config.rotation;
        if !turns.on {
            return;
        }
        self.state.turned = Local::now().timestamp(); // even if there is no other one, so files aren't looked for each minute
        let random = turns.shuffle.then(|| RandomState::new().build_hasher().finish());
        if let Some(next) = next_wallpaper(&turns.wallpapers, &self.config.wallpaper, random, usable) {
            self.state.turn = Some(next.clone());
            self.config.wallpaper = next;
            let _ = self.state.save(); // before the still is drawn, by a program that reads it
            self.player_crashes = 0;
            self.stop_player();
            self.draw_still();
            self.decide();
        }
    }

    /// Whether the wallpaper has been up long enough and somebody could see the change.
    fn turn_is_over(&self) -> bool {
        let turns = &self.config.rotation;
        let hidden = self.goodnight || self.locked || self.display_off || self.paused;
        turns.on
            && !hidden
            && due(self.state.turned, Local::now().timestamp(), turns.minutes)
            && !desktop::covered(&self.mons).iter().all(|c| *c)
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
        self.light();
        if let Some(still) = &mut self.still
            && !matches!(still.try_wait(), Ok(None))
        {
            let worked = self.still.take().is_some_and(|mut s| s.wait().is_ok_and(|s| s.success()));
            if !worked {
                self.state.still_of.clear(); // try again next time
                let _ = self.state.save();
            }
            self.look_at_wallpaper();
        }
        self.listen();
        self.watch_vitals();
        self.tick();
        let play = self.animated()
            && !(self.battery || self.locked || self.display_off || self.goodnight || self.paused)
            && (self.still.is_none() || self.player.is_some())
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
                let (post, jitter) = (self.post(), self.config.sound.jitter);
                self.listener =
                    Some(spectrum::Listener::start(self.mons[w.monitor].clone(), jitter, move || post.send(WM_BARS)));
            }
            None if self.listener.take().is_some() => {
                self.data.bars = Default::default();
                self.paint(|k| k == WidgetKind::Visualizer);
            }
            _ => {}
        }
    }

    /// Looks at the PC's vitals only while someone could see them, and less often on battery.
    fn watch_vitals(&mut self) {
        let widget = self.widgets.iter().find(|w| w.kind == WidgetKind::Vitals);
        let rows = &self.config.vitals;
        match widget.filter(|_| !(self.locked || self.display_off || self.goodnight || rows.is_empty())) {
            Some(w) if self.vitals.as_ref().is_none_or(|v| v.1 != self.battery) => {
                let (post, every) = (self.post(), Duration::from_secs(if self.battery { 10 } else { 2 }));
                let monitor = self.mons[w.monitor].clone();
                let changed = move |v| post.news(News::Vitals(v));
                self.vitals = Some((vitals::Watcher::start(rows.clone(), monitor, every, changed), self.battery));
            }
            None => self.vitals = None,
            _ => {}
        }
    }

    /// Paints the clock every second only while someone can see the seconds. Otherwise it goes by minutes.
    fn tick(&mut self) {
        let shown = self.config.clock_seconds && self.config.face != Face::Words;
        let clock = self.widgets.iter().find(|w| w.kind == WidgetKind::Clock).filter(|_| shown);
        let awake = !(self.locked || self.display_off || self.goodnight);
        let on = awake && clock.is_some_and(|w| !desktop::covered(std::slice::from_ref(&self.mons[w.monitor]))[0]);
        let changed = on != self.ticking;
        self.ticking = on;
        if on {
            let left = 1000 - Local::now().timestamp_subsec_millis().min(999);
            unsafe { SetTimer(Some(self.hwnd), TIMER_SECOND, left + 10, None) };
        } else if changed {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_SECOND);
            }
        }
        if changed {
            self.paint(|k| k == WidgetKind::Clock);
        }
    }

    /// How the widgets look: all of them, and each that differs.
    fn looks(&self) -> Vec<Style> {
        let own = self.config.looks.keys().filter(|k| self.config.widgets.contains_key(k));
        [self.config.style.clone()].into_iter().chain(own.map(|&k| self.config.look(k))).collect()
    }

    /// The highlight colour of a look.
    fn tone(&self, look: &Style) -> u32 {
        self.color(look.tone)
    }

    fn color(&self, tone: Tone) -> u32 {
        match tone {
            Tone::Own([r, g, b]) => u32::from_be_bytes([0, r, g, b]),
            Tone::Wallpaper if self.tone.1.is_some() => widgets::visible(self.tone.1.unwrap_or_default()),
            _ => widgets::accent(),
        }
    }

    /// Finds the wallpaper's colour, if that is wanted and the picture is another one than before.
    fn look_at_wallpaper(&self) {
        let main = self.mons.iter().find(|m| m.primary).or(self.mons.first());
        let Some(main) = main.filter(|_| self.wants_wallpaper()) else { return };
        let (post, main, known) = (self.post(), main.path.clone(), self.tone.0.clone());
        background(move || {
            if let Ok(file) = still::shown(&main)
                && file != known
            {
                let tone = still::tone(&file);
                post.news(News::Tone(file, tone));
            }
        });
    }

    /// Whether anything takes its colour from the wallpaper.
    fn wants_wallpaper(&self) -> bool {
        let Lighting { keyboard, mouse, .. } = self.config.lighting;
        let lights = [keyboard, mouse].into_iter().filter(|l| l.on).map(|l| l.color);
        self.looks().iter().map(|l| l.tone).chain(lights).any(|t| t == Tone::Wallpaper)
    }

    /// Tells the keyboard and the mouse what to show, if that is something else now.
    fn light(&mut self) {
        let Lighting { keyboard, mouse, sleeps } = self.config.lighting;
        let dark = sleeps && self.goodnight;
        let show = |light: Light| {
            let [_, r, g, b] = self.color(light.color).to_be_bytes();
            let light = if dark { Light { glow: Glow::Off, ..light } } else { light };
            lights::Show { light, rgb: [r, g, b], moves: !self.battery }
        };
        let keys = show(keyboard);
        // It moves by itself, so the battery doesn't matter.
        let mouse_shows = lights::Show { moves: true, ..show(mouse) };
        match &self.keyboard {
            _ if !keyboard.on => self.keyboard = None,
            Some(k) => k.set(keys),
            None => self.keyboard = Some(lights::Keyboard::start(keys)),
        }
        if lights::MISSED.swap(false, Relaxed) || !mouse.on {
            self.mouse = None;
        }
        let from = (mouse, dark);
        // Colours that change by themselves would wear out its memory, so it follows those once an hour.
        let soon = |(shown, by, at): &(lights::Show, (Light, bool), Instant)| {
            *shown != mouse_shows && (*by != from || at.elapsed() > Duration::from_secs(3600))
        };
        if mouse.on && self.mouse.as_ref().is_none_or(soon) {
            self.mouse = Some((mouse_shows, from, Instant::now()));
            lights::set_mouse(mouse_shows);
        }
    }

    /// Takes on the highlight colours, if they are others now.
    fn recolor(&mut self) {
        self.light();
        let tones: Vec<u32> = self.looks().iter().map(|l| self.tone(l)).collect();
        if tones != self.tones && self.painters.is_some() {
            self.painters = Painters::new(&self.config, |l| self.tone(l)).ok();
            self.tones = tones;
        }
    }

    /// Opens the port only while the widget is shown and set up.
    fn listen_for_phone(&mut self) {
        let shown = [WidgetKind::Phone, WidgetKind::Health].iter().any(|k| self.config.widgets.contains_key(k));
        let key = self.config.phone.clone().filter(|_| shown);
        if self.phone.as_ref().map(|l| &l.key) == key.as_ref() {
            return;
        }
        self.phone = None; // frees the port first
        if let Some(key) = key {
            let post = self.post();
            self.phone = phone::Listener::start(key, move |report| post.news(News::Phone(report))).ok();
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
                self.moving = None;
            }
        }
        if self.moving != Some(mask)
            && let Some(pipe) = self.player.as_mut().and_then(|p| p.stdin.as_mut())
            && pipe.write_all(&[mask]).and_then(|_| pipe.flush()).is_ok()
        {
            self.moving = Some(mask);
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
        self.state.goodnight = on;
        let _ = self.state.save();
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

    /// Goodnight on or off if its hours ask for that now. A change by hand holds until the next turning point.
    fn night_turn(&mut self) -> Option<bool> {
        let (turn, on) = night_turn(self.config.goodnight_hours, Local::now().naive_local(), self.state.goodnight_turn);
        if turn != self.state.goodnight_turn {
            self.state.goodnight_turn = turn;
            let _ = self.state.save();
        }
        on.filter(|&on| on != self.goodnight)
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
        (self.listener, self.vitals) = (None, None); // their monitors may have changed
        self.look_at_wallpaper();
        self.drag = None;
        for w in self.widgets.drain(..) {
            unsafe {
                let _ = DestroyWindow(w.hwnd);
            }
        }
        // Drawing needs fonts and Direct2D, which cost memory: only load them if there are widgets.
        self.painters = if self.config.widgets.is_empty() { None } else { Painters::new(&self.config, |l| self.tone(l)).ok() };
        self.tones = self.looks().iter().map(|l| self.tone(l)).collect();
        self.data.note_height = self.painters.as_ref().map_or(0.0, |p| p.of(WidgetKind::Note).note_height(&self.config.note));
        for (kind, monitor, at) in self.places() {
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
            if let Ok(hwnd) = made {
                if self.config.in_front {
                    // Later moves pass NOZORDER, so this stays.
                    let _ = unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
                }
                self.widgets.push(Widget { kind, hwnd, monitor, align: self.align(kind, monitor, at) });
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

    /// Each widget, its monitor and its place.
    fn places(&self) -> Vec<(WidgetKind, usize, Px)> {
        place::widgets(&self.config, &self.mons, |kind, m| widgets::size(&self.config, kind, &self.data, m))
    }

    /// Which way a widget's text goes at its place.
    fn align(&self, kind: WidgetKind, monitor: usize, at: Px) -> Align {
        let px = self.mons[monitor].px;
        place::align(&self.config, kind, ((at.x - px.x) as f64 + at.w as f64 / 2.0) / px.w as f64)
    }

    fn place_widgets(&mut self) {
        for (kind, monitor, at) in self.places() {
            let align = self.align(kind, monitor, at);
            let held = |hwnd| self.drag.as_ref().is_some_and(|d| d.parts.iter().any(|p| p.hwnd == hwnd));
            if let Some(w) = self.widgets.iter_mut().find(|w| w.kind == kind && w.monitor == monitor && !held(w.hwnd)) {
                w.monitor = monitor;
                w.align = align;
                unsafe {
                    let _ = SetWindowPos(w.hwnd, None, at.x, at.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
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
        let Some(painters) = &self.painters else { return };
        let now = Local::now();
        for w in &self.widgets {
            if only(w.kind) && (!self.goodnight || w.kind == WidgetKind::Goodnight) {
                let scene = Scene {
                    config: &self.config,
                    data: &self.data,
                    now,
                    goodnight: self.goodnight,
                    seconds: self.ticking,
                    align: w.align,
                    loose: self.arranging != 0,
                    picked: self.picked.contains(&w.kind),
                };
                let _ = painters.of(w.kind).paint(w.hwnd, w.kind, &self.mons[w.monitor], &scene);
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
        let phoned = [(WidgetKind::Weather, 15), (WidgetKind::Calendar, 5), (WidgetKind::Ai, 10), (WidgetKind::Phone, 10)];
        for (kind, minutes) in phoned {
            let shows = |kind| self.config.widgets.contains_key(&kind);
            let shown = match kind {
                WidgetKind::Calendar => shows(kind) || shows(WidgetKind::Month),
                WidgetKind::Phone => (shows(kind) || shows(WidgetKind::Health)) && account::signed_in(),
                _ => shows(kind),
            };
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
                // A failed look is left for the next one.
                WidgetKind::Phone => background(move || {
                    if let Ok(inbox) = account::inbox() {
                        post.news(News::Inbox(inbox));
                    }
                }),
                WidgetKind::Ai => {
                    for &plan in &self.config.ai {
                        let post = self.post();
                        background(move || {
                            let limits = match plan {
                                Ai::Claude => usage::claude(),
                                Ai::Gemini => usage::gemini(),
                                Ai::Chatgpt => usage::chatgpt(),
                            };
                            post.news(News::Usage(plan, limits));
                        });
                    }
                }
                _ => {}
            }
        }
    }

    fn receive(&mut self, news: News) {
        let (soon, places) = (Instant::now() + Duration::from_secs(50), self.places());
        let kind = match news {
            News::Tone(file, tone) => {
                self.tone = (file, tone);
                self.recolor();
                self.paint_all();
                return;
            }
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
                    self.data.calendar = Some(c.map(|agenda| {
                        self.data.busy = agenda.busy;
                        agenda.events
                    }));
                }
                WidgetKind::Calendar
            }
            News::Usage(plan, c) => {
                // Ask again as soon as a limit has reset.
                if let Some(wait) = c.as_ref().ok().and_then(|l| l.next_reset()).map(|t| t - Local::now())
                    && let Ok(wait) = (wait + chrono::Duration::seconds(5)).to_std()
                    && let Some(due) = self.due.get_mut(&WidgetKind::Ai)
                {
                    *due = (*due).min(Instant::now() + wait);
                }
                // A failed look-up leaves the last answer up, until a reset makes it wrong.
                let holds = |l: &Limits| l.next_reset().is_some_and(|t| t > Local::now());
                let had = match plan {
                    Ai::Claude => &mut self.data.claude,
                    Ai::Gemini => &mut self.data.gemini,
                    Ai::Chatgpt => &mut self.data.chatgpt,
                };
                if c.is_ok() || !matches!(had, Some(Ok(l)) if holds(l)) {
                    *had = Some(c);
                }
                WidgetKind::Ai
            }
            News::Media(m) => {
                self.data.media = m;
                WidgetKind::Media
            }
            News::Phone(report) => {
                let at = Local::now().timestamp();
                let kind = match report {
                    phone::Report::Battery(level) => {
                        self.data.phone = Some(Phone { level, at });
                        WidgetKind::Phone
                    }
                    phone::Report::Health(h) => {
                        self.data.health = Some(Health { at, ..h });
                        WidgetKind::Health
                    }
                };
                (self.state.phone, self.state.health) = (self.data.phone, self.data.health);
                let _ = self.state.save();
                kind
            }
            News::Inbox(inbox) => {
                // The phone may also have reported over this network since.
                if let Some(p) = inbox.battery.filter(|p| self.data.phone.is_none_or(|old| p.at > old.at)) {
                    self.data.phone = Some(p);
                }
                if let Some(h) = inbox.health.filter(|h| self.data.health.is_none_or(|old| h.at > old.at)) {
                    self.data.health = Some(h);
                }
                (self.state.phone, self.state.health) = (self.data.phone, self.data.health);
                let _ = self.state.save();
                self.paint(|k| k == WidgetKind::Health);
                WidgetKind::Phone
            }
            News::Vitals(v) => {
                self.data.vitals = Some(v);
                WidgetKind::Vitals
            }
        };
        self.paint(|k| k == kind || kind == WidgetKind::Calendar && k == WidgetKind::Month);
        if self.places() != places {
            self.place_widgets(); // some heights follow what is shown
            self.paint_all();
        }
    }

    fn read_media(&self) {
        let Some(w) = self.widgets.iter().find(|w| w.kind == WidgetKind::Media) else { return };
        let (post, size) = (self.post(), (COVER * place::scale(&self.config, w.kind, &self.mons[w.monitor])) as u32);
        background(move || post.news(News::Media(media::read(size))));
    }

    fn every_minute(&mut self) {
        self.light(); // the mouse may be back
        if self.arranging != 0 && !runs(self.arranging) {
            self.arrange(0); // the settings window ended without saying so
        }
        if let Some(on) = self.night_turn() {
            return self.set_goodnight(on); // paints and refreshes everything
        }
        if self.turn_is_over() {
            self.next_turn();
        }
        // Events end and start while the list itself is unchanged.
        if let Some(Ok(events)) = &mut self.data.calendar {
            let (before, now) = (events.len(), Local::now());
            events.retain(|e| e.end > now);
            if events.len() != before {
                self.place_widgets();
            }
        }
        use WidgetKind::*;
        self.tick(); // an uncovered clock may have gone unnoticed
        let today = Local::now().date_naive();
        let new_day = std::mem::replace(&mut self.day, today) != today;
        self.paint(|k| match k {
            Clock | Calendar | Ai | Phone | Health | World | Progress => true,
            Date | Month | Countdown | Habits => new_day,
            _ => false,
        });
        self.refresh();
    }

    fn arrange(&mut self, process: u32) {
        self.arranging = process;
        self.drag = None;
        self.picked.clear();
        self.place_widgets();
        self.paint_all();
    }

    /// Whether a drag of this widget begins, or it is picked or left out with Ctrl or Shift.
    fn grab(&mut self, hwnd: HWND, adding: bool) -> bool {
        let mut p = POINT::default();
        if self.arranging == 0 || unsafe { GetCursorPos(&mut p) }.is_err() {
            return false;
        }
        let Some((kind, monitor)) = self.widgets.iter().find(|w| w.hwnd == hwnd).map(|w| (w.kind, w.monitor)) else {
            return false;
        };
        if adding {
            match self.picked.iter().position(|&k| k == kind) {
                Some(i) => drop(self.picked.remove(i)),
                None => self.picked.push(kind),
            }
            self.paint(|k| k == kind);
            return true;
        }
        if !self.picked.contains(&kind) && !self.picked.is_empty() {
            self.picked.clear();
            self.paint_all();
        }
        // Picked ones on other screens stay where they are.
        let mut taken = vec![];
        let mut rects = vec![];
        for w in &self.widgets {
            if w.hwnd != hwnd && !(w.monitor == monitor && self.picked.contains(&w.kind) && self.picked.contains(&kind)) {
                continue;
            }
            let mut r = RECT::default();
            if unsafe { GetWindowRect(w.hwnd, &mut r) }.is_err() {
                return false;
            }
            let copy = w.monitor != place::home(&self.config, &self.mons, w.kind);
            taken.push((w.hwnd, w.kind, w.monitor, copy));
            rects.push(Px { x: r.left, y: r.top, w: (r.right - r.left).max(1), h: (r.bottom - r.top).max(1) });
        }
        let (from, offsets) = group(&rects, self.mons[monitor].scale);
        let grip = [(p.x - from.x) as f64 / from.w as f64, (p.y - from.y) as f64 / from.h as f64];
        let parts = taken.into_iter().zip(offsets).zip(rects)
            .map(|(((hwnd, kind, was, copy), offset), at)| Part { hwnd, kind, was, copy, offset, at })
            .collect();
        self.drag = Some(Drag { hwnd, grip, held: snap::Held::new(area(from)), from, at: from, parts });
        true
    }

    /// Moves what is being dragged to the pointer, on the screen that is on.
    fn drag_to(&mut self, (x, y): (i32, i32)) {
        let Some(d) = &self.drag else { return };
        let Some(lead) = self.widgets.iter().find(|w| w.hwnd == d.hwnd) else { return };
        let on = self.mons.iter().position(|m| m.px.contains((x, y))).unwrap_or(lead.monitor);
        let m = &self.mons[on];
        let all = area(m.px);
        // Each one's place in the box and its size, on this screen.
        let parts: Vec<_> = d.parts.iter().map(|p| {
            let (w, h) = widgets::size(&self.config, p.kind, &self.data, m);
            let k = place::scale(&self.config, p.kind, m);
            let [left, top] = p.offset.map(|o| (o * m.scale as f64).round());
            (p.kind, left, top, (w * k).round() as f64, (h * k).round() as f64, p.hwnd)
        }).collect();
        let w = parts.iter().map(|p| p.1 + p.3).fold(0.0, f64::max);
        let h = parts.iter().map(|p| p.2 + p.4).fold(0.0, f64::max);
        let inside = |at: Area| Area {
            x: at.x.clamp(all.x, (all.right() - at.w).max(all.x)),
            y: at.y.clamp(all.y, (all.bottom() - at.h).max(all.y)),
            ..at
        };
        let mut at = inside(Area { x: x as f64 - d.grip[0] * w, y: y as f64 - d.grip[1] * h, w, h });
        if self.config.snap {
            let others = self.places().into_iter()
                .filter(|o| o.1 == on && !parts.iter().any(|p| p.0 == o.0))
                .map(|o| area(o.2));
            at = inside(d.held.snap(at, &snap::on_screen(&all, others, m.scale), (8.0 * m.scale) as f64).0);
        }
        let at = Px { x: at.x.round() as i32, y: at.y.round() as i32, w: w as i32, h: h as i32 };
        for (kind, left, top, w, h, hwnd) in parts {
            // A box wider than a smaller screen would leave some past its edge.
            let own = inside(Area { x: at.x as f64 + left, y: at.y as f64 + top, w, h });
            let own = Px { x: own.x.round() as i32, y: own.y.round() as i32, w: w as i32, h: h as i32 };
            let align = self.align(kind, on, own);
            let Some(widget) = self.widgets.iter_mut().find(|w| w.hwnd == hwnd) else { continue };
            let changed = (widget.monitor, widget.align) != (on, align);
            (widget.monitor, widget.align) = (on, align);
            if let Some(p) = self.drag.as_mut().and_then(|d| d.parts.iter_mut().find(|p| p.hwnd == hwnd)) {
                p.at = own;
            }
            unsafe {
                let _ = SetWindowPos(hwnd, None, own.x, own.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
            if changed {
                self.paint(|k| k == kind);
            }
        }
        if let Some(d) = &mut self.drag {
            d.at = at;
        }
    }

    /// Keeps dragged widgets where they are now. This is the only time the app writes the settings; the window that
    /// let widgets loose takes them in.
    fn drop_widget(&mut self) {
        let Some(d) = self.drag.take() else { return };
        if (d.at.x, d.at.y) == (d.from.x, d.from.y) {
            // A plain click lets the picked ones go.
            if !self.picked.is_empty() {
                self.picked.clear();
                self.paint_all();
            }
            return;
        }
        // Not from `self.config`, which has the wallpaper whose turn it is.
        let mut config = Config::load();
        for p in &d.parts {
            let Some(w) = self.widgets.iter().find(|w| w.hwnd == p.hwnd) else { continue };
            let m = &self.mons[w.monitor];
            let [x, y] = [(p.at.x - m.px.x) as f64 / m.px.w as f64, (p.at.y - m.px.y) as f64 / m.px.h as f64];
            if p.copy {
                // One dragged onto the widget's own screen becomes one with it.
                let own = place::home(&config, &self.mons, p.kind) == w.monitor;
                let spots = config.copies.entry(p.kind).or_default();
                spots.remove(&self.mons[p.was].key);
                if !own {
                    spots.insert(m.key.clone(), [x, y]);
                }
            } else {
                config.widgets.insert(p.kind, Some(m.key.clone()));
                config.places.insert(p.kind, Position { assigned: Some(m.key.clone()), monitor: m.key.clone(), x, y });
                config.copies.entry(p.kind).or_default().remove(&m.key);
            }
        }
        if config.save().is_ok() {
            self.post().send(WM_RELOAD);
        } else {
            self.put_back(&d);
        }
    }

    /// Back to where each was before this drag.
    fn put_back(&mut self, d: &Drag) {
        for p in &d.parts {
            if let Some(w) = self.widgets.iter_mut().find(|w| w.hwnd == p.hwnd) {
                w.monitor = p.was;
            }
        }
        self.place_widgets();
        self.paint_all();
    }

    fn clicked(&mut self, hwnd: HWND, at: LPARAM) {
        let Some(w) = self.widgets.iter().find(|w| w.hwnd == hwnd) else { return };
        let scale = place::scale(&self.config, w.kind, &self.mons[w.monitor]);
        let (x, y) = ((at.0 & 0xFFFF) as f32 / scale, (at.0 >> 16 & 0xFFFF) as f32 / scale);
        match w.kind {
            WidgetKind::Goodnight => self.set_goodnight(!self.goodnight),
            WidgetKind::Media => {
                if let Some(command) = widgets::media_button(w.align, x, y) {
                    background(move || media::send(command));
                }
            }
            kind if widgets::unset(&self.config, kind) => open_settings(),
            WidgetKind::Habits => self.tap_habits(x, y),
            _ => {}
        }
    }

    /// A day picks it, so its habits can be ticked after all; a habit is ticked or unticked for the picked day.
    fn tap_habits(&mut self, x: f32, y: f32) {
        let today = Local::now().date_naive();
        match widgets::habit_tap(&self.config, today, x, y) {
            Some(widgets::Tap::Day(day)) => {
                let same = self.data.habit_day == Some(day) || (self.data.habit_day.is_none() && day == today);
                self.data.habit_day = (!same && day != today).then_some(day);
            }
            Some(widgets::Tap::Habit(id)) => {
                let day = self.data.habit_day.unwrap_or(today).to_string();
                let days = self.data.done.entry(id).or_default();
                if !days.remove(&day) {
                    days.insert(day);
                }
                let _ = deskspace_core::config::save_done(&self.data.done, &self.config.habits);
            }
            None => return,
        }
        self.paint(|k| k == WidgetKind::Habits);
        self.refresh();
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
        match self.night_turn() {
            Some(on) => self.set_goodnight(on),
            None => self.decide(),
        }
        if !self.locked && !self.display_off {
            self.recolor();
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

fn area(p: Px) -> Area {
    Area { x: p.x as f64, y: p.y as f64, w: p.w as f64, h: p.h as f64 }
}

fn runs(process: u32) -> bool {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, process) else { return false };
        let there = WaitForSingleObject(p, 0) == WAIT_TIMEOUT;
        let _ = CloseHandle(p);
        there
    }
}

fn usable(w: &Wallpaper) -> bool {
    match w {
        Wallpaper::Image { path } | Wallpaper::Video { path } | Wallpaper::Scene { path } => path.exists(),
        Wallpaper::Windows | Wallpaper::Black | Wallpaper::Effect { .. } => true,
    }
}

/// Whether `minutes` have passed. A little early counts, since the minute timer isn't exact, and so does a clock set back.
fn due(since: i64, now: i64, minutes: u32) -> bool {
    !(0..minutes.max(1) as i64 * 60 - 5).contains(&(now - since))
}

/// The wallpaper after `now`, or any other one if given a random number. None if there is no other to show.
fn next_wallpaper(
    all: &[Wallpaper],
    now: &Wallpaper,
    random: Option<u64>,
    usable: impl Fn(&Wallpaper) -> bool,
) -> Option<Wallpaper> {
    let at = all.iter().position(|w| w == now).map_or(0, |i| i + 1);
    // Those after it, then from the start. One listed twice counts once, or the rest would never be reached.
    let mut others: Vec<&Wallpaper> = vec![];
    for w in all[at..].iter().chain(&all[..at]) {
        if w != now && !others.contains(&w) && usable(w) {
            others.push(w);
        }
    }
    others.get(random.map_or(0, |r| (r % others.len().max(1) as u64) as usize)).map(|w| (*w).clone())
}

fn background(work: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(work);
}

/// Shows the tray menu. Must not hold the app, since other messages arrive while it is open.
fn tray_menu(hwnd: HWND) {
    let Some((goodnight, paused, animated, turns, cursor, several)) = with_app(|a| {
        (a.goodnight, a.paused, a.animated(), a.config.rotation.on, a.cursor.is_some(), a.mons.len() > 1)
    })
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
        let _ = AppendMenuW(menu, flags(paused, animated || paused), MENU_PAUSE, w!("Pause wallpaper"));
        if turns {
            let _ = AppendMenuW(menu, MF_STRING, MENU_NEXT, w!("Next wallpaper"));
        }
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
            MENU_NEXT => drop(with_app(App::next_turn)),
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
                TIMER_SECOND => drop(with_app(|a| {
                    a.tick();
                    if a.ticking {
                        a.paint(|k| k == WidgetKind::Clock);
                    }
                })),
                id @ (TIMER_RESTACK | TIMER_SETTLED) => {
                    let _ = KillTimer(Some(hwnd), id);
                    with_app(|a| {
                        a.restack();
                        a.tick(); // the clock may have been covered or uncovered
                    });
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
            WM_ARRANGE => drop(with_app(|a| a.arrange(w.0 as u32))),
            WM_CLICKED => drop(with_app(|a| a.clicked(HWND(w.0 as _), l))),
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
            // Windows has a new accent colour.
            WM_DWMCOLORIZATIONCOLORCHANGED => drop(PostMessageW(Some(hwnd), WM_SYSTEM, WPARAM(0), LPARAM(0))),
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
        match msg {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            // 0x4 is Shift held, 0x8 Ctrl.
            WM_LBUTTONDOWN if with_app(|a| a.grab(hwnd, w.0 & 0xC != 0)).unwrap_or(false) => {
                SetCapture(hwnd);
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let mut p = POINT::default();
                if GetCursorPos(&mut p).is_ok() {
                    with_app(|a| a.drag_to((p.x, p.y)));
                }
            }
            WM_LBUTTONUP => {
                with_app(App::drop_widget);
                let _ = ReleaseCapture();
            }
            // Taken away in the middle of a drag: back to where it was.
            WM_CAPTURECHANGED => drop(with_app(|a| {
                if let Some(d) = a.drag.take() {
                    a.put_back(&d);
                }
            })),
            WM_SETCURSOR if with_app(|a| a.arranging != 0).unwrap_or(false) => {
                SetCursor(LoadCursorW(None, IDC_SIZEALL).ok());
                return LRESULT(1);
            }
            WM_LBUTTONDOWN => {
                let main = FindWindowW(&HSTRING::from(MAIN_CLASS), None).ok();
                let _ = PostMessageW(main, WM_CLICKED, WPARAM(hwnd.0 as usize), l);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goodnight_keeps_its_hours_until_changed_by_hand() {
        let at = |d, h, m| NaiveDate::from_ymd_opt(2026, 12, d).unwrap().and_hms_opt(h, m, 0).unwrap();
        let hours = Some((23 * 60, 7 * 60));
        let turn = |now, last| night_turn(hours, now, last);
        let ts = |t: NaiveDateTime| Some(t.and_utc().timestamp());
        // Started in the night, before and after midnight: on at once, then left alone.
        assert_eq!(turn(at(18, 23, 0), None), (ts(at(18, 23, 0)), Some(true)));
        assert_eq!(turn(at(19, 3, 0), None), (ts(at(18, 23, 0)), Some(true)));
        assert_eq!(turn(at(19, 6, 59), ts(at(18, 23, 0))), (ts(at(18, 23, 0)), None));
        // Morning, also when the PC was asleep or off since, even for days.
        assert_eq!(turn(at(19, 7, 0), ts(at(18, 23, 0))), (ts(at(19, 7, 0)), Some(false)));
        assert_eq!(turn(at(22, 12, 0), ts(at(18, 23, 0))), (ts(at(22, 7, 0)), Some(false)));
        // Hours first set in the daytime change nothing yet.
        assert_eq!(turn(at(19, 12, 0), None), (ts(at(19, 7, 0)), None));
        // Clocks set back an hour just after a turning point: it isn't undone.
        assert_eq!(turn(at(18, 22, 5), ts(at(18, 23, 0))), (ts(at(18, 23, 0)), None));
        // Hours within one day, and none.
        let noon = Some((12 * 60, 13 * 60));
        assert_eq!(night_turn(noon, at(19, 12, 30), None), (ts(at(19, 12, 0)), Some(true)));
        assert_eq!(night_turn(noon, at(19, 13, 0), ts(at(19, 12, 0))), (ts(at(19, 13, 0)), Some(false)));
        assert_eq!(night_turn(None, at(19, 3, 0), ts(at(18, 23, 0))), (None, None));
        assert_eq!(night_turn(Some((60, 60)), at(19, 3, 0), None), (None, None));
    }

    #[test]
    fn picked_widgets_keep_their_places_in_the_group() {
        let px = |x, y, w, h| Px { x, y, w, h };
        let (around, offsets) = group(&[px(300, 100, 100, 50), px(100, 200, 40, 40)], 2.0);
        assert_eq!((around.x, around.y, around.w, around.h), (100, 100, 300, 140));
        assert_eq!(offsets, [[100.0, 0.0], [0.0, 50.0]]);
    }

    #[test]
    fn wallpapers_take_turns() {
        let e = |n: &str| Wallpaper::Effect { name: n.into() };
        let gone = Wallpaper::Image { path: "gone.jpg".into() };
        let there = |w: &Wallpaper| *w != gone;
        let all = [e("a"), gone.clone(), e("b"), e("a"), e("c")];
        let next = |now: &Wallpaper, random| next_wallpaper(&all, now, random, there);
        // In order, past missing files and repeats, and around.
        assert_eq!(next(&e("a"), None), Some(e("b")));
        assert_eq!(next(&e("b"), None), Some(e("a")));
        assert_eq!(next_wallpaper(&[e("a"), e("b"), e("c")], &e("c"), None, there), Some(e("a")));
        assert_eq!(next(&e("not in the list"), None), Some(e("a")));
        assert_eq!(next_wallpaper(&[e("a"), gone.clone()], &e("a"), Some(7), there), None);
        // Shuffled, never the same twice in a row, and each gets its turn.
        for now in ["a", "b", "c"].map(e) {
            let seen: Vec<_> = (0..9).filter_map(|r| next(&now, Some(r))).collect();
            assert!(seen.len() == 9 && seen.iter().all(|w| *w != now && *w != gone));
            assert!(["a", "b", "c"].map(e).iter().all(|w| *w == now || seen.contains(w)));
        }
    }

    #[test]
    fn a_turn_lasts_its_minutes() {
        assert!(!due(1000, 1000, 30) && !due(1000, 1000 + 29 * 60, 30));
        assert!(due(1000, 1000 + 30 * 60 - 1, 30) && due(0, 1_800_000_000, 30));
        assert!(due(1000, 400, 30)); // the clock was set back
        assert!(due(1000, 1060, 0));
    }
}
