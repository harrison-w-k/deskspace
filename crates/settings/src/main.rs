//! The popup window. A separate program, so closing it frees everything it used.

#![windows_subsystem = "windows"]

mod system;
mod workshop;

use deskspace_core::{
    Config, MAIN_CLASS, Monitor, Rect, WM_RELOAD, Wallpaper, WidgetKind,
    config::{City, EFFECTS, Follow, Ink, Look, PHONE_PORT, Position, Style, Weight},
    http, layout, monitor, place, placed_monitors, secret, startup,
};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, DragValue, FontId, Key, Panel, RichText, Sense, Slider, Stroke, StrokeKind,
    Ui, Vec2, pos2, vec2,
};
use std::{
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

const ACCENT: Color32 = Color32::from_rgb(86, 204, 164);
const QUIET: Color32 = Color32::from_rgb(160, 166, 180);
const WARN: Color32 = Color32::from_rgb(240, 170, 90);

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Screens,
    Wallpaper,
    Colors,
    Widgets,
}

struct Settings {
    tab: Tab,
    config: Config,
    saved: Config,
    changed_at: Option<Instant>,
    error: Option<String>,
    mons: Vec<Monitor>,
    picked: usize,
    startup: bool,
    running: bool,
    checked: Instant,
    city_text: String,
    cities: Vec<City>,
    city_note: Option<String>,
    searching: Option<Receiver<Result<Vec<City>, String>>>,
    calendar_text: String,
    calendar_note: Option<String>,
    workshop: Vec<(String, Wallpaper)>,
    finding: Receiver<Vec<(String, Wallpaper)>>,
    /// Read when the Widgets tab first needs them.
    fonts: Option<Vec<String>>,
}

fn main() -> eframe::Result {
    if system::focus_existing(TITLE) {
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([780.0, 720.0])
            .with_min_inner_size([640.0, 480.0])
            .with_icon(system::icon()),
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            cc.egui_ctx.all_styles_mut(style);
            Ok(Box::new(Settings::new()))
        }),
    )
}

const TITLE: &str = "DeskSpace settings";

fn style(s: &mut egui::Style) {
    for (_, font) in &mut s.text_styles {
        font.size *= 1.12;
    }
    s.spacing.item_spacing = vec2(10.0, 10.0);
    s.spacing.button_padding = vec2(12.0, 6.0);
    s.spacing.interact_size.y = 30.0;
    s.spacing.slider_width = 260.0;
    let v = &mut s.visuals;
    v.panel_fill = Color32::from_rgb(18, 21, 29);
    v.window_fill = v.panel_fill;
    v.extreme_bg_color = Color32::from_rgb(10, 12, 18);
    v.selection.bg_fill = Color32::from_rgb(38, 110, 88);
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.hyperlink_color = ACCENT;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(7);
        w.fg_stroke.color = Color32::from_rgb(232, 235, 242);
    }
    v.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(222, 226, 235);
}

impl Settings {
    fn new() -> Self {
        let config = Config::load();
        let mons = placed_monitors(&config);
        let (found, finding) = channel();
        std::thread::spawn(move || found.send(workshop::installed()));
        Self {
            workshop: vec![],
            finding,
            fonts: None,
            tab: Tab::Screens,
            picked: main_screen(&mons),
            mons,
            saved: config.clone(),
            changed_at: None,
            error: None,
            startup: startup::enabled(),
            running: system::app_running(MAIN_CLASS),
            checked: Instant::now(),
            city_text: config.city.as_ref().map(|c| c.name.clone()).unwrap_or_default(),
            cities: vec![],
            city_note: None,
            searching: None,
            calendar_text: String::new(),
            calendar_note: None,
            config,
        }
    }

    fn save(&mut self) {
        self.changed_at = None;
        if self.config == self.saved {
            return;
        }
        match self.config.save() {
            Ok(()) => {
                self.saved = self.config.clone();
                self.error = None;
                system::post(MAIN_CLASS, WM_RELOAD);
            }
            Err(e) => self.error = Some(format!("Couldn't save: {e}")),
        }
    }

    fn keep_layout(&mut self) {
        let places = self.mons.iter().map(|m| (m.key.clone(), m.mm)).collect();
        self.config.layouts.insert(monitor::set_key(&self.mons), places);
    }

