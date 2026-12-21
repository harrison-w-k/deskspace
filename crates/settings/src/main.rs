//! The popup window. A separate program, so closing it frees everything it used.

#![windows_subsystem = "windows"]

mod dress;
mod find;
mod looks;
mod pages;
mod pictures;
mod sample;
mod shot;
mod snap;
mod system;
mod ui;
mod undo;
mod workshop;

use deskspace_core::{
    Config, MAIN_CLASS, Monitor, WM_ARRANGE, WM_RELOAD, Wallpaper, WidgetKind,
    config::{self, EffectLook, Style, Tone},
    monitor, placed_monitors, startup,
};
use eframe::egui::{
    self, Align2, CentralPanel, Color32, Frame, Key, Margin, Panel, Rect, RichText, Role, ScrollArea, Sense, TextureHandle, Ui,
    WidgetInfo, vec2,
};
use find::Finder;
use pictures::{Art, Pictures};
use sample::Sample;
use std::{
    collections::BTreeSet,
    fs,
    path::PathBuf,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant, SystemTime},
};

const TITLE: &str = "DeskSpace settings";

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Wallpaper,
    Themes,
    Widgets,
    Style,
    Sound,
    Colors,
    Lighting,
    Screens,
    General,
}

impl Tab {
    const ALL: [(Tab, &str, &str); 9] = [
        (Tab::Wallpaper, "\u{E91B}", "Wallpaper"),
        (Tab::Themes, "\u{E771}", "Themes"),
        (Tab::Widgets, "\u{E71D}", "Widgets"),
        (Tab::Style, "\u{E8D2}", "Style"),
        (Tab::Sound, "\u{E9E9}", "Sound"),
        (Tab::Colors, "\u{E790}", "Colors"),
        (Tab::Lighting, "\u{E781}", "Lighting"),
        (Tab::Screens, "\u{E7F4}", "Screens"),
        (Tab::General, "\u{E713}", "General"),
    ];
}

/// The parts of the Wallpaper page.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Gallery,
    Adjust,
    Turns,
}

/// What can change outside this window while it is open.
#[derive(Clone, Default, PartialEq)]
struct News {
    running: bool,
    screens: String,
    config: Option<SystemTime>,
    stills: Vec<PathBuf>,
}

impl News {
    fn now() -> Self {
        let folder = fs::read_dir(config::dir().join("stills"));
        let mut stills: Vec<PathBuf> = folder.into_iter().flatten().flatten().map(|e| e.path()).collect();
        stills.sort();
        Self {
            running: system::app_running(MAIN_CLASS),
            screens: monitor::set_key(&monitor::connected()),
            config: fs::metadata(config::dir().join("config.json")).and_then(|m| m.modified()).ok(),
            stills,
        }
    }
}

struct Settings {
    tab: Tab,
    part: Part,
    config: Config,
    saved: Config,
    changed_at: Option<Instant>,
    error: Option<String>,
    mons: Vec<Monitor>,
    picked: usize,
    /// The widget or screen being dragged.
    held: Option<snap::Held>,
    /// Widgets can be dragged on the desktop now.
    loose: bool,
    account: pages::account::Account,
    startup: bool,
    news: News,
    newer: Receiver<News>,
    pictures: Pictures,
    /// Windows' accent colour, as the app uses it.
    accent: [u8; 3],
    workshop: Vec<workshop::Found>,
    finding: Option<Receiver<Vec<workshop::Found>>>,
    /// The owner's own files, kept in the gallery while the window is open.
    mine: Vec<Wallpaper>,
    search: String,
    /// The effect whose options are shown, when several take turns.
    tuned: String,
    /// The widget whose options are shown.
    open: Option<WidgetKind>,
    /// The widget whose look is shown below its options.
    dressing: Option<WidgetKind>,
    picking: Option<dress::Picking>,
    weather: Finder,
    world: Finder,
    calendar_text: String,
    calendar_note: Option<String>,
    theme_name: String,
    /// Read when a page first needs them.
    fonts: Option<Vec<String>>,
    /// What the widgets were before the dashboard, to put back.
    before_dashboard: Option<Config>,
    /// Layouts before each change, and the ones undone.
    undo: Vec<config::Layout>,
    redo: Vec<config::Layout>,
    /// The layout as it was when the pointer was last let go.
    settled: config::Layout,
    /// Widgets picked together with Ctrl or Shift, to change all at once.
    selected: BTreeSet<WidgetKind>,
    /// Copied widgets and where each was on its screen, to paste on another.
    clip: Vec<(WidgetKind, [f64; 2])>,
    /// Which of the phone's addresses the code shows.
    phone_route: usize,
    /// Only in the mode that takes pictures of the pages. Nothing is saved or posted then.
    shot: Option<shot::Shot>,
}

