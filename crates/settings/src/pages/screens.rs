use crate::{Settings, arrows, snap, ui};
use deskspace_core::{Rect, layout, monitor, placed_monitors};
use eframe::egui::{self, Align2, Color32, DragValue, FontId, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};

impl Settings {
    fn keep_layout(&mut self) {
        let places = self.mons.iter().map(|m| (m.key.clone(), m.mm)).collect();
        self.config.layouts.insert(monitor::set_key(&self.mons), places);
    }

    pub fn screens(&mut self, ui: &mut Ui) {
        ui::header(ui, "Screens", "Drag the screens to match where they really are on your desk. Sizes are true to scale.");
        let mut moved = ui::card(ui, "", "", |ui| {
            let moved = self.desk(ui);
            self.snapping(ui);
            moved
        });
        let name = self.mons[self.picked].name.clone();
        let number = |ui: &mut Ui, name: &str, value: &mut f64, range: std::ops::RangeInclusive<f64>, speed: f64, unit: &str| {
            let field = DragValue::new(value).range(range).speed(speed).max_decimals(1).suffix(unit);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let label = ui::quiet(ui, name);
                ui.add_sized(vec2(96.0, 32.0), field).labelled_by(label.id).changed()
            })
            .inner
        };
        ui::card(ui, &name, "", |ui| {
            let m = &mut self.mons[self.picked];
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                moved |= number(ui, "Across", &mut m.mm.x, -5000.0..=5000.0, 0.5, " mm");
                moved |= number(ui, "Down", &mut m.mm.y, -5000.0..=5000.0, 0.5, " mm");
                moved |= number(ui, "Width", &mut m.mm.w, 50.0..=3000.0, 0.5, " mm");
                moved |= number(ui, "Height", &mut m.mm.h, 50.0..=3000.0, 0.5, " mm");
            });
            ui::line(ui);
            let mut turned = false;
            for (label, help, value, most) in [
                ("Turned", "Above 0, its right edge is nearer to you. Below 0, its left edge is", &mut m.angle.turn, 60.0),
                ("Tilted back", "Above 0, its top leans away from you, like a laptop's", &mut m.angle.tilt, 60.0),
                ("Leaning", "Above 0, it is turned clockwise on the wall", &mut m.angle.lean, 90.0),
            ] {
                turned |= ui::row(ui, label, help, |ui| ui::slide(ui, value, -most..=most, 0.5, "°")).changed();
            }
            if turned {
                self.config.angles.insert(m.key.clone(), m.angle);
            }
            ui::quiet(
                ui,
                "Angles make the wallpaper line up for someone about 60 cm in front of the middle of all screens. The \
                 outline is what an angled screen shows from there.",
            );
        });
        if moved {
            self.keep_layout();
        }
        ui::card(ui, "", "", |ui| {
            let help = if self.mons.len() < 2 {
                "Only one screen is connected, so there is nothing to cross right now"
            } else {
                "The cursor crosses where the screens really are. Ctrl+Alt+Shift+M turns this off and on"
            };
            ui::row(ui, "Line up the cursor", help, |ui| ui::toggle(ui, &mut self.config.cursor, "Line up the cursor"));
            let help = "Uses Little Big Mouse's saved layout for these screens, or a guess from Windows";
            if ui::row(ui, "Places and angles", help, |ui| ui::button(ui, "\u{E7A7}", "Start over").clicked()) {
                self.config.layouts.remove(&monitor::set_key(&self.mons));
                for m in &self.mons {
                    self.config.angles.remove(&m.key);
                }
                self.mons = placed_monitors(&self.config);
            }
        });
    }

    /// The switch on both pages where things are dragged.
    pub fn snapping(&mut self, ui: &mut Ui) {
        let help = "Screens and widgets line up with each other while you drag them. The arrow keys always move freely";
        ui::row(ui, "Snap into place", help, |ui| ui::toggle(ui, &mut self.config.snap, "Snap into place"));
    }

    /// The desk seen from the front. Returns whether a screen was moved.
    fn desk(&mut self, ui: &mut Ui) -> bool {
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 300.0), Sense::hover());
        let paint = ui.painter_at(area);
        // The view holds still during a drag, or the screen would run from the pointer.
        let view_id = ui.scope_id().with("view");
        let dragging = ui.input(|i| i.pointer.any_down());
        let fresh = layout::bounds(self.mons.iter().map(|m| m.mm));
        let all = if dragging { ui.data(|d| d.get_temp::<[f64; 4]>(view_id)) } else { None }
            .map_or(fresh, |[x, y, w, h]| Rect { x, y, w, h });
        ui.data_mut(|d| d.insert_temp(view_id, [all.x, all.y, all.w, all.h]));
        let scale = ((area.width() - 40.0) as f64 / all.w).min((area.height() - 24.0) as f64 / all.h) as f32;
        let middle = pos2((all.x + all.w / 2.0) as f32, (all.y + all.h / 2.0) as f32);
        let mut moved = false;
        let mut on = [None, None];
        for i in 0..self.mons.len() {
            let m = &self.mons[i];
            let corner = area.center() + (pos2(m.mm.x as f32, m.mm.y as f32) - middle) * scale;
            let rect = egui::Rect::from_min_size(corner, vec2(m.mm.w as f32, m.mm.h as f32) * scale);
            let r = ui.interact(rect, ui.scope_id().with(("screen", i)), Sense::click_and_drag());
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &m.name));
            if r.clicked() || r.drag_started() {
                self.picked = i;
            }
            let picked = self.picked == i;
            let accent = ui::accent(ui);
            let fill = if picked { accent.lerp_to_gamma(ui::CARD, 0.72) } else { Color32::from_rgb(40, 45, 58) };
            let edge = if picked || r.hovered() || r.has_focus() { accent } else { Color32::from_rgb(82, 90, 110) };
            paint.rect(rect, 6.0, fill, Stroke::new(1.5, edge), StrokeKind::Inside);
            let text = |dy: f32, text: String, font: FontId, color| {
                let at = rect.center() + vec2(0.0, dy);
                paint.with_clip_rect(rect).text(at, Align2::CENTER_CENTER, text, font, color)
            };
            text(-9.0, m.name.clone(), ui::strong(14.0), Color32::WHITE);
            text(10.0, format!("{} × {}", m.px.w, m.px.h), FontId::proportional(12.0), ui::QUIET);
            if m.angle != Default::default() {
                let seen = layout::canvas(&self.mons);
                let eye = [seen.x + seen.w / 2.0, seen.y + seen.h / 2.0, layout::DISTANCE];
                let glass = layout::glass(m.mm, m.angle, eye);
                let outline = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|p| {
                    let [x, y] = layout::through(&glass, p);
                    rect.min + vec2(x as f32 * rect.width(), y as f32 * rect.height())
                });
                paint.add(egui::Shape::closed_line(outline.to_vec(), Stroke::new(1.5, accent)));
            }

            if r.drag_started() {
                self.held = Some(snap::Held::new(self.mons[i].mm));
            }
            if r.dragged() && let Some(held) = &mut self.held {
                let by = r.drag_delta() / scale;
                let mut at = held.drag(by.x as f64, by.y as f64);
                if self.config.snap {
                    let mut lines = snap::Lines::default();
                    for (_, o) in self.mons.iter().enumerate().filter(|(j, _)| *j != i) {
                        snap::along(&mut lines, &o.mm);
                        snap::beside(&mut lines, &o.mm, 0.0);
                    }
                    (at, on) = held.snap(at, &lines, (snap::NEAR / scale) as f64);
                }
                moved |= self.mons[i].mm != at;
                self.mons[i].mm = at;
            } else if r.has_focus() {
                let by = arrows(ui); // 1 mm at a time
                self.mons[i].mm.x += by.x as f64;
                self.mons[i].mm.y += by.y as f64;
                moved |= by != Vec2::ZERO;
            }
        }
        let spot = |v: f64, middle: f32, center: f32| center + (v as f32 - middle) * scale;
        let [x, y] = on;
        snap::draw(
            &paint,
            x.map(|x| spot(x, middle.x, area.center().x)),
            y.map(|y| spot(y, middle.y, area.center().y)),
            ui::accent(ui),
        );
        moved
    }
}