    fn screens(&mut self, ui: &mut Ui) {
        heading(ui, "Screens", "Drag the screens to match where they really are on your desk. Sizes are true to scale.");
        let mut moved = self.desk(ui);
        ui.horizontal(|ui| {
            let m = &mut self.mons[self.picked];
            ui.label(RichText::new(&m.name).strong().color(ACCENT));
            for (label, value, range) in [
                ("across", &mut m.mm.x, -5000.0..=5000.0),
                ("down", &mut m.mm.y, -5000.0..=5000.0),
                ("width", &mut m.mm.w, 50.0..=3000.0),
                ("height", &mut m.mm.h, 50.0..=3000.0),
            ] {
                ui.label(label);
                moved |= ui.add(DragValue::new(value).range(range).speed(0.5).max_decimals(1).suffix(" mm")).changed();
            }
        });
        if moved {
            self.keep_layout();
        }
        ui.horizontal(|ui| {
            let m = &mut self.mons[self.picked];
            let mut changed = false;
            for (label, value, most, hint) in [
                ("turned", &mut m.angle.turn, 60.0, "Above 0, its right edge is nearer to you. Below 0, its left edge is"),
                ("tilted back", &mut m.angle.tilt, 60.0, "Above 0, its top leans away from you, like a laptop's"),
                ("leaning", &mut m.angle.lean, 90.0, "Above 0, it is turned clockwise on the wall"),
            ] {
                ui.label(label).on_hover_text(hint);
                let field = DragValue::new(value).range(-most..=most).speed(0.2).max_decimals(1).suffix("°");
                changed |= ui.add(field).on_hover_text(hint).changed();
            }
            if changed {
                self.config.angles.insert(m.key.clone(), m.angle);
            }
        });
        quiet(
            ui,
            "Angles make the wallpaper line up for someone about 60 cm in front of the middle of all screens. The green \
             outline is what an angled screen shows from there.",
        );
        if ui
            .button("Start over")
            .on_hover_text("Uses Little Big Mouse's saved layout for these screens, or a guess from Windows")
            .clicked()
        {
            self.config.layouts.remove(&monitor::set_key(&self.mons));
            for m in &self.mons {
                self.config.angles.remove(&m.key);
            }
            self.mons = placed_monitors(&self.config);
        }
        ui.separator();
        ui.checkbox(&mut self.config.cursor, "Move the cursor between screens by their real position");
        if self.mons.len() < 2 {
            quiet(ui, "Only one screen is connected, so there is nothing to cross right now.");
        } else {
            quiet(ui, "Ctrl+Alt+Shift+M turns this off and on at any time.");
        }
        let exe = std::env::current_exe().unwrap_or_default().with_file_name("deskspace.exe");
        if ui.checkbox(&mut self.startup, "Start DeskSpace with Windows").changed() && !startup::set(self.startup, &exe)
        {
            self.startup = !self.startup;
            self.error = Some("Couldn't change the startup setting".into());
        }
    }

