use crate::{Settings, Tab, arrows, dress, find, snap, ui};
use deskspace_core::{
    Rect as Mm, WidgetKind,
    config::{Countdown, Face, Habit, PHONE_PORT, Position, Ai, Vital, WorldClock},
    place, secret,
};
use eframe::egui::{
    self, Align, Align2, Color32, DragValue, FontId, Frame, Layout, Margin, Rect, Role, Sense, Stroke, StrokeKind, TextEdit,
    Ui, UiBuilder, WidgetInfo, vec2,
};

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
];

/// Offered without searching.
const CITIES: [(&str, &str); 12] = [
    ("Los Angeles", "America/Los_Angeles"),
    ("New York", "America/New_York"),
    ("São Paulo", "America/Sao_Paulo"),
    ("London", "Europe/London"),
    ("Paris", "Europe/Paris"),
    ("Cairo", "Africa/Cairo"),
    ("Dubai", "Asia/Dubai"),
    ("Delhi", "Asia/Kolkata"),
    ("Singapore", "Asia/Singapore"),
    ("Seoul", "Asia/Seoul"),
    ("Tokyo", "Asia/Tokyo"),
    ("Sydney", "Australia/Sydney"),
];

fn icon(kind: WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Clock => "\u{E823}",
        WidgetKind::Date => "\u{E8BF}",
        WidgetKind::Media => "\u{E8D6}",
        WidgetKind::Visualizer => "\u{E9E9}",
        WidgetKind::Weather => "\u{E706}",
        WidgetKind::Ai => "\u{E9D2}",
        WidgetKind::Vitals => "\u{E950}",
        WidgetKind::Phone => "\u{E8EA}",
        WidgetKind::Health => "\u{E95E}",
        WidgetKind::Calendar => "\u{E787}",
        WidgetKind::Month => "\u{E8C0}",
        WidgetKind::Note => "\u{E70B}",
        WidgetKind::Countdown => "\u{E916}",
        WidgetKind::World => "\u{E774}",
        WidgetKind::Progress => "\u{E9D9}",
        WidgetKind::Habits => "\u{E73A}",
        WidgetKind::Goodnight => "\u{E708}",
    }
}

impl Settings {
    pub fn pick_screen(&mut self, ui: &mut Ui) {
        let options: Vec<(usize, &str)> = self.mons.iter().enumerate().map(|(i, m)| (i, m.name.as_str())).collect();
        ui::choose(ui, &mut self.picked, &options);
    }

