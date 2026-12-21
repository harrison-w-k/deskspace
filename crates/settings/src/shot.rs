//! Pictures of every page, for checking how the window looks without showing it to anyone:
//! `DESKSPACE_SHOT=<folder>` opens it off every screen, saves a PNG of each page and exits. It saves no settings and
//! tells the app nothing. `DESKSPACE_SHOT_SIZE=760x560` and `DESKSPACE_SHOT_SCALE=2` change the window.

use crate::{Part, Settings, Tab, looks, pictures};
use deskspace_core::{Wallpaper, WidgetKind, config::{Edge, Style, WorldClock}, light::{Glow, Light}};
use eframe::egui::{self, ViewportBuilder, ViewportCommand, pos2};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

/// Not the usual one, or a window the owner has open would be brought to the front.
pub const TITLE: &str = "DeskSpace page pictures";

const FONTS: &str = "themes-fonts";

type Page = (&'static str, fn(&mut Settings));

fn effect(name: &str) -> Wallpaper {
    Wallpaper::Effect { name: name.into() }
}

const PAGES: [Page; 21] = [
    ("wallpaper", |s| s.tab = Tab::Wallpaper),
    ("wallpaper-adjust", |s| s.part = Part::Adjust),
    ("wallpaper-effect", |s| {
        s.config.wallpaper = effect("Aurora");
        s.config.effects.entry("Aurora".into()).or_default().colors = Some(looks::PALETTES[3].1);
    }),
    ("wallpaper-turns", |s| {
        s.part = Part::Turns;
        s.config.rotation.on = true;
        s.config.rotation.wallpapers = vec![effect("Aurora"), effect("Lava"), effect("Snow")];
    }),
    ("themes", |s| {
        s.config = s.saved.clone();
        s.tab = Tab::Themes;
        let mine = s.look();
        s.config.themes.insert("My evening".into(), mine);
    }),
    // `Shot::step` opens the list.
    (FONTS, |_| ()),
    ("widgets", |s| s.tab = Tab::Widgets),
    ("widgets-loose", |s| s.loose = true),
    ("widgets-clock", |s| s.open = Some(WidgetKind::Clock)),
    ("widgets-clock-look", |s| {
        s.dressing = Some(WidgetKind::Clock);
        let look = Style {
            digits: Some("Georgia".into()),
            border: 2.0,
            border_ink: Edge::Accent,
            ..s.config.style.clone()
        };
        s.config.set_look(WidgetKind::Clock, &look);
    }),
    ("widgets-weather", |s| s.open = Some(WidgetKind::Weather)),
    ("widgets-world", |s| {
        s.open = Some(WidgetKind::World);
        s.config.widgets.insert(WidgetKind::World, None);
        let clock = |name: &str, zone: &str| WorldClock { name: name.into(), zone: zone.into() };
        s.config.world = vec![clock("Seoul", "Asia/Seoul"), clock("London", "Europe/London")];
    }),
    ("widgets-countdown", |s| {
        s.open = Some(WidgetKind::Countdown);
        s.config.widgets.insert(WidgetKind::Countdown, None);
        s.config.widgets.insert(WidgetKind::Month, None);
    }),
    ("widgets-picked", |s| {
        s.selected = [WidgetKind::Clock, WidgetKind::Weather].into();
    }),
    ("widgets-phone", |s| {
        s.open = Some(WidgetKind::Phone);
        s.config.phone = Some("0123456789abcdef".into());
    }),
    ("style", |s| s.tab = Tab::Style),
    ("sound", |s| s.tab = Tab::Sound),
    ("colors", |s| s.tab = Tab::Colors),
    ("lighting", |s| {
        s.tab = Tab::Lighting;
        s.config.lighting.keyboard = Light { on: true, glow: Glow::Rainbow, ..Default::default() };
        s.config.lighting.mouse.on = true;
    }),
    ("screens", |s| s.tab = Tab::Screens),
    ("general", |s| {
        s.tab = Tab::General;
        s.config.goodnight_hours = Some((22 * 60 + 30, 7 * 60));
    }),
];

pub struct Shot {
    folder: PathBuf,
    at: usize,
    /// When this page was opened, and whether its picture was asked for.
    since: Option<Instant>,
    asked: bool,
    /// Opens a list of fonts by itself.
    pub fonts: bool,
    done: Arc<AtomicBool>,
}

impl Shot {
    pub fn wanted() -> Option<Self> {
        let folder = std::env::var_os("DESKSPACE_SHOT")?.into();
        Some(Self { folder, at: 0, since: None, asked: false, fonts: false, done: Arc::default() })
    }

    pub fn window(&self, window: ViewportBuilder) -> ViewportBuilder {
        let size = std::env::var("DESKSPACE_SHOT_SIZE").unwrap_or_default();
        let read = size.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
        let (w, h): (f32, f32) = read.unwrap_or((1080.0, 780.0));
        window
            .with_position(pos2(-12000.0, -12000.0))
            .with_inner_size([w, h])
            .with_clamp_size_to_monitor_size(false)
            .with_active(false)
            .with_taskbar(false)
            .with_decorations(false)
    }

    pub fn step(&mut self, s: &mut Settings, ctx: &egui::Context) {
        ctx.request_repaint_after(Duration::from_millis(30));
        let Some(since) = self.since else {
            if let Some(scale) = std::env::var("DESKSPACE_SHOT_SCALE").ok().and_then(|v| v.parse().ok()) {
                ctx.set_zoom_factor(scale);
            }
            s.pictures.clear();
            egui::Popup::close_all(ctx);
            self.fonts = PAGES[self.at].0 == FONTS;
            PAGES[self.at].1(s);
            self.since = Some(Instant::now());
            return;
        };
        let ready = since.elapsed() > Duration::from_millis(700) && !s.pictures.busy() && s.finding.is_none();
        if !self.asked && (ready || since.elapsed() > Duration::from_secs(20)) {
            self.asked = true;
            let file = self.folder.join(format!("{}.png", PAGES[self.at].0));
            let (done, again) = (self.done.clone(), ctx.clone());
            let taken = egui::ScreenshotCallback::new(move |image| {
                // On a thread of its own, because the window's is in another COM mode.
                std::thread::spawn(move || {
                    pictures::start_com();
                    if let Err(e) = pictures::write_png(&file, &image) {
                        let _ = std::fs::write(file.with_extension("txt"), e.to_string());
                    }
                    done.store(true, Relaxed);
                    again.request_repaint();
                });
            });
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(taken));
        }
        if self.done.swap(false, Relaxed) {
            (self.at, self.since, self.asked) = (self.at + 1, None, false);
            if self.at == PAGES.len() {
                std::process::exit(0);
            }
        }
    }
}