    /// The desk seen from the front. Returns whether a screen was moved.
    fn desk(&mut self, ui: &mut Ui) -> bool {
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 290.0), Sense::hover());
        let paint = ui.painter_at(area);
        paint.rect_filled(area, 10.0, ui.visuals().extreme_bg_color);
        // The view holds still during a drag, or the screen would run from the pointer.
        let view_id = ui.scope_id().with("view");
        let dragging = ui.input(|i| i.pointer.any_down());
        let fresh = layout::bounds(self.mons.iter().map(|m| m.mm));
        let all = if dragging { ui.data(|d| d.get_temp::<[f64; 4]>(view_id)) } else { None }
            .map_or(fresh, |[x, y, w, h]| Rect { x, y, w, h });
        ui.data_mut(|d| d.insert_temp(view_id, [all.x, all.y, all.w, all.h]));
        let scale = ((area.width() - 60.0) as f64 / all.w).min((area.height() - 40.0) as f64 / all.h) as f32;
        let middle = pos2((all.x + all.w / 2.0) as f32, (all.y + all.h / 2.0) as f32);
        let mut moved = false;
        for i in 0..self.mons.len() {
            let m = &self.mons[i];
            let corner = area.center() + (pos2(m.mm.x as f32, m.mm.y as f32) - middle) * scale;
            let rect = egui::Rect::from_min_size(corner, vec2(m.mm.w as f32, m.mm.h as f32) * scale);
            let r = ui.interact(rect, ui.scope_id().with(("screen", i)), Sense::click_and_drag());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &m.name));
            if r.clicked() || r.drag_started() {
                self.picked = i;
            }
            let picked = self.picked == i;
            let fill = if picked { Color32::from_rgb(38, 78, 72) } else { Color32::from_rgb(38, 44, 60) };
            let edge = if picked || r.hovered() || r.has_focus() { ACCENT } else { Color32::from_rgb(90, 98, 120) };
            paint.rect(rect, 4.0, fill, Stroke::new(1.5, edge), StrokeKind::Inside);
            let text = |dy: f32, text: String, size: f32, color| {
                let at = rect.center() + vec2(0.0, dy);
                paint.with_clip_rect(rect).text(at, Align2::CENTER_CENTER, text, FontId::proportional(size), color)
            };
            text(-9.0, m.name.clone(), 14.0, Color32::WHITE);
            text(9.0, format!("{} x {}", m.px.w, m.px.h), 12.0, QUIET);
            if m.angle != Default::default() {
                let seen = layout::canvas(&self.mons);
                let eye = [seen.x + seen.w / 2.0, seen.y + seen.h / 2.0, layout::DISTANCE];
                let glass = layout::glass(m.mm, m.angle, eye);
                let outline = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|p| {
                    let [x, y] = layout::through(&glass, p);
                    rect.min + vec2(x as f32 * rect.width(), y as f32 * rect.height())
                });
                paint.add(egui::Shape::closed_line(outline.to_vec(), Stroke::new(1.5, ACCENT)));
            }

            let mut by = Vec2::ZERO;
            if r.dragged() {
                by = r.drag_delta() / scale;
            } else if r.has_focus() {
                // Arrow keys move the focused screen 1 mm at a time.
                for (key, step) in [
                    (Key::ArrowLeft, vec2(-1.0, 0.0)),
                    (Key::ArrowRight, vec2(1.0, 0.0)),
                    (Key::ArrowUp, vec2(0.0, -1.0)),
                    (Key::ArrowDown, vec2(0.0, 1.0)),
                ] {
                    by += step * ui.input(|i| i.num_presses(key)) as f32;
                }
            }
            if by != Vec2::ZERO {
                self.mons[i].mm.x += by.x as f64;
                self.mons[i].mm.y += by.y as f64;
                moved = true;
            }
            if r.drag_stopped() {
                let others: Vec<_> = (0..self.mons.len()).filter(|&j| j != i).map(|j| self.mons[j].mm).collect();
                snap(&mut self.mons[i].mm, &others);
                moved = true;
            }
        }
        moved
    }

    fn wallpaper(&mut self, ui: &mut Ui) {
        heading(
            ui,
            "Wallpaper",
            "One picture or video across every screen at true scale, with the space between screens left out.",
        );
        if let Ok(found) = self.finding.try_recv() {
            self.workshop = found;
        }
        let title = self.workshop.iter().find(|(_, w)| *w == self.config.wallpaper).map(|(title, _)| title.clone());
        let current = match &self.config.wallpaper {
            _ if title.is_some() => title.clone().unwrap_or_default(),
            Wallpaper::Windows => "Windows' own wallpaper".to_string(),
            Wallpaper::Image { path } | Wallpaper::Video { path } => {
                path.file_name().unwrap_or_default().to_string_lossy().into_owned()
            }
            Wallpaper::Effect { name } => format!("{name} effect"),
            Wallpaper::Scene { .. } => "A Wallpaper Engine scene".to_string(),
        };
        ui.horizontal(|ui| {
            ui.label("Now showing");
            ui.label(RichText::new(current).strong().color(ACCENT));
        });
        ui.horizontal(|ui| {
            if ui.button("Choose a picture or video...").clicked()
                && let Some(path) = system::pick_file()
            {
                let video = path.extension().is_some_and(|e| {
                    let e = e.to_string_lossy().to_lowercase();
                    system::VIDEOS.contains(&e.as_str())
                });
                self.config.wallpaper = if video { Wallpaper::Video { path } } else { Wallpaper::Image { path } };
            }
            if ui.button("Use Windows' own").on_hover_text("Puts back what you had before DeskSpace").clicked() {
                self.config.wallpaper = Wallpaper::Windows;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Built-in effects");
            for name in EFFECTS {
                let on = matches!(&self.config.wallpaper, Wallpaper::Effect { name: n } if n == name);
                if ui.selectable_label(on, name).clicked() {
                    self.config.wallpaper = Wallpaper::Effect { name: name.into() };
                }
            }
        });
        if !self.workshop.is_empty() {
            ui.horizontal(|ui| {
                let label = ui.label("From Wallpaper Engine").id;
                let shown = title.as_deref().unwrap_or("Choose one...");
                let list = egui::ComboBox::from_id_salt("workshop").selected_text(shown).width(380.0).truncate();
                list.show_ui(ui, |ui| {
                    for (title, wallpaper) in &self.workshop {
                        ui.selectable_value(&mut self.config.wallpaper, wallpaper.clone(), title);
                    }
                })
                .response
                .labelled_by(label);
            });
        }
        if matches!(self.config.wallpaper, Wallpaper::Scene { .. }) {
            quiet(ui, "Scenes show their pictures and the most used effects, but not yet particles, text, sound or scripts.");
        }
        let framed = !matches!(self.config.wallpaper, Wallpaper::Windows | Wallpaper::Effect { .. });
        let follows = self.config.follow != Follow::Nothing;
        let moving = match self.config.wallpaper {
            Wallpaper::Windows => false,
            Wallpaper::Image { .. } => follows,
            Wallpaper::Video { .. } | Wallpaper::Effect { .. } | Wallpaper::Scene { .. } => true,
        };
        ui.separator();
        ui.add_enabled_ui(framed, |ui| {
            let f = &mut self.config.framing;
            egui::Grid::new("framing").spacing(vec2(16.0, 10.0)).show(ui, |ui| {
                ui.label("Zoom");
                ui.add(Slider::new(&mut f.zoom, 1.0..=4.0).max_decimals(2));
                ui.end_row();
                ui.label("Left or right");
                ui.add(Slider::new(&mut f.pan_x, -1.0..=1.0).max_decimals(2));
                ui.end_row();
                ui.label("Up or down");
                ui.add(Slider::new(&mut f.pan_y, -1.0..=1.0).max_decimals(2));
                ui.end_row();
            });
        });
        ui.add_enabled_ui(moving, |ui| {
            ui.horizontal(|ui| {
                ui.label("Smoothness");
                for fps in [15, 30, 60] {
                    ui.selectable_value(&mut self.config.fps, fps, format!("{fps} fps"));
                }
            });
        });
        ui.separator();
        ui.add_enabled_ui(self.config.wallpaper != Wallpaper::Windows, |ui| self.point_of_view(ui));
        quiet(
            ui,
            "Animation stops on a screen with a maximized app, and everywhere on battery, where a still picture takes \
             over and the video's memory is given back.",
        );
    }

    fn point_of_view(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("Depth follows");
            for (follow, name) in [(Follow::Nothing, "Nothing"), (Follow::Mouse, "The mouse"), (Follow::Head, "My head")] {
                ui.selectable_value(&mut self.config.follow, follow, name);
            }
        });
        if self.config.follow == Follow::Nothing {
            quiet(ui, "Follow something, and the screens look like windows into a space behind them.");
            return;
        }
        ui.horizontal(|ui| {
            let label = ui.label("Strength").id;
            ui.add(Slider::new(&mut self.config.depth, 0.0..=3.0).max_decimals(1)).labelled_by(label);
        });
        if self.config.follow == Follow::Head {
            let tracker = self.config.tracker_folder();
            if !tracker.join(r"tracker\tracker.py").exists() || !tracker.join(r".venv\Scripts\python.exe").exists() {
                ui.label(RichText::new(format!("The head tracker isn't in {}", tracker.display())).color(WARN));
            }
            ui.horizontal(|ui| {
                ui.label("The camera is on");
                let at = &mut self.config.camera_on;
                let name = at.as_ref().and_then(|k| self.mons.iter().find(|m| m.key == *k));
                let name = name.map_or("Main screen", |m| &m.name);
                egui::ComboBox::from_id_salt("camera").selected_text(name).width(190.0).show_ui(ui, |ui| {
                    ui.selectable_value(at, None, "Main screen");
                    for m in &self.mons {
                        ui.selectable_value(at, Some(m.key.clone()), &m.name);
                    }
                });
            });
            quiet(ui, "The camera is on only while the wallpaper can be seen, and its picture never leaves this PC.");
        }
    }

    fn pick_screen(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("Screen");
            for (i, m) in self.mons.iter().enumerate() {
                ui.selectable_value(&mut self.picked, i, &m.name);
            }
        });
    }

    fn colors(&mut self, ui: &mut Ui) {
        heading(
            ui,
            "Colors",
            "Make the wallpaper match from screen to screen. Only the wallpaper changes, not your apps or the screen itself.",
        );
        self.pick_screen(ui);
        let ours = self.config.wallpaper != Wallpaper::Windows;
        if !ours {
            ui.label(RichText::new("These need a wallpaper from the Wallpaper tab. Windows' own is never changed.").color(WARN));
        }
        let key = self.mons[self.picked].key.clone();
        let before = self.config.colors.get(&key).copied().unwrap_or_default();
        let mut look = before;
        ui.add_enabled_ui(ours, |ui| {
            egui::Grid::new("colors").spacing(vec2(16.0, 10.0)).show(ui, |ui| {
                for (name, value, less, more) in [
                    ("Brightness", &mut look.brightness, "darker", "brighter"),
                    ("Contrast", &mut look.contrast, "softer", "harder"),
                    ("Saturation", &mut look.saturation, "greyer", "richer"),
                    ("Warmth", &mut look.warmth, "bluer", "more orange"),
                    ("Tint", &mut look.tint, "greener", "pinker"),
                    ("Red", &mut look.red, "less", "more"),
                    ("Green", &mut look.green, "less", "more"),
                    ("Blue", &mut look.blue, "less", "more"),
                ] {
                    let label = ui.label(name).id;
                    quiet(ui, less);
                    // In hundredths, so it is easy to set the same on two screens.
                    let mut percent = (*value * 100.0).round();
                    if ui.add(Slider::new(&mut percent, -100.0..=100.0).step_by(1.0)).labelled_by(label).changed() {
                        *value = percent / 100.0;
                    }
                    quiet(ui, more);
                    ui.end_row();
                }
            });
            if ui.add_enabled(look != Look::default(), egui::Button::new("Reset this screen")).clicked() {
                look = Look::default();
            }
        });
        if look != before {
            self.config.colors.insert(key, look);
        }
        quiet(ui, "The wallpaper follows when you let go of a slider. Start with the screen you like least.");
    }

    /// The picked screen with its widgets, to drag them where they belong.
    fn arrange(&mut self, ui: &mut Ui) {
        let m = &self.mons[self.picked];
        let most = vec2(ui.available_width(), 400.0);
        let k = (most.x / m.px.w as f32).min(most.y / m.px.h as f32);
        let (area, _) = ui.allocate_exact_size(vec2(m.px.w as f32, m.px.h as f32) * k, Sense::hover());
        let paint = ui.painter_at(area);
        paint.rect(area, 6.0, ui.visuals().extreme_bg_color, Stroke::new(1.0, Color32::from_rgb(90, 98, 120)), StrokeKind::Inside);
        let mut here: Vec<_> = place::widgets(&self.config, &self.mons, |kind, m| place::full_size(&self.config, kind, m))
            .into_iter()
            .filter(|(_, on, _)| *on == self.picked)
            .map(|(kind, _, at)| {
                let corner = vec2((at.x - m.px.x) as f32, (at.y - m.px.y) as f32) * k;
                (kind, egui::Rect::from_min_size(area.min + corner, vec2(at.w as f32, at.h as f32) * k))
            })
            .collect();
        // It is much wider than the others, so it goes under them.
        here.sort_by_key(|(kind, _)| *kind != WidgetKind::Visualizer);
        let mut moved = None;
        for &(kind, rect) in &here {
            let r = ui.interact(rect, ui.scope_id().with(("widget", kind.label())), Sense::click_and_drag());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, kind.label()));
            let held = r.dragged() || r.hovered() || r.has_focus();
            let fill = if held { Color32::from_rgb(38, 78, 72) } else { Color32::from_rgb(38, 44, 60) };
            paint.rect(rect, 3.0, fill.gamma_multiply(0.8), Stroke::new(1.0, if held { ACCENT } else { QUIET }), StrokeKind::Inside);
            let font = FontId::proportional(11.0);
            if kind == WidgetKind::Goodnight {
                // Too small to write in.
                let beside = rect.right_center() + vec2(4.0, 0.0);
                paint.text(beside, Align2::LEFT_CENTER, kind.label(), font, QUIET);
            } else {
                let inside = paint.with_clip_rect(rect);
                inside.text(rect.center(), Align2::CENTER_CENTER, kind.label(), font, Color32::WHITE);
            }
            let mut by = r.drag_delta();
            if r.has_focus() {
                // Arrow keys move the focused widget, one point of this picture at a time.
                for (key, step) in [
                    (Key::ArrowLeft, vec2(-1.0, 0.0)),
                    (Key::ArrowRight, vec2(1.0, 0.0)),
                    (Key::ArrowUp, vec2(0.0, -1.0)),
                    (Key::ArrowDown, vec2(0.0, 1.0)),
                ] {
                    by += step * ui.input(|i| i.num_presses(key)) as f32;
                }
            }
            if by == Vec2::ZERO && !r.drag_stopped() {
                continue;
            }
            // From the saved place, not the one rounded to pixels, or slow drags would creep.
            let put = place::chosen(&self.config, kind).filter(|p| p.monitor == m.key);
            let from = put.map_or(rect.min - area.min, |p| vec2(p.x as f32 * area.width(), p.y as f32 * area.height()));
            let to = from + by;
            let mut at = Rect { x: to.x as f64, y: to.y as f64, w: rect.width() as f64, h: rect.height() as f64 };
            let all = Rect { x: 0.0, y: 0.0, w: area.width() as f64, h: area.height() as f64 };
            if r.drag_stopped() {
                let mut others = vec![all];
                others.extend(here.iter().filter(|(k, _)| *k != kind).map(|(_, r)| Rect {
                    x: (r.min.x - area.min.x) as f64,
                    y: (r.min.y - area.min.y) as f64,
                    w: r.width() as f64,
                    h: r.height() as f64,
                }));
                snap(&mut at, &others);
            }
            let x = at.x.clamp(0.0, (all.w - at.w).max(0.0)) / all.w;
            let y = at.y.clamp(0.0, (all.h - at.h).max(0.0)) / all.h;
            moved = Some((kind, Position { assigned: Some(m.key.clone()), monitor: m.key.clone(), x, y }));
        }
        if let Some((kind, place)) = moved {
            self.config.widgets.insert(kind, place.assigned.clone());
            self.config.places.insert(kind, place);
        }
    }

    fn widgets(&mut self, ui: &mut Ui) {
        heading(
            ui,
            "Widgets",
            "Drag widgets to where they belong on each screen. On the desktop they stay put. Choosing another screen \
             below moves a widget there, into a column on the right.",
        );
        self.style(ui);
        quiet(ui, "The visualizer, Claude and system bars use your Windows accent color, lightened if it is very dark.");
        ui.separator();
        self.pick_screen(ui);
        self.arrange(ui);
        let name_of = |key: &Option<String>| match key {
            None => "Main screen".to_string(),
            Some(k) => self.mons.iter().find(|m| m.key == *k).map_or("Not connected".into(), |m| m.name.clone()),
        };
        egui::Grid::new("widgets").spacing(vec2(24.0, 8.0)).show(ui, |ui| {
            for kind in WidgetKind::ALL {
                let mut on = self.config.widgets.contains_key(&kind);
                if ui.checkbox(&mut on, kind.label()).changed() {
                    if on {
                        self.config.widgets.insert(kind, None);
                    } else {
                        self.config.widgets.remove(&kind);
                    }
                }
                if let Some(at) = self.config.widgets.get_mut(&kind) {
                    let before = at.clone();
                    egui::ComboBox::from_id_salt(kind.label()).selected_text(name_of(at)).width(190.0).show_ui(
                        ui,
                        |ui| {
                            ui.selectable_value(at, None, "Main screen");
                            for m in &self.mons {
                                ui.selectable_value(at, Some(m.key.clone()), &m.name);
                            }
                        },
                    );
                    if *at != before {
                        self.picked = self.mons.iter().position(|m| at.as_ref().map_or(m.primary, |k| m.key == *k)).unwrap_or(0);
                    }
                }
                ui.end_row();
            }
        });
        quiet(ui, "Goodnight turns every wallpaper pure black and hides the widgets. Ctrl+Alt+G does the same.");
        ui.checkbox(&mut self.config.clock_24h, "24-hour clock");

        ui.separator();
        ui.horizontal(|ui| {
            let label = ui.label("Weather for");
            let field = ui.add(egui::TextEdit::singleline(&mut self.city_text).hint_text("City").desired_width(200.0));
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            field.labelled_by(label.id);
            let ready = self.searching.is_none() && !self.city_text.trim().is_empty();
            if ui.add_enabled(ready, egui::Button::new("Find")).clicked() || (enter && ready) {
                self.find_city(ui.ctx().clone());
            }
            ui.selectable_value(&mut self.config.fahrenheit, true, "°F");
            ui.selectable_value(&mut self.config.fahrenheit, false, "°C");
        });
        let mut chosen = None;
        for c in &self.cities {
            if ui.selectable_label(self.config.city.as_ref() == Some(c), &c.name).clicked() {
                chosen = Some(c.clone());
            }
        }
        if let Some(mut c) = chosen {
            // "Springfield, Illinois, United States" is too long for the widget.
            c.name = c.name.split(',').next().unwrap_or_default().to_string();
            self.city_text = c.name.clone();
            self.config.city = Some(c);
            self.cities.clear();
        }
        if let Some(note) = &self.city_note {
            ui.label(RichText::new(note).color(WARN));
        }

        ui.separator();
        ui.horizontal(|ui| {
            let label = ui.label("Google Calendar");
            let hint = if self.config.calendar.is_some() { "Saved. Paste another to replace it" } else { "https://..." };
            ui.add(egui::TextEdit::singleline(&mut self.calendar_text).password(true).hint_text(hint).desired_width(330.0))
                .labelled_by(label.id);
            let text = self.calendar_text.trim().replacen("webcal://", "https://", 1);
            if ui.add_enabled(!text.is_empty(), egui::Button::new("Save")).clicked() {
                if !text.starts_with("https://") {
                    self.calendar_note = Some("The address must start with https://".into());
                } else if let Some(hidden) = secret::protect(&text) {
                    self.config.calendar = Some(hidden);
                    self.calendar_text.clear();
                    self.calendar_note = None;
                } else {
                    self.calendar_note = Some("Windows couldn't encrypt the address, so it wasn't saved".into());
                }
            }
            if self.config.calendar.is_some() && ui.button("Remove").clicked() {
                self.config.calendar = None;
            }
        });
        if let Some(note) = &self.calendar_note {
            ui.label(RichText::new(note).color(WARN));
        }
        quiet(
            ui,
            "In Google Calendar: Settings, your calendar, Integrate calendar, \"Secret address in iCal format\". \
             ShadowDesk's Apps Script address works too. It is stored encrypted on this PC.",
        );
        if self.config.widgets.contains_key(&WidgetKind::Phone) {
            ui.separator();
            self.phone(ui);
        }
    }

    /// How the widgets' text looks: ready-made styles, and each choice by itself.
    fn style(&mut self, ui: &mut Ui) {
        let fonts = self.fonts.get_or_insert_with(system::fonts);
        let style = &mut self.config.style;
        ui.horizontal_wrapped(|ui| {
            ui.label("Style");
            for (name, ready) in styles() {
                if ready.font.as_ref().is_none_or(|f| fonts.contains(f)) {
                    ui.selectable_value(style, ready, name);
                }
            }
        });
        ui.horizontal(|ui| {
            let label = ui.label("Font");
            egui::ComboBox::from_id_salt("font")
                .selected_text(style.font.as_deref().unwrap_or("Windows' own"))
                .width(240.0)
                .height(320.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut style.font, None, "Windows' own");
                    for name in fonts {
                        ui.selectable_value(&mut style.font, Some(name.clone()), name.as_str());
                    }
                })
                .response
                .labelled_by(label.id);
            for (weight, name) in [(Weight::Light, "Light"), (Weight::Mixed, "Mixed"), (Weight::Bold, "Bold")] {
                ui.selectable_value(&mut style.weight, weight, name);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Text");
            ui.selectable_value(&mut style.ink, Ink::White, "White");
            ui.selectable_value(&mut style.ink, Ink::Accent, "Accent color");
            let mut own = if let Ink::Own(c) = style.ink { c } else { [255; 3] };
            if ui.color_edit_button_srgb(&mut own).on_hover_text("A color of your own").changed() {
                style.ink = Ink::Own(own);
            }
            ui.checkbox(&mut style.capitals, "Capitals");
            ui.checkbox(&mut style.blocky, "Blocky pixels");
        });
    }

    fn phone(&mut self, ui: &mut Ui) {
        let Some(key) = &self.config.phone else {
            ui.horizontal(|ui| {
                ui.label("iPhone battery");
                if ui.button("Set it up").clicked() {
                    self.config.phone = secret::new_key();
                }
            });
            quiet(ui, "Your iPhone tells DeskSpace its battery level over your Wi-Fi, with a Shortcut you make once.");
            return;
        };
        let name = std::env::var("COMPUTERNAME").unwrap_or_default().to_lowercase() + ".local";
        ui.label("iPhone battery");
        let (tailscale, network) = system::addresses();
        let anywhere = tailscale.is_some();
        for (label, host) in [("Over Tailscale", tailscale), ("Same Wi-Fi", Some(name)), ("Same Wi-Fi, by number", network)] {
            let Some(host) = host else { continue };
            ui.horizontal(|ui| {
                let address = format!("http://{host}:{PHONE_PORT}/{key}/");
                ui.label(label);
                ui.label(RichText::new(&address).monospace().color(ACCENT));
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(address);
                }
            });
        }
        quiet(
            ui,
            "On the iPhone: Shortcuts, Automation, +, then Charger or Battery Level, with Run Immediately. Add the \
             actions Get Battery Level and Get Contents of URL. The URL is one of these addresses with the \
             Battery Level variable right after the last slash. Windows may ask whether DeskSpace can use the \
             network: allow it.",
        );
        quiet(
            ui,
            if anywhere {
                "With Tailscale on the iPhone too, its address works from anywhere and never changes. Campus and \
                 guest Wi-Fi often stop devices from reaching each other, so the other two may fail there."
            } else {
                "Campus and guest Wi-Fi often stop devices from reaching each other."
            },
        );
    }

    fn find_city(&mut self, ctx: egui::Context) {
        let (tx, rx) = channel();
        let text = self.city_text.trim().to_string();
        self.searching = Some(rx);
        self.city_note = None;
        self.cities.clear();
        std::thread::spawn(move || {
            let _ = tx.send(search_city(&text));
            ctx.request_repaint();
        });
    }
}