fn main() -> eframe::Result {
    let shot = shot::Shot::wanted();
    if shot.is_none() && system::focus_existing(TITLE) {
        return Ok(());
    }
    let window = egui::ViewportBuilder::default().with_icon(system::icon());
    let (title, viewport) = match &shot {
        Some(s) => (shot::TITLE, s.window(window)),
        None => (TITLE, window.with_inner_size([1080.0, 780.0]).with_min_inner_size([760.0, 560.0])),
    };
    let options = eframe::NativeOptions { viewport, persist_window: false, ..Default::default() };
    eframe::run_native(
        title,
        options,
        Box::new(move |cc| {
            let ctx = &cc.egui_ctx;
            let accent = system::accent();
            ctx.set_theme(egui::Theme::Dark);
            ctx.set_fonts(ui::fonts());
            ctx.all_styles_mut(|s| ui::style(s, ui::accent_from(accent)));
            system::color_title_bar(title, [ui::SIDE.r(), ui::SIDE.g(), ui::SIDE.b()]);
            let mut settings = Settings::new(ctx, Config::load(), accent);
            settings.finding = Some(later(ctx, workshop::installed));
            settings.shot = shot;
            Ok(Box::new(settings))
        }),
    )
}

/// Runs something slow on its own thread, and shows the window again when it is done.
fn later<T: Send + 'static>(ctx: &egui::Context, what: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(what());
        ctx.request_repaint();
    });
    rx
}

/// Looks every two seconds, and wakes the window only when something changed.
fn watch(ctx: &egui::Context, mut last: News) -> Receiver<News> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let now = News::now();
            if now != last {
                last = now.clone();
                if tx.send(now).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        }
    });
    rx
}

impl Settings {
    fn new(ctx: &egui::Context, config: Config, accent: [u8; 3]) -> Self {
        let mons = placed_monitors(&config);
        let news = News::now();
        let mut settings = Self {
            tab: Tab::Wallpaper,
            part: Part::Gallery,
            picked: main_screen(&mons),
            held: None,
            loose: false,
            account: Default::default(),
            mons,
            saved: config.clone(),
            changed_at: None,
            error: None,
            startup: startup::enabled(),
            newer: watch(ctx, news.clone()),
            news,
            pictures: Pictures::new(ctx),
            accent,
            workshop: vec![],
            finding: None,
            mine: vec![],
            search: String::new(),
            tuned: String::new(),
            open: None,
            dressing: None,
            picking: None,
            weather: Finder::new(config.city.as_ref().map(|c| c.name.clone()).unwrap_or_default()),
            world: Finder::default(),
            calendar_text: String::new(),
            calendar_note: None,
            theme_name: String::new(),
            fonts: None,
            before_dashboard: None,
            undo: vec![],
            redo: vec![],
            settled: config.layout(),
            selected: BTreeSet::new(),
            clip: vec![],
            phone_route: 0,
            shot: None,
            config,
        };
        settings.collect_mine();
        settings
    }

    fn save(&mut self) {
        self.changed_at = None;
        if self.config == self.saved || self.shot.is_some() {
            return;
        }
        // Widgets may have been dragged on the desktop a moment ago.
        if self.loose && (&self.config.places, &self.config.widgets) == (&self.saved.places, &self.saved.widgets) {
            let now = Config::load();
            (self.config.places, self.config.widgets) = (now.places, now.widgets);
        }
        match self.config.save() {
            Ok(()) => {
                self.saved = self.config.clone();
                self.error = None;
                system::post(MAIN_CLASS, WM_RELOAD, 0);
            }
            Err(e) => self.error = Some(format!("Couldn't save: {e}")),
        }
    }

