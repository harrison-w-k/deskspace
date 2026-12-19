//! The popup window. A separate program, so closing it frees everything it used.

#![windows_subsystem = "windows"]

mod system;
mod workshop;

use deskspace_core::{
    Config, MAIN_CLASS, Monitor, Rect, WM_RELOAD, Wallpaper, WidgetKind,
    config::{City, EFFECTS, Follow, PHONE_PORT},
    http, layout, monitor, placed_monitors, secret, startup,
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
        let (found, finding) = channel();
        std::thread::spawn(move || found.send(workshop::installed()));
        Self {
            workshop: vec![],
            finding,
            tab: Tab::Screens,
            mons: placed_monitors(&config),
            saved: config.clone(),
            changed_at: None,
            error: None,
            picked: 0,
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
        if ui
            .button("Start over")
            .on_hover_text("Uses Little Big Mouse's saved layout for these screens, or a guess from Windows")
            .clicked()
        {
            self.config.layouts.remove(&monitor::set_key(&self.mons));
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

    fn widgets(&mut self, ui: &mut Ui) {
        heading(ui, "Widgets", "Drag a widget on the desktop to move it. Choosing a screen here puts it back in the column.");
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
                    egui::ComboBox::from_id_salt(kind.label()).selected_text(name_of(at)).width(190.0).show_ui(
                        ui,
                        |ui| {
                            ui.selectable_value(at, None, "Main screen");
                            for m in &self.mons {
                                ui.selectable_value(at, Some(m.key.clone()), &m.name);
                            }
                        },
                    );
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
                self.picked = 0;
            }
        }
        ui.ctx().request_repaint_after(Duration::from_secs(2));

        Panel::top("tabs").show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (tab, name) in [(Tab::Screens, "Screens"), (Tab::Wallpaper, "Wallpaper"), (Tab::Widgets, "Widgets")] {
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
}