impl eframe::App for Settings {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        if let Some(found) = self.searching.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.searching = None;
            match found {
                Ok(cities) if cities.is_empty() => self.city_note = Some("No city by that name".into()),
                Ok(cities) => self.cities = cities,
                Err(e) => self.city_note = Some(format!("Couldn't search: {e}")),
            }
        }
        if self.checked.elapsed() > Duration::from_secs(2) {
            self.checked = Instant::now();
            self.running = system::app_running(MAIN_CLASS);
            // Screens plugged in or out while this is open.
            let now = monitor::connected();
            if monitor::set_key(&now) != monitor::set_key(&self.mons) && !now.is_empty() {
                self.mons = placed_monitors(&self.config);
                self.picked = main_screen(&self.mons);
            }
        }
        ui.ctx().request_repaint_after(Duration::from_secs(2));

        Panel::top("tabs").show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (tab, name) in [(Tab::Screens, "Screens"), (Tab::Wallpaper, "Wallpaper"), (Tab::Colors, "Colors"), (Tab::Widgets, "Widgets")] {
                    ui.selectable_value(&mut self.tab, tab, RichText::new(name).size(16.0));
                }
            });
            ui.add_space(6.0);
        });
        Panel::bottom("status").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if let Some(e) = &self.error {
                    ui.label(RichText::new(e).color(WARN));
                } else if self.running {
                    quiet(ui, "Changes apply right away. Closing this window leaves DeskSpace running in the tray.");
                } else {
                    ui.label(RichText::new("DeskSpace isn't running.").color(WARN));
                    if ui.button("Start it").clicked() && !system::start_app() {
                        self.error = Some("deskspace.exe should be in the same folder as this program".into());
                    }
                }
            });
            ui.add_space(4.0);
        });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                _ if self.mons.is_empty() => quiet(ui, "Windows reports no screens right now."),
                Tab::Screens => self.screens(ui),
                Tab::Wallpaper => self.wallpaper(ui),
                Tab::Colors => self.colors(ui),
                Tab::Widgets => self.widgets(ui),
            });
        });

        // Save once a change has settled, not on every step of a drag.
        if self.config != self.saved {
            let pressed = ui.input(|i| i.pointer.any_down());
            let since = *self.changed_at.get_or_insert_with(Instant::now);
            if pressed {
                self.changed_at = None;
            } else if since.elapsed() > Duration::from_millis(350) {
                self.save();
            }
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save();
    }
}