    fn set_loose(&mut self, on: bool) {
        self.loose = on;
        if self.shot.is_none() {
            system::post(MAIN_CLASS, WM_ARRANGE, if on { std::process::id() } else { 0 });
        }
    }

    fn take_news(&mut self, ctx: &egui::Context) {
        if let Some(found) = self.finding.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.workshop = found;
            self.finding = None;
            self.collect_mine();
        }
        self.pictures.tidy(ctx);
        self.account_news(ctx);
        let Some(news) = self.newer.try_iter().last() else { return };
        // Edited by hand or by another program. This window's own saves come by here too, and change nothing.
        if news.config != self.news.config && self.config == self.saved && self.shot.is_none() {
            let text = fs::read_to_string(config::dir().join("config.json")).unwrap_or_default();
            // Half-written files are left alone until they are whole.
            if serde_json::from_str::<Config>(&text).is_ok() {
                self.take(Config::load());
            }
        }
        // Screens plugged in or out while this is open.
        if news.screens != self.news.screens && !news.screens.is_empty() {
            self.place_screens();
        }
        self.news = news;
    }

    fn take(&mut self, config: Config) {
        if config == self.config {
            return;
        }
        self.saved = config.clone();
        self.config = config;
        self.weather = Finder::new(self.config.city.as_ref().map(|c| c.name.clone()).unwrap_or_default());
        self.collect_mine();
        self.place_screens();
    }

    fn place_screens(&mut self) {
        let before = self.mons.get(self.picked).map(|m| m.key.clone());
        self.mons = placed_monitors(&self.config);
        let same = self.mons.iter().position(|m| Some(&m.key) == before.as_ref());
        self.picked = same.unwrap_or(main_screen(&self.mons));
    }

    /// Pictures and videos that are in use and didn't come from Wallpaper Engine.
    fn collect_mine(&mut self) {
        let themed = self.config.themes.values().filter_map(|t| t.wallpaper.as_ref());
        for w in [&self.config.wallpaper].into_iter().chain(&self.config.rotation.wallpapers).chain(themed) {
            let own = matches!(w, Wallpaper::Image { .. } | Wallpaper::Video { .. });
            if own && !self.mine.contains(w) {
                self.mine.push(w.clone());
            }
        }
        self.mine.retain(|w| !self.workshop.iter().any(|f| f.wallpaper == *w));
    }

    fn effect_look(&self, effect: &str) -> EffectLook {
        self.config.effects.get(effect).copied().unwrap_or_default()
    }

    fn wallpaper_name(&self, w: &Wallpaper) -> String {
        if let Some(found) = self.workshop.iter().find(|f| f.wallpaper == *w) {
            return found.title.clone();
        }
        match w {
            Wallpaper::Windows => "Windows' own wallpaper".into(),
            Wallpaper::Black => "Plain black".into(),
            Wallpaper::Image { path } | Wallpaper::Video { path } => {
                path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
            }
            Wallpaper::Effect { name } => name.clone(),
            Wallpaper::Scene { .. } => "Wallpaper Engine scene".into(),
        }
    }

    /// A picture of a wallpaper, and the colours to show while there is none.
    fn wallpaper_art(&self, w: &Wallpaper, look: EffectLook) -> (Option<(String, Art)>, [[u8; 3]; 3]) {
        let plain = [[14, 16, 22], [38, 44, 58], [70, 80, 104]];
        let preview = || self.workshop.iter().find(|f| f.wallpaper == *w).and_then(|f| f.preview.clone());
        let file = match w {
            Wallpaper::Windows => return (None, plain),
            Wallpaper::Black => return (None, [[0; 3]; 3]),
            Wallpaper::Effect { name } => {
                let colors = look.colors.unwrap_or(looks::own_colors(name));
                let Some(bytes) = looks::picture(name) else { return (None, colors) };
                let art = match look.colors {
                    Some(own) => Art::Painted(Box::new(Art::Bytes(bytes)), own),
                    None => Art::Bytes(bytes),
                };
                return (Some((format!("{name}{:?}", look.colors), art)), colors);
            }
            Wallpaper::Image { path } => path.clone(),
            Wallpaper::Video { path } | Wallpaper::Scene { path } => preview().unwrap_or(path.clone()),
        };
        (Some((file.to_string_lossy().into_owned(), Art::File(file))), plain)
    }

    fn wallpaper_picture(
        &mut self,
        ctx: &egui::Context,
        slot: &str,
        w: &Wallpaper,
        look: EffectLook,
        size: [u32; 2],
    ) -> (Option<TextureHandle>, [[u8; 3]; 3]) {
        let (art, colors) = self.wallpaper_art(w, look);
        (art.and_then(|(key, art)| self.pictures.get(ctx, slot, &key, size, || art)), colors)
    }

    /// Draws what a screen shows now into a box: the still the app made for it, or else the wallpaper's own picture.
    fn backdrop(&mut self, ui: &Ui, rect: Rect, radius: u8) {
        let i = self.picked;
        let end = format!("-{i}.png");
        let still = self.news.stills.iter().rfind(|p| p.to_string_lossy().ends_with(&end)).cloned();
        if let Some(path) = still.filter(|_| self.config.wallpaper == self.saved.wallpaper) {
            let px = self.mons[i].px;
            // Small ones of their own, since scaling a large one down that far makes it jagged.
            let small = rect.width() * ui.pixels_per_point() < 480.0;
            let wide = if px.w < px.h { 480 } else if small { 360 } else { 1120 };
            let size = [wide, (wide as i64 * px.h as i64 / px.w.max(1) as i64) as u32];
            let key = path.to_string_lossy().into_owned();
            let slot = if small { format!("still{i} small") } else { format!("still{i}") };
            if let Some(t) = self.pictures.get(ui.ctx(), &slot, &key, size, || Art::File(path)) {
                return ui::picture(ui.painter(), rect, radius, Some(&t), [[0; 3]; 3]);
            }
        }
        let (texture, colors) = self.showing(ui.ctx());
        ui::picture(ui.painter(), rect, radius, texture.as_ref(), colors);
    }

    fn showing(&mut self, ctx: &egui::Context) -> (Option<TextureHandle>, [[u8; 3]; 3]) {
        let w = self.config.wallpaper.clone();
        let look = if let Wallpaper::Effect { name } = &w { self.effect_look(name) } else { EffectLook::default() };
        self.wallpaper_picture(ctx, "showing", &w, look, [800, 500])
    }

    /// The colour of bars and other highlights in a style.
    fn tone(&self, tone: Tone) -> [u8; 3] {
        let still = || self.pictures.striking(&format!("still{}", self.picked)).or(self.pictures.striking("showing"));
        match tone {
            Tone::Windows => self.accent,
            Tone::Wallpaper => still().unwrap_or(self.accent),
            Tone::Own(c) => c,
        }
    }

    /// Widgets as they would look now, with made-up contents.
    fn sample(&self, style: &Style, scale: f32, parts: Vec<(WidgetKind, [f32; 4])>) -> Sample {
        let c = &self.config;
        let config = Config {
            style: style.clone(),
            looks: c.looks.clone(),
            sound: c.sound,
            face: c.face,
            clock_seconds: c.clock_seconds,
            big_seconds: c.big_seconds,
            clock_24h: c.clock_24h,
            fahrenheit: c.fahrenheit,
            forecast: c.forecast,
            city: c.city.clone(),
            vitals: c.vitals.clone(),
            note: c.note.clone(),
            countdown: c.countdown.clone(),
            world: c.world.clone(),
            habits: c.habits.clone(),
            ..Default::default()
        };
        Sample { parts, scale, config, tone: self.tone(style.tone) }
    }

    fn paint_sample(&mut self, ui: &Ui, slot: &str, rect: Rect, mut sample: Sample) {
        let ppp = ui.pixels_per_point();
        sample.scale *= ppp;
        let size = (rect.size() * ppp).round().max(vec2(1.0, 1.0));
        let (key, size) = (format!("{sample:?}{size:?}"), [size.x as u32, size.y as u32]);
        if let Some(t) = self.pictures.get(ui.ctx(), slot, &key, size, || Art::Sample(Box::new(sample))) {
            let whole = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(t.id(), rect, whole, Color32::WHITE);
        }
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        ui.add_space(22.0);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new("DeskSpace").font(ui::strong(17.0)));
        });
        ui.add_space(14.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        for (tab, icon, name) in Tab::ALL {
            if tab == Tab::Screens {
                ui.add_space(6.0);
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(rect.shrink2(vec2(12.0, 0.0)), 0.0, ui::EDGE);
                ui.add_space(6.0);
            }
            let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
            let on = self.tab == tab;
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
            if r.clicked() && !on {
                self.tab = tab;
                self.pictures.clear();
            }
            let how = ui.ctx().animate_bool_responsive(r.id, on);
            let over = ui.ctx().animate_bool_responsive(r.id.with("over"), r.hovered() || r.has_focus());
            let paint = ui.painter();
            paint.rect_filled(rect, 9.0, ui::CARD.gamma_multiply(how.max(over * 0.6)));
            let bar = Rect::from_center_size(rect.left_center() + vec2(1.5, 0.0), vec2(3.0, 18.0 * how));
            paint.rect_filled(bar, 1.5, ui::accent(ui));
            if r.has_focus() {
                paint.rect_stroke(rect, 9.0, egui::Stroke::new(1.5, ui::accent(ui)), egui::StrokeKind::Inside);
            }
            let color = if on { ui::TEXT } else { ui::QUIET.lerp_to_gamma(ui::TEXT, over) };
            let mark = if on { ui::accent(ui) } else { color };
            paint.text(rect.left_center() + vec2(24.0, 0.0), Align2::CENTER_CENTER, icon, ui::icons(16.0), mark);
            let font = if on { ui::strong(14.0) } else { egui::FontId::proportional(14.0) };
            paint.text(rect.left_center() + vec2(44.0, 0.0), Align2::LEFT_CENTER, name, font, color);
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(14.0);
            if self.news.running {
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    let (dot, _) = ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.5, ui::GREEN);
                    ui::quiet(ui, "Running").on_hover_text(
                        "Changes apply right away. Closing this window leaves DeskSpace running in the tray.",
                    );
                });
            } else {
                if ui::main_button(ui, "Start DeskSpace").clicked() && !system::start_app() {
                    self.error = Some("deskspace.exe should be in the same folder as this program".into());
                }
                ui::warn(ui, "It isn't running.");
            }
        });
    }

    fn page(&mut self, ui: &mut Ui) {
        if let Some(e) = &self.error {
            ui.add_space(12.0);
            let text = RichText::new(e).color(ui::WARN);
            let frame = Frame::new().fill(ui::CARD).corner_radius(8).inner_margin(Margin::symmetric(12, 6));
            let close = frame.show(ui, |ui| {
                let shown = ui.horizontal(|ui| {
                    ui.label(text);
                    ui::icon_button(ui, "\u{E8BB}", "Close").clicked()
                });
                shown.inner
            });
            if close.inner {
                self.error = None;
            }
        }
        if self.mons.is_empty() {
            ui::header(ui, "DeskSpace", "Windows reports no screens right now.");
            return;
        }
        // What stays in view while the rest scrolls.
        let wide = ui.available_width() - 14.0;
        match self.tab {
            Tab::Style => self.style_top(ui),
            Tab::Sound => self.sound_top(ui),
            Tab::Lighting => self.lighting_top(ui),
            _ => {}
        }
        let scroll = ScrollArea::vertical().id_salt(self.tab as u8).auto_shrink(false);
        scroll.show(ui, |ui| {
            ui.set_max_width(wide);
            match self.tab {
                Tab::Wallpaper => self.wallpaper(ui),
                Tab::Themes => self.themes(ui),
                Tab::Widgets => self.widgets(ui),
                Tab::Style => self.style(ui),
                Tab::Sound => self.sound(ui),
                Tab::Colors => self.colors(ui),
                Tab::Lighting => self.lighting(ui),
                Tab::Screens => self.screens(ui),
                Tab::General => self.general(ui),
            }
            ui.add_space(20.0);
        });
    }
}