    pub fn widgets(&mut self, ui: &mut Ui) {
        ui::header(ui, "Widgets", "Drag them to where they belong, or click one and nudge it with the arrow keys (Shift for larger steps).");
        self.history(ui);
        if self.mons.len() > 1 {
            self.pick_screen(ui);
            ui.add_space(4.0);
        }
        self.arrange(ui);
        if self.mons.len() > 1 {
            self.clipboard(ui);
        }
        ui.add_space(14.0);
        self.selection(ui);
        ui.add_space(14.0);
        ui::card(ui, "", "", |ui| {
            let help = if self.loose { "Drag them there now; Ctrl or Shift-click picks several to drag together. Press Done to lock them again" } else { "Lets you drag them there until you press Done" };
            ui::row(ui, "Move them on the desktop", help, |ui| {
                if self.loose && ui::main_button(ui, "Done").clicked() {
                    self.set_loose(false);
                } else if !self.loose && ui::button(ui, "\u{E7C2}", "Unlock").clicked() {
                    self.set_loose(true);
                }
            });
            self.snapping(ui);
            let help = "Clock, date, how much of the month and year is done, habits, note, month and calendar, laid out on this screen";
            ui::row(ui, "Productivity dashboard", help, |ui| {
                if let Some(before) = self.before_dashboard.clone() {
                    if ui::button(ui, "\u{E7A7}", "Put back how it was").clicked() {
                        let c = &mut self.config;
                        (c.widgets, c.places, c.sizes, c.habits) = (before.widgets, before.places, before.sizes, before.habits);
                        self.before_dashboard = None;
                    }
                } else if ui::button(ui, "\u{E80A}", "Set it up").clicked() {
                    self.before_dashboard = Some(self.config.clone());
                    let m = self.mons[self.picked].clone();
                    place::dashboard(&mut self.config, &m);
                }
            });
        });
        ui::card(ui, "Shown on the desktop", "", |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let help = "Stay above other windows, so they show over a YouTube video. They take clicks there too.";
            ui::row(ui, "In front of other windows", help, |ui| ui::toggle(ui, &mut self.config.in_front, "In front of other windows"));
            for kind in WidgetKind::ALL {
                ui.push_id(kind.label(), |ui| self.widget(ui, kind));
            }
        });
    }

    /// The picked screen with its widgets, to drag them where they belong.
    fn arrange(&mut self, ui: &mut Ui) {
        let m = self.mons[self.picked].clone();
        // Low enough that the list below shows there is more.
        let high = (ui.ctx().content_rect().height() * 0.46).clamp(240.0, 560.0);
        let most = vec2(ui.available_width(), high);
        let k = (most.x / m.px.w as f32).min(most.y / m.px.h as f32);
        let size = vec2(m.px.w as f32, m.px.h as f32) * k;
        let (whole, _) = ui.allocate_exact_size(vec2(most.x, size.y), Sense::hover());
        let area = Rect::from_center_size(whole.center(), size);
        self.backdrop(ui, area, 8);
        let paint = ui.painter_at(area);
        paint.rect_stroke(area, 8.0, Stroke::new(1.0, Color32::from_white_alpha(28)), StrokeKind::Inside);
        let mut here: Vec<_> = place::widgets(&self.config, &self.mons, |kind, m| place::full_size(&self.config, kind, m))
            .into_iter()
            .filter(|(_, on, _)| *on == self.picked)
            .map(|(kind, _, at)| {
                // In pixels from the corner of its screen.
                (kind, Mm { x: (at.x - m.px.x) as f64, y: (at.y - m.px.y) as f64, w: at.w as f64, h: at.h as f64 })
            })
            .collect();
        // It is much wider than the others, so it goes under them.
        here.sort_by_key(|(kind, _)| *kind != WidgetKind::Visualizer);
        let all = Mm { x: 0.0, y: 0.0, w: m.px.w as f64, h: m.px.h as f64 };
        let mut moved = None;
        let mut on = [None, None];
        let home = |kind| place::home(&self.config, &self.mons, kind);
        let homes: Vec<usize> = here.iter().map(|w| home(w.0)).collect();
        for (&(kind, px), &own) in here.iter().zip(&homes) {
            let rect = Rect::from_min_size(area.min + vec2(px.x as f32, px.y as f32) * k, vec2(px.w as f32, px.h as f32) * k);
            let r = ui.interact(rect, ui.scope_id().with(("widget", kind.label())), Sense::click_and_drag());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, kind.label()));
            let (w, h) = place::full_size(&self.config, kind, &m);
            let mut sample = self.sample(&self.config.look(kind), rect.width() / w, vec![(kind, [0.0, 0.0, w, h])]);
            sample.config.aligns.insert(kind, place::align(&self.config, kind, (px.x + px.w / 2.0) / all.w));
            self.paint_sample(ui, &format!("widget {}", kind.label()), rect, sample);
            let held = r.dragged() || r.hovered() || r.has_focus();
            let picked = self.selected.contains(&kind);
            let edge = if picked { Stroke::new(2.5, ui::accent(ui)) } else if held || self.open == Some(kind) { Stroke::new(1.5, ui::accent(ui)) } else { Stroke::new(1.0, Color32::from_white_alpha(22)) };
            paint.rect_stroke(rect, 5.0, edge, StrokeKind::Inside);
            if r.clicked() {
                // Ctrl or Shift adds to the picked widgets; a plain click opens just this one.
                if ui.input(|i| i.modifiers.ctrl || i.modifiers.shift) {
                    if !self.selected.remove(&kind) {
                        self.selected.insert(kind);
                    }
                } else {
                    self.open = Some(kind);
                    self.selected.clear();
                }
            }
            if r.hovered() && !r.dragged() {
                r.clone().on_hover_text(kind.label());
            }
            if r.drag_started() {
                self.held = Some(snap::Held::new(px));
            }
            let inside = |mut at: Mm| {
                at.x = at.x.clamp(0.0, (all.w - at.w).max(0.0));
                at.y = at.y.clamp(0.0, (all.h - at.h).max(0.0));
                at
            };
            let keys = arrows(ui, &r); // in pixels of that screen
            let at = if r.dragged() && let Some(held) = &mut self.held {
                let by = r.drag_delta() / k;
                let mut at = inside(held.drag(by.x as f64, by.y as f64));
                if self.config.snap {
                    let others = here.iter().filter(|o| o.0 != kind).map(|o| o.1);
                    let lines = snap::on_screen(&all, others, m.scale);
                    (at, on) = held.snap(at, &lines, (snap::NEAR / k) as f64);
                }
                inside(at)
            } else {
                inside(Mm { x: px.x + keys.x as f64, y: px.y + keys.y as f64, ..px })
            };
            if at == px {
                continue;
            }
            let (x, y) = (at.x / all.w, at.y / all.h);
            moved = Some((kind, own == self.picked, Position { assigned: Some(m.key.clone()), monitor: m.key.clone(), x, y }));
        }
        let [x, y] = on;
        snap::draw(&paint, x.map(|x| area.min.x + x as f32 * k), y.map(|y| area.min.y + y as f32 * k), ui::accent(ui));
        match moved {
            Some((kind, true, place)) => {
                self.config.widgets.insert(kind, place.assigned.clone());
                self.config.places.insert(kind, place);
            }
            Some((kind, false, place)) => drop(self.config.copies.entry(kind).or_default().insert(place.monitor, [place.x, place.y])),
            None => {}
        }
    }

    /// What Copy and Remove act on: the picked ones, or else the one that is open.
    fn chosen_widgets(&self) -> Vec<WidgetKind> {
        if self.selected.is_empty() { self.open.into_iter().collect() } else { self.selected.iter().copied().collect() }
    }

    /// Remembers these widgets and where they are on the screen shown, to paste on another.
    fn copy_widgets(&mut self, ctx: &egui::Context) {
        let m = &self.mons[self.picked];
        let chosen = self.chosen_widgets();
        let here: Vec<_> = place::widgets(&self.config, &self.mons, |kind, m| place::full_size(&self.config, kind, m))
            .into_iter()
            .filter(|w| w.1 == self.picked && chosen.contains(&w.0))
            .map(|(kind, _, at)| (kind, [(at.x - m.px.x) as f64 / m.px.w as f64, (at.y - m.px.y) as f64 / m.px.h as f64]))
            .collect();
        if here.is_empty() {
            return;
        }
        // Something on the clipboard is what makes Ctrl+V arrive.
        ctx.copy_text(here.iter().map(|w| w.0.label()).collect::<Vec<_>>().join(", "));
        self.clip = here;
    }

    /// Shows the copied widgets on this screen too.
    fn paste_widgets(&mut self) {
        let key = self.mons[self.picked].key.clone();
        for (kind, at) in self.clip.clone() {
            if self.config.widgets.contains_key(&kind) && place::home(&self.config, &self.mons, kind) != self.picked {
                self.config.copies.entry(kind).or_default().entry(key.clone()).or_insert(at);
            }
        }
    }

    fn remove_copies(&mut self) {
        let key = self.mons[self.picked].key.clone();
        for kind in self.chosen_widgets() {
            if let Some(spots) = self.config.copies.get_mut(&kind) {
                spots.remove(&key);
            }
        }
    }

    /// Copy, paste and remove, by button or key.
    fn clipboard(&mut self, ui: &mut Ui) {
        // A text box with the keyboard keeps its own.
        let (mut copy, mut paste, mut remove) = (false, false, false);
        if ui.memory(|m| m.focused().is_none()) {
            ui.input(|i| {
                copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
                paste = i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)));
                remove = i.key_pressed(egui::Key::Delete);
            });
        }
        let key = &self.mons[self.picked].key;
        let has_copy = self.chosen_widgets().iter().any(|k| self.config.copies.get(k).is_some_and(|s| s.contains_key(key)));
        let (any, ready) = (!self.chosen_widgets().is_empty(), !self.clip.is_empty());
        ui.horizontal(|ui| {
            copy |= ui.add_enabled_ui(any, |ui| ui::button(ui, "\u{E8C8}", "Copy").on_hover_text("Ctrl+C")).inner.clicked();
            paste |= ui.add_enabled_ui(ready, |ui| ui::button(ui, "\u{E77F}", "Paste here").on_hover_text("Ctrl+V")).inner.clicked();
            remove |= ui.add_enabled_ui(has_copy, |ui| ui::button(ui, "\u{E74D}", "Remove copy").on_hover_text("Delete")).inner.clicked();
        });
        ui::quiet(ui, "To show a widget on two screens: click it, Copy, choose the other screen above, Paste.");
        if copy {
            self.copy_widgets(ui.ctx());
        }
        if paste {
            self.paste_widgets();
        }
        if remove {
            self.remove_copies();
        }
    }

    fn history(&mut self, ui: &mut Ui) {
        let (can_undo, can_redo) = (!self.undo.is_empty(), !self.redo.is_empty());
        ui.horizontal(|ui| {
            if ui.add_enabled_ui(can_undo, |ui| ui::button(ui, "\u{E7A7}", "Undo").on_hover_text("Ctrl+Z")).inner.clicked() && self.undo_step() {
                self.save();
            }
            if ui.add_enabled_ui(can_redo, |ui| ui::button(ui, "\u{E7A6}", "Redo").on_hover_text("Ctrl+Y")).inner.clicked() && self.redo_step() {
                self.save();
            }
        });
    }

    /// The picked widgets, changed all at once: moved to another screen, sized, aligned, or turned on and off.
    fn selection(&mut self, ui: &mut Ui) {
        if self.selected.is_empty() {
            ui::quiet(ui, "Ctrl-click or Shift-click several widgets on the screen to change them all at once.");
            return;
        }
        let kinds: Vec<WidgetKind> = self.selected.iter().copied().collect();
        let title = format!("{} picked", kinds.len());
        ui::card(ui, &title, "Each change applies to every widget picked.", |ui| {
            ui.horizontal_wrapped(|ui| {
                for m in self.mons.clone() {
                    if ui::button(ui, "", &format!("Move to {}", m.name)).clicked() {
                        self.move_selected(&m.key);
                    }
                }
                if ui::button(ui, "", "Turn on").clicked() {
                    for kind in &kinds {
                        self.config.widgets.entry(*kind).or_insert(None);
                    }
                }
                if ui::button(ui, "", "Turn off").clicked() {
                    for kind in &kinds {
                        self.config.widgets.remove(kind);
                    }
                }
                if ui::button(ui, "", "Clear selection").clicked() {
                    self.selected.clear();
                }
            });
            // Shows the first one's value; a change sets them all to it.
            let mut size = kinds.iter().find_map(|k| self.config.sizes.get(k).copied()).unwrap_or(1.0);
            if ui::row(ui, "Size", "", |ui| ui::percent(ui, &mut size, 50.0..=250.0)).changed() {
                for kind in &kinds {
                    if size == 1.0 { self.config.sizes.remove(kind) } else { self.config.sizes.insert(*kind, size) };
                }
            }
            let mut align = kinds.iter().find_map(|k| self.config.aligns.get(k).copied()).unwrap_or_default();
            let options = [
                (deskspace_core::config::Align::Left, "Left"),
                (deskspace_core::config::Align::Center, "Center"),
                (deskspace_core::config::Align::Right, "Right"),
            ];
            if ui::row(ui, "Alignment", "", |ui| ui::choose(ui, &mut align, &options)) {
                for kind in &kinds {
                    self.config.aligns.insert(*kind, align);
                }
            }
        });
    }

    /// Moves the picked widgets to a screen, keeping where each one was on its screen.
    fn move_selected(&mut self, key: &str) {
        for kind in self.selected.clone() {
            self.config.widgets.insert(kind, Some(key.to_string()));
            if let Some(p) = self.config.places.get_mut(&kind) {
                (p.assigned, p.monitor) = (Some(key.to_string()), key.to_string());
            }
        }
    }

    /// One line of the list, and below it the options of the widget that is open.
    fn widget(&mut self, ui: &mut Ui, kind: WidgetKind) {
        let mut on = self.config.widgets.contains_key(&kind);
        let open = self.open == Some(kind);
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, open, format!("Options of {}", kind.label())));
        if r.clicked() {
            self.open = (!open).then_some(kind);
        }
        let over = ui.ctx().animate_bool_responsive(r.id, r.hovered() || r.has_focus() || open);
        let paint = ui.painter().clone();
        paint.rect_filled(rect.expand2(vec2(8.0, 0.0)), 8.0, Color32::from_white_alpha((7.0 * over) as u8));
        let color = if on { ui::TEXT } else { ui::QUIET };
        paint.text(rect.left_center() + vec2(12.0, 0.0), Align2::CENTER_CENTER, icon(kind), ui::icons(16.0), if on { ui::accent(ui) } else { ui::QUIET });
        paint.text(rect.left_center() + vec2(36.0, 0.0), Align2::LEFT_CENTER, kind.label(), FontId::proportional(14.0), color);
        let arrow = if open { "\u{E70E}" } else { "\u{E70D}" };
        paint.text(rect.right_center() - vec2(8.0, 0.0), Align2::CENTER_CENTER, arrow, ui::icons(11.0), ui::QUIET);
        if on && ui.available_width() > 420.0 {
            let at = &self.config.widgets[&kind];
            let shown = self.mons.iter().find(|m| at.as_ref().map_or(m.primary, |k| m.key == *k)).map_or("Not connected", |m| &m.name);
            paint.text(rect.right_center() - vec2(86.0, 0.0), Align2::RIGHT_CENTER, shown, FontId::proportional(13.0), ui::QUIET);
        }
        let switch = Rect::from_center_size(rect.right_center() - vec2(50.0, 0.0), vec2(42.0, 32.0));
        ui.scope_builder(UiBuilder::new().max_rect(switch), |ui| {
            if ui::toggle(ui, &mut on, kind.label()).changed() {
                if on {
                    self.config.widgets.insert(kind, None);
                    self.open = Some(kind);
                } else {
                    self.config.widgets.remove(&kind);
                }
            }
        });
        if open {
            Frame::new().inner_margin(Margin { left: 36, right: 0, top: 4, bottom: 14 }).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.add_enabled_ui(on, |ui| self.options(ui, kind));
            });
        }
    }

    fn options(&mut self, ui: &mut Ui, kind: WidgetKind) {
        match kind {
            WidgetKind::Clock => {
                ui::row(ui, "Face", "", |ui| {
                    let faces = [(Face::Digital, "Digital"), (Face::Stacked, "Stacked"), (Face::Analog, "Hands"), (Face::Words, "Words")];
                    ui::choose(ui, &mut self.config.face, &faces)
                });
                ui::row(ui, "Seconds", "", |ui| ui::toggle(ui, &mut self.config.clock_seconds, "Seconds"));
                if self.config.clock_seconds && self.config.face == Face::Digital {
                    ui::row(ui, "Size of the seconds", "", |ui| {
                        ui::choose(ui, &mut self.config.big_seconds, &[(false, "Small"), (true, "Same as the clock")])
                    });
                }
                ui::row(ui, "24-hour clock", "", |ui| ui::toggle(ui, &mut self.config.clock_24h, "24-hour clock"));
            }
            WidgetKind::Weather => {
                if let Some(found) = self.weather.show(ui, "Weather for") {
                    self.weather.text = found.city.name.clone();
                    self.config.city = Some(found.city);
                }
                ui::row(ui, "Degrees", "", |ui| ui::choose(ui, &mut self.config.fahrenheit, &[(true, "°F"), (false, "°C")]));
                ui::row(ui, "The next days too", "", |ui| ui::toggle(ui, &mut self.config.forecast, "The next days too"));
            }
            WidgetKind::Vitals => {
                ui.label("Rows");
                ui.horizontal_wrapped(|ui| {
                    for vital in Vital::ALL {
                        let on = self.config.vitals.contains(&vital);
                        if ui::chip(ui, &format!("{vital:?}"), on).clicked() {
                            if on { self.config.vitals.remove(&vital) } else { self.config.vitals.insert(vital) };
                        }
                    }
                });
            }
            WidgetKind::Ai => {
                ui.label("Show");
                ui.horizontal_wrapped(|ui| {
                    for plan in Ai::ALL {
                        let on = self.config.ai.contains(&plan);
                        if ui::chip(ui, plan.label(), on).clicked() {
                            if on { self.config.ai.remove(&plan) } else { self.config.ai.insert(plan) };
                        }
                    }
                });
                ui::quiet(ui, "Your plans' limits and when they reset. Claude needs Claude Code, Gemini the Antigravity CLI (agy) and ChatGPT the Codex CLI, each installed and signed in.");
            }
            WidgetKind::Phone => self.phone(ui, false),
            WidgetKind::Health => self.phone(ui, true),
            WidgetKind::Calendar => self.calendar(ui),
            WidgetKind::Note => {
                let text = TextEdit::multiline(&mut self.config.note).hint_text("Something to remember").desired_rows(4);
                ui.name_inputs("Note", |ui| ui.add(text.desired_width(f32::INFINITY).margin(Margin::symmetric(10, 8))));
            }
            WidgetKind::Countdown => self.countdown(ui),
            WidgetKind::World => self.world(ui),
            WidgetKind::Habits => self.habits(ui),
            WidgetKind::Progress => {
                ui::quiet(ui, "Shows how much of this month and this year is done, and the days left.");
            }
            WidgetKind::Visualizer => {
                if ui::button(ui, "\u{E9E9}", "Its shape and size").clicked() {
                    self.tab = Tab::Sound;
                }
            }
            WidgetKind::Goodnight => {
                ui::quiet(ui, "Turns every wallpaper pure black and hides the widgets. Ctrl+Alt+G does the same.");
            }
            WidgetKind::Date | WidgetKind::Media | WidgetKind::Month => {}
        }
        let Some(at) = self.config.widgets.get(&kind).cloned() else { return };
        if self.mons.len() > 1 || at.is_some() {
            let help = "Another screen puts it into a column on the right there";
            if let Some(new) = ui::row(ui, "Screen", help, |ui| self.pick_monitor(ui, "screen", at)) {
                self.picked = self.mons.iter().position(|m| new.as_ref().map_or(m.primary, |k| m.key == *k)).unwrap_or(0);
                self.config.widgets.insert(kind, new);
            }
        }
        if kind != WidgetKind::Visualizer {
            let mut size = self.config.sizes.get(&kind).copied().unwrap_or(1.0);
            if ui::row(ui, "Size", "", |ui| ui::percent(ui, &mut size, 50.0..=250.0)).changed() {
                if size == 1.0 { self.config.sizes.remove(&kind) } else { self.config.sizes.insert(kind, size) };
            }
        }
        self.own_look(ui, kind);
        if place::chosen(&self.config, kind).is_some() && ui::button(ui, "\u{E7A7}", "Back to its usual place").clicked() {
            self.config.places.remove(&kind);
        }
    }

    /// How this one looks, as far as it differs from the Style page.
    fn own_look(&mut self, ui: &mut Ui, kind: WidgetKind) {
        let before = self.config.look(kind);
        let mut s = before.clone();
        let (sound, button) = (kind == WidgetKind::Visualizer, kind == WidgetKind::Goodnight);
        if !(sound || button || kind == WidgetKind::Clock && self.config.face == Face::Analog) {
            let mut way = self.config.aligns.get(&kind).copied();
            dress::align(ui, &mut way);
            match way {
                Some(way) => self.config.aligns.insert(kind, way),
                None => self.config.aligns.remove(&kind),
            };
        }
        let open = self.dressing == Some(kind);
        ui.horizontal(|ui| {
            let text = if open { "Hide its look" } else { "Its own font, colors and border" };
            if ui::button(ui, "\u{E790}", text).clicked() {
                self.dressing = (!open).then_some(kind);
            }
            if self.config.looks.contains_key(&kind) && ui::button(ui, "\u{E7A7}", "Same as the others").clicked() {
                s = self.config.style.clone();
            }
        });
        if open {
            ui.push_id("look", |ui| {
                ui::quiet(ui, "What you change here is only for this widget. The rest follows the Style page.");
                match kind {
                    WidgetKind::Visualizer => dress::tone(ui, &mut s),
                    WidgetKind::Goodnight => dress::ink(ui, &mut s),
                    _ => {
                        self.text_rows(ui, &mut s);
                        ui::line(ui);
                        dress::tone(ui, &mut s);
                    }
                }
                dress::shadow(ui, &mut s);
                if !sound {
                    ui::line(ui);
                    dress::card(ui, &mut s);
                    dress::border(ui, &mut s);
                }
                dress::opacity(ui, &mut s);
            });
        }
        if s != before {
            self.config.set_look(kind, &s);
        }
    }

    fn countdown(&mut self, ui: &mut Ui) {
        let (year, month, day) = crate::system::today();
        let now = [year as i64, month as i64, day as i64];
        let mut name = self.config.countdown.as_ref().map(|c| c.name.clone()).unwrap_or_default();
        let before = self.config.countdown.as_ref().and_then(|c| find::read_date(&c.date)).unwrap_or(now);
        let [mut y, mut m, mut d] = before;
        let typed = ui::row(ui, "Counting down to", "", |ui| ui.add(ui::field(&mut name, "A trip, a birthday...", 240.0)).changed());
        ui::row(ui, "On", "", |ui| {
            let days = DragValue::new(&mut d).range(1..=find::days_in(y, m)).speed(0.1);
            ui.name_inputs("Day", |ui| ui.add_sized(vec2(48.0, 32.0), days));
            ui::pick(ui, "month", MONTHS[(m - 1) as usize], 124.0, |ui| {
                for (i, name) in MONTHS.into_iter().enumerate() {
                    ui.selectable_value(&mut m, i as i64 + 1, name);
                }
            });
            let years = DragValue::new(&mut y).range(now[0]..=now[0] + 100).speed(0.05).custom_formatter(|y, _| format!("{y:.0}"));
            // Or a day in a year gone by would move to this year just by looking at it.
            let years = years.clamp_existing_to_range(false);
            ui.name_inputs("Year", |ui| ui.add_sized(vec2(64.0, 32.0), years));
        });
        if typed || [y, m, d] != before {
            self.config.countdown = Some(Countdown { name, date: find::write_date([y, m, d]) });
        }
        if let Some(c) = &self.config.countdown {
            let text = match find::days_until(&c.date) {
                None => "That isn't a date".into(),
                Some(0) => "That is today.".into(),
                Some(1) => "1 day to go.".into(),
                Some(n @ 2..) => format!("{n} days to go."),
                Some(_) => "That day is past.".into(),
            };
            ui::quiet(ui, text);
        } else {
            ui::quiet(ui, "Choose a day to start counting.");
        }
    }

    fn habits(&mut self, ui: &mut Ui) {
        ui::quiet(ui, "Click a habit on the desktop to tick it for today, or a square first to tick an earlier day.");
        let mut gone = None;
        for (i, habit) in self.config.habits.iter_mut().enumerate() {
            ui.push_id(habit.id, |ui| {
                ui.horizontal(|ui| {
                    ui.name_inputs("Habit", |ui| ui.add(ui::field(&mut habit.name, "Name", 220.0)));
                    if ui::icon_button(ui, "\u{E74D}", &format!("Remove {}", habit.name)).clicked() {
                        gone = Some(i);
                    }
                });
            });
        }
        if let Some(i) = gone {
            self.config.habits.remove(i);
        }
        if self.config.habits.len() < 8 && ui::button(ui, "\u{E710}", "Add a habit").clicked() {
            let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
            self.config.habits.push(Habit { id, name: String::new() });
        }
    }

    fn world(&mut self, ui: &mut Ui) {
        let mut gone = None;
        for (i, clock) in self.config.world.iter_mut().enumerate() {
            let zone = clock.zone.replace('_', " ");
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.name_inputs("Name", |ui| ui.add(ui::field(&mut clock.name, "Name", 170.0)));
                    ui::quiet(ui, zone);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui::icon_button(ui, "\u{E74D}", &format!("Remove {}", clock.name)).clicked() {
                            gone = Some(i);
                        }
                    });
                });
            });
        }
        if let Some(i) = gone {
            self.config.world.remove(i);
        }
        if self.config.world.len() >= 6 {
            ui::quiet(ui, "Six fit. Remove one to add another.");
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (name, zone) in CITIES {
                if !self.config.world.iter().any(|w| w.zone == zone) && ui::chip(ui, name, false).clicked() {
                    self.config.world.push(WorldClock { name: name.into(), zone: zone.into() });
                }
            }
        });
        if let Some(found) = self.world.show(ui, "Somewhere else")
            && let Some(zone) = found.zone
        {
            self.config.world.push(WorldClock { name: found.city.name, zone });
            self.world.text.clear();
        }
    }

    fn calendar(&mut self, ui: &mut Ui) {
        let saved = self.config.calendar.is_some();
        ui::row(ui, "Its secret address", "", |ui| {
            let hint = if saved { "Saved. Paste another to replace it" } else { "https://..." };
            ui.add(ui::field(&mut self.calendar_text, hint, 250.0).password(true));
            let text = self.calendar_text.trim().replacen("webcal://", "https://", 1);
            if ui.add_enabled_ui(!text.is_empty(), |ui| ui::button(ui, "", "Save").clicked()).inner {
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
            if saved && ui::button(ui, "", "Remove").clicked() {
                self.config.calendar = None;
            }
        });
        if let Some(note) = &self.calendar_note {
            ui::warn(ui, note);
        }
        ui::quiet(
            ui,
            "In Google Calendar: Settings, your calendar, Integrate calendar, \"Secret address in iCal format\". \
             ShadowDesk's Apps Script address works too. It is stored encrypted on this PC and never shown.",
        );
    }

    /// The battery and health widgets share the phone's key and addresses.
    fn phone(&mut self, ui: &mut Ui, health: bool) {
        let account = self.account.me.as_ref().map(|me| me.phone.clone());
        if self.config.phone.is_none() && account.is_none() {
            ui::quiet(
                ui,
                if health {
                    "Your iPhone sends last night's sleep, today's steps, resting heart rate and HRV from Apple Health \
                     over your Wi-Fi, with a Shortcut you make once. Bevel's own scores stay inside Bevel."
                } else {
                    "Your iPhone tells DeskSpace its battery level over your Wi-Fi, with a Shortcut you make once."
                },
            );
            if ui::main_button(ui, "Set it up").clicked() {
                self.config.phone = secret::new_key();
            }
            ui::quiet(ui, "Or sign in under General, and it works from any network.");
            return;
        }
        let end = if health { "health?sleep=&steps=&rest=&hrv=" } else { "" };
        let mut addresses: Vec<(&str, String)> = account.map(|a| ("From any network", format!("{a}/{end}"))).into_iter().collect();
        let mut anywhere = !addresses.is_empty();
        if let Some(key) = &self.config.phone {
            let name = std::env::var("COMPUTERNAME").unwrap_or_default().to_lowercase() + ".local";
            let (tailscale, network) = crate::system::addresses();
            anywhere |= tailscale.is_some();
            for (label, host) in [("Over Tailscale", tailscale), ("Same Wi-Fi", Some(name)), ("Same Wi-Fi, by number", network)] {
                let Some(host) = host else { continue };
                addresses.push((label, format!("http://{host}:{PHONE_PORT}/{key}/{end}")));
            }
        }
        self.phone_route = self.phone_route.min(addresses.len().saturating_sub(1));
        let routes: Vec<(usize, &str)> = addresses.iter().enumerate().map(|(i, a)| (i, a.0)).collect();
        if routes.len() > 1 {
            ui::choose(ui, &mut self.phone_route, &routes);
        }
        if let Some((_, address)) = addresses.get(self.phone_route) {
            ui::quiet(ui, "Scan with the iPhone's camera, then copy the address from Safari into your Shortcut.");
            ui::qr(ui, address);
            if ui::button(ui, "\u{E8C8}", "Copy address").clicked() {
                ui.ctx().copy_text(address.clone());
            }
        }
        if health {
            ui::quiet(
                ui,
                "On the iPhone: Shortcuts, Automation, +, Time of Day (the morning, say), with Run Immediately; add \
                 another for App, Bevel, Is Closed if you like. Actions, one Find Health Samples for each number:",
            );
            for step in [
                "Sleep: Type Sleep Analysis, Value is Asleep, Start Date in the last 1 day. Then Get Details of Health \
                 Samples, Duration, and Calculate Statistics, Sum.",
                "Steps: Type Steps, Start Date is today. Then Calculate Statistics, Sum.",
                "Resting heart rate and HRV: Type Resting Heart Rate, or Heart Rate Variability, sorted by Start Date, \
                 latest first, Limit 1.",
            ] {
                ui::quiet(ui, &format!("•  {step}"));
            }
            ui::quiet(
                ui,
                "Last, Get Contents of URL with one of these addresses, each result right after its = sign. Leave out \
                 any you don't want. Windows may ask whether DeskSpace can use the network: allow it.",
            );
        } else {
            ui::quiet(
                ui,
                "On the iPhone: Shortcuts, Automation, +, then Charger or Battery Level, with Run Immediately. Add the \
                 actions Get Battery Level and Get Contents of URL. The URL is one of these addresses with the \
                 Battery Level variable right after the last slash. Windows may ask whether DeskSpace can use the \
                 network: allow it.",
            );
        }
        ui::quiet(
            ui,
            if anywhere {
                "With Tailscale on the iPhone too, its address works from anywhere and never changes. Campus and \
                 guest Wi-Fi often stop devices from reaching each other, so the other two may fail there."
            } else {
                "Campus and guest Wi-Fi often stop devices from reaching each other."
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskspace_core::{Config, Monitor};
    use eframe::egui::pos2;

    #[test]
    fn dragging_a_widget_places_it_on_that_screen() {
        let mon = |key: &str, x, primary| Monitor {
            key: key.into(),
            name: key.into(),
            path: String::new(),
            px: deskspace_core::Px { x, y: 0, w: 2000, h: 1000 },
            mm: Mm { x: 0.0, y: 0.0, w: 400.0, h: 200.0 },
            angle: Default::default(),
            primary,
            scale: 1.0,
        };
        let ctx = egui::Context::default();
        ctx.set_fonts(ui::fonts());
        let config = Config { snap: false, widgets: [(WidgetKind::Clock, None)].into(), ..Default::default() };
        let mut s = Settings::new(&ctx, config, [86, 204, 164]);
        s.mons = vec![mon("main", 0, true), mon("side", 2000, false)];
        s.picked = 0;
        // 600 points wide, so one point is 1/600 of the screen.
        let frame = |s: &mut Settings, events| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 800.0))),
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
        let at = place::widgets(&s.config, &s.mons, |kind, m| place::full_size(&s.config, kind, m));
        assert_eq!(at[0].2.x, (p.x * 2000.0).round() as i32);
        // It has the focus now, so the arrow keys move it: a pixel each, or ten with Shift.
        let key = |key, modifiers| {
            vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]
        };
        let x = |s: &Settings| place::widgets(&s.config, &s.mons, |kind, m| place::full_size(&s.config, kind, m))[0].2.x;
        frame(&mut s, vec![]);
        for i in 1..=3 {
            frame(&mut s, key(egui::Key::ArrowRight, Default::default()));
            assert_eq!(x(&s), at[0].2.x + i);
        }
        for _ in 0..3 {
            frame(&mut s, key(egui::Key::ArrowLeft, Default::default()));
        }
        assert_eq!(x(&s), at[0].2.x);
        // With snapping, 4 points short of the margin is close enough. Down, it stays as high as it was.
        s.config.snap = true;
        let left = to - vec2((at[0].2.x - 24) as f32 * wide - 4.0, 0.0);
        frame(&mut s, vec![egui::Event::PointerMoved(to)]);
        frame(&mut s, vec![button(to, true)]);
        for i in 1..=20 {
            frame(&mut s, vec![egui::Event::PointerMoved(to + (left - to) * (i as f32 / 20.0))]);
        }
        frame(&mut s, vec![button(left, false)]);
        let now = place::widgets(&s.config, &s.mons, |kind, m| place::full_size(&s.config, kind, m));
        assert_eq!((now[0].2.x, now[0].2.y), (24, at[0].2.y));
    }

    #[test]
    fn moving_several_keeps_where_each_was() {
        use deskspace_core::config::{Config, Position};
        let mut c = Config::default();
        c.places.insert(WidgetKind::Note, Position { assigned: Some("a".into()), monitor: "a".into(), x: 0.25, y: 0.5 });
        let mut s = Settings::new(&eframe::egui::Context::default(), c, [86, 204, 164]);
        s.selected = [WidgetKind::Note, WidgetKind::Date].into();
        s.move_selected("b");
        let note = &s.config.places[&WidgetKind::Note];
        assert_eq!((note.monitor.as_str(), note.x, note.y), ("b", 0.25, 0.5));
        assert_eq!(s.config.widgets[&WidgetKind::Date].as_deref(), Some("b"));
        assert!(!s.config.places.contains_key(&WidgetKind::Date));
    }
}