fn heading(ui: &mut Ui, title: &str, text: &str) {
    ui.add_space(4.0);
    ui.heading(title);
    quiet(ui, text);
    ui.add_space(4.0);
}

/// Text styles for different kinds of wallpaper.
fn styles() -> [(&'static str, Style); 9] {
    let style = |font: &str| Style { font: Some(font.into()), ..Default::default() };
    let (light, bold) = (Weight::Light, Weight::Bold);
    [
        ("Windows", Style::default()),
        ("Blocky", Style { weight: bold, blocky: true, ..style("Consolas") }),
        ("Terminal", Style { ink: Ink::Own([126, 231, 135]), ..style("Cascadia Mono") }),
        ("Sci-fi", Style { weight: light, capitals: true, ink: Ink::Own([125, 207, 255]), ..style("Bahnschrift") }),
        ("Poster", Style { weight: bold, capitals: true, ..style("Franklin Gothic") }),
        ("Storybook", Style { ink: Ink::Own([255, 236, 200]), ..style("Georgia") }),
        ("Handwritten", style("Segoe Print")),
        ("Elegant", Style { weight: light, capitals: true, ..style("Century Gothic") }),
        ("Rounded", style("Arial Rounded MT")),
    ]
}

fn main_screen(mons: &[Monitor]) -> usize {
    mons.iter().position(|m| m.primary).unwrap_or(0)
}

fn quiet(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(QUIET));
}