impl eframe::App for Settings {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.take_news(ui.ctx());
        if self.shot.is_none() {
            self.track_layout(ui.ctx());
            self.undo_keys(ui.ctx());
        }
        let side = if ui.available_width() < 900.0 { 164.0 } else { 204.0 };
        let frame = Frame::new().fill(ui::SIDE).inner_margin(Margin::symmetric(10, 0));
        let panel = Panel::left("pages").exact_size(side).resizable(false).show_separator_line(false).frame(frame);
        panel.show(ui, |ui| self.sidebar(ui));
        CentralPanel::default().frame(Frame::new().fill(ui::PAGE)).show(ui, |ui| {
            let all = ui.max_rect();
            let edge = ((all.width() - 1000.0) / 2.0).max(26.0);
            // The scroll bar goes beside the cards, not over them.
            let column = Rect::from_min_max(all.min + vec2(edge, 0.0), all.max - vec2(edge - 14.0, 0.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| self.page(ui));
        });

        // Save once a change has settled, not on every step of a drag.
        if self.config != self.saved && self.shot.is_none() {
            let pressed = ui.input(|i| i.pointer.any_down());
            let since = *self.changed_at.get_or_insert_with(Instant::now);
            if pressed {
                self.changed_at = None;
            } else if since.elapsed() > Duration::from_millis(350) {
                self.save();
            }
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        if let Some(mut shot) = self.shot.take() {
            shot.step(self, ui.ctx());
            self.shot = Some(shot);
        }
    }

    /// Otherwise the picture that holds every letter is as wide as the graphics card allows, and mostly empty.
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        input.max_texture_side = Some(2048);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save();
        if self.loose {
            self.set_loose(false);
        }
    }
}

