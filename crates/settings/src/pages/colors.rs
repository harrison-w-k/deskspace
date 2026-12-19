use crate::{Settings, pictures::Art, ui};
use deskspace_core::{Wallpaper, config::{EffectLook, Look}};
use eframe::egui::{Align2, FontId, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};

impl Settings {
    pub fn colors(&mut self, ui: &mut Ui) {
        ui::header(ui, "Colors", "Make the wallpaper match from screen to screen. Your apps and the screens themselves don't change.");
        let ours = self.config.wallpaper != Wallpaper::Windows || self.config.rotation.on;
        if !ours {
            ui::warn(ui, "These need a wallpaper from the gallery. Windows' own is never changed.");
        }
        ui::card(ui, "", "", |ui| self.colored_screens(ui));
        let m = &self.mons[self.picked];
        let (key, name) = (m.key.clone(), m.name.clone());
        let before = self.config.colors.get(&key).copied().unwrap_or_default();
        let mut look = before;
        ui.add_enabled_ui(ours, |ui| {
            let groups: [(&str, &str, Vec<(&str, &mut f32, &str)>); 2] = [
                (&name, "The wallpaper follows when you let go of a slider. Start with the screen you like least.", vec![
                    ("Brightness", &mut look.brightness, "Darker or brighter"),
                    ("Contrast", &mut look.contrast, "Softer or harder"),
                    ("Saturation", &mut look.saturation, "Greyer or richer"),
                    ("Warmth", &mut look.warmth, "Bluer or more orange"),
                    ("Tint", &mut look.tint, "Greener or pinker"),
                ]),
                ("Red, green and blue", "Like the gains in a monitor's own menu.", vec![
                    ("Red", &mut look.red, ""),
                    ("Green", &mut look.green, ""),
                    ("Blue", &mut look.blue, ""),
                ]),
            ];
            for (title, help, sliders) in groups {
                ui::card(ui, title, help, |ui| {
                    for (name, value, help) in sliders {
                        // In hundredths, so it is easy to set the same on two screens.
                        ui::row(ui, name, help, |ui| {
                            let mut hundredths = (*value as f64 * 100.0).round();
                            if ui::slide(ui, &mut hundredths, -100.0..=100.0, 1.0, "").changed() {
                                *value = (hundredths / 100.0) as f32;
                            }
                        });
                    }
                });
            }
            ui.add_enabled_ui(look != Look::default(), |ui| {
                if ui::button(ui, "\u{E7A7}", "Reset this screen").clicked() {
                    look = Look::default();
                }
            });
        });
        if look != before {
            self.config.colors.insert(key, look);
        }
    }

    /// The wallpaper on every screen, with its colours, as a live preview. Click one to choose it.
    fn colored_screens(&mut self, ui: &mut Ui) {
        let all = deskspace_core::layout::bounds(self.mons.iter().map(|m| m.mm));
        let space = vec2(ui.available_width(), 220.0);
        let k = (space.x / all.w as f32).min(space.y / all.h as f32);
        let (area, _) = ui.allocate_exact_size(vec2(space.x, all.h as f32 * k), Sense::hover());
        let corner = area.center() - vec2(all.w as f32, all.h as f32) * k / 2.0;
        let w = self.config.wallpaper.clone();
        let look = if let Wallpaper::Effect { name } = &w { self.effect_look(name) } else { EffectLook::default() };
        for i in 0..self.mons.len() {
            let m = &self.mons[i];
            let (name, mm) = (m.name.clone(), m.mm);
            let matrix = self.config.colors.get(&m.key).copied().unwrap_or_default().matrix();
            let at = vec2((mm.x - all.x) as f32, (mm.y - all.y) as f32) * k;
            let rect = Rect::from_min_size(corner + at, vec2(mm.w as f32, mm.h as f32) * k).shrink(2.0);
            let r = ui.interact(rect, ui.scope_id().with(("screen", i)), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, self.picked == i, &name));
            if r.clicked() {
                self.picked = i;
            }
            let (art, colors) = self.wallpaper_art(&w, look);
            let texture = art.and_then(|(key, art)| {
                let tuned = || Art::Tuned(Box::new(art), matrix);
                let size = if mm.w > mm.h { [400, 240] } else { [180, 320] };
                self.pictures.get(ui.ctx(), &format!("tuned{i}"), &format!("{key}{matrix:?}"), size, tuned)
            });
            let colors = colors.map(|c| {
                let [r, g, b] = c.map(|c| c as f32 / 255.0);
                matrix.map(|m| ((m[0] * r + m[1] * g + m[2] * b + m[3]) * 255.0).clamp(0.0, 255.0) as u8)
            });
            ui::picture(ui.painter(), rect, 5, texture.as_ref(), colors);
            let edge = if self.picked == i {
                Stroke::new(2.5, ui::accent(ui))
            } else if r.hovered() || r.has_focus() {
                Stroke::new(1.5, ui::TEXT)
            } else {
                Stroke::new(1.0, eframe::egui::Color32::from_white_alpha(40))
            };
            ui.painter().rect_stroke(rect, 5.0, edge, StrokeKind::Inside);
            label(ui, rect, &name);
        }
    }
}

/// A screen's name, readable on any picture.
pub fn label(ui: &Ui, rect: Rect, name: &str) {
    let paint = ui.painter_at(rect);
    let galley = paint.layout_no_wrap(name.to_string(), FontId::proportional(12.5), ui::TEXT);
    let back = Align2::CENTER_BOTTOM.anchor_size(rect.center_bottom() - vec2(0.0, 8.0), galley.size() + vec2(14.0, 6.0));
    paint.rect_filled(back, 6.0, eframe::egui::Color32::from_black_alpha(150));
    paint.galley(back.min + vec2(7.0, 3.0), galley, ui::TEXT);
}