/// Lines a dropped screen up with its neighbours when it is within 6 mm of doing so.
fn snap(m: &mut Rect, others: &[Rect]) {
    let nearest = |from: [f64; 2], to: Vec<f64>| {
        from.into_iter()
            .flat_map(|a| to.iter().map(move |b| b - a))
            .filter(|d| d.abs() < 6.0)
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            .unwrap_or(0.0)
    };
    let (dx, dy) = (
        nearest([m.x, m.right()], others.iter().flat_map(|o| [o.x, o.right()]).collect()),
        nearest([m.y, m.bottom()], others.iter().flat_map(|o| [o.y, o.bottom()]).collect()),
    );
    m.x += dx;
    m.y += dy;
}

fn search_city(text: &str) -> Result<Vec<City>, String> {
    let encoded: String = text
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    let body = http::get(&format!("https://geocoding-api.open-meteo.com/v1/search?name={encoded}&count=6"))?;
    parse_cities(&body)
}

fn parse_cities(body: &[u8]) -> Result<Vec<City>, String> {
    #[derive(serde::Deserialize)]
    struct Reply {
        #[serde(default)]
        results: Vec<Place>,
    }
    #[derive(serde::Deserialize)]
    struct Place {
        name: String,
        latitude: f64,
        longitude: f64,
        admin1: Option<String>,
        country: Option<String>,
    }
    let reply: Reply = serde_json::from_slice(body).map_err(|_| "unexpected answer")?;
    Ok(reply
        .results
        .into_iter()
        .map(|p| City {
            name: [Some(p.name), p.admin1, p.country].into_iter().flatten().collect::<Vec<_>>().join(", "),
            lat: p.latitude,
            lon: p.longitude,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_to_near_edges_only() {
        let laptop = Rect { x: 0.0, y: 0.0, w: 344.0, h: 215.0 };
        let mut m = Rect { x: 347.0, y: 40.0, w: 527.0, h: 296.0 };
        snap(&mut m, &[laptop]);
        assert_eq!((m.x, m.y), (344.0, 40.0));
        let mut far = Rect { x: 360.0, y: -300.0, w: 527.0, h: 296.0 };
        snap(&mut far, &[laptop]);
        assert_eq!((far.x, far.y), (360.0, -296.0));
    }

    #[test]
    fn reads_cities() {
        let body = br#"{"results":[{"name":"London","latitude":51.5,"longitude":-0.1,"admin1":"England","country":"UK"}]}"#;
        assert_eq!(parse_cities(body).unwrap()[0].name, "London, England, UK");
        assert!(parse_cities(b"{}").unwrap().is_empty());
        assert!(parse_cities(b"<html>").is_err());
    }

    #[test]
    fn dragging_a_widget_places_it_on_that_screen() {
        let mon = |key: &str, x, primary| Monitor {
            key: key.into(),
            name: key.into(),
            path: String::new(),
            px: deskspace_core::Px { x, y: 0, w: 2000, h: 1000 },
            mm: Rect { x: 0.0, y: 0.0, w: 400.0, h: 200.0 },
            angle: Default::default(),
            primary,
            scale: 1.0,
        };
        let mut s = Settings::new();
        s.mons = vec![mon("main", 0, true), mon("side", 2000, false)];
        s.picked = 0;
        s.config = Config { widgets: [(WidgetKind::Clock, None)].into(), ..Default::default() };
        let ctx = egui::Context::default();
        // 600 points wide, so one point is 1/600 of the screen.
        let frame = |s: &mut Settings, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 600.0))),
                events,
                ..Default::default()
            };
            let mut corner = pos2(0.0, 0.0);
            let mut out = ctx.run_ui(input, |ui| {
                corner = ui.cursor().min;
                ui.set_max_width(600.0);
                s.arrange(ui);
            });
            out.textures_delta.clear();
            corner
        };
        let corner = frame(&mut s, vec![]);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        // The clock starts in the column: 24 from the right and the top.
        let wide = 600.0 / 2000.0;
        let grab = corner + vec2(1800.0, 60.0) * wide;
        frame(&mut s, vec![egui::Event::PointerMoved(grab)]);
        frame(&mut s, vec![button(grab, true)]);
        assert!(s.config.places.is_empty(), "a click alone moves nothing");
        for i in 1..=20 {
            frame(&mut s, vec![egui::Event::PointerMoved(grab + vec2(-12.0, 5.0) * i as f32)]);
        }
        let to = grab + vec2(-240.0, 100.0);
        frame(&mut s, vec![button(to, false)]);
        let p = s.config.places[&WidgetKind::Clock].clone();
        assert_eq!((p.monitor.as_str(), p.assigned.as_deref()), ("main", Some("main")));
        assert!((p.x - (1676.0 / 2000.0 - 240.0 / 600.0)).abs() < 0.01, "{p:?}");
        assert!((p.y - (24.0 / 1000.0 + 100.0 / 300.0)).abs() < 0.01, "{p:?}");
        assert_eq!(place::widgets(&s.config, &s.mons, |kind, m| place::full_size(&s.config, kind, m))[0].2.x, (p.x * 2000.0) as i32);
    }

    #[test]
    fn the_fonts_windows_has_include_the_usual_ones() {
        let fonts = system::fonts();
        for name in ["Arial", "Consolas", "Georgia", "Segoe UI"] {
            assert!(fonts.iter().any(|f| f == name), "{name} isn't in {fonts:?}");
        }
        assert!(!fonts.iter().any(|f| f == "Wingdings"));
        let missing: Vec<_> = styles().into_iter().filter_map(|(_, s)| s.font).filter(|f| !fonts.contains(f)).collect();
        println!("styles left out on this PC: {missing:?}");
    }
}