fn main_screen(mons: &[Monitor]) -> usize {
    mons.iter().position(|m| m.primary).unwrap_or(0)
}

/// How far the arrow keys move this, which takes them once it is clicked: 1 for each press, or 10 with Shift.
fn arrows(ui: &Ui, r: &egui::Response) -> egui::Vec2 {
    if r.clicked() || r.drag_started() {
        r.request_focus();
    }
    if !r.has_focus() {
        return egui::Vec2::ZERO;
    }
    // Or they would go on to the next button.
    let keep = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
    ui.memory_mut(|m| m.set_focus_lock_filter(r.id, keep));
    let far = if ui.input(|i| i.modifiers.shift) { 10.0 } else { 1.0 };
    far * [
        (Key::ArrowLeft, vec2(-1.0, 0.0)),
        (Key::ArrowRight, vec2(1.0, 0.0)),
        (Key::ArrowUp, vec2(0.0, -1.0)),
        (Key::ArrowDown, vec2(0.0, 1.0)),
    ]
    .into_iter()
    .fold(egui::Vec2::ZERO, |by, (key, step)| by + step * ui.input(|i| i.num_presses(key)) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_from_outside_are_taken_in() {
        let mut s = Settings::new(&egui::Context::default(), Config::default(), [86, 204, 164]);
        let outside = Config { note: "from elsewhere".into(), ..Default::default() };
        s.take(outside.clone());
        assert!(s.config == outside && s.saved == outside, "and nothing is left to save");
    }

    /// Draws every page the way a narrow window would, which also finds any that can't be drawn.
    #[test]
    fn no_page_keeps_the_window_awake() {
        let ctx = egui::Context::default();
        ctx.set_fonts(ui::fonts());
        ctx.all_styles_mut(|s| ui::style(s, ui::GREEN));
        let mut s = Settings::new(&ctx, Config::default(), [86, 204, 164]);
        if s.mons.is_empty() {
            return;
        }
        for (tab, _, name) in Tab::ALL {
            s.tab = tab;
            let mut time = 0.0;
            let mut next = Duration::ZERO;
            // Long enough for animations to end and pictures to be made.
            for _ in 0..300 {
                time += 0.1;
                s.pictures.tidy(&ctx);
                let size = Rect::from_min_size(egui::Pos2::ZERO, vec2(560.0, 560.0));
                let input = egui::RawInput { screen_rect: Some(size), time: Some(time), focused: false, ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| s.page(ui));
                out.textures_delta.clear();
                next = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
                if !s.pictures.busy() && next > Duration::from_secs(1) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(next > Duration::from_secs(1), "{name} draws again after {next:?}");
        }
    }

    #[test]
    fn own_files_stay_in_the_gallery() {
        let file = Wallpaper::Image { path: "C:/a.jpg".into() };
        let config = Config { wallpaper: file.clone(), ..Default::default() };
        let mut s = Settings::new(&egui::Context::default(), config, [86, 204, 164]);
        s.config.wallpaper = Wallpaper::Windows;
        s.collect_mine();
        assert_eq!(s.mine, [file]);
    }
}
