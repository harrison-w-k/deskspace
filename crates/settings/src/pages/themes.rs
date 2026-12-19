use crate::{Settings, looks, ui};
use deskspace_core::{Wallpaper, WidgetKind, config::{EffectLook, Theme}};
use eframe::egui::{Rect, Sense, Ui, vec2};

impl Settings {
    /// Everything a theme keeps, as it is now.
    pub fn look(&self) -> Theme {
        let c = &self.config;
        let wallpaper = Some(c.wallpaper.clone());
        Theme { style: c.style.clone(), sound: c.sound, face: c.face, wallpaper, effects: c.effects.clone() }
    }

    fn wear(&mut self, theme: &Theme) {
        let c = &mut self.config;
        (c.style, c.sound, c.face) = (theme.style.clone(), theme.sound, theme.face);
        if let Some(w) = &theme.wallpaper {
            c.wallpaper = w.clone();
            // Or the wallpapers that take turns would hide it.
            c.rotation.on = false;
        }
        // Effects the theme says nothing about keep their options.
        c.effects.extend(theme.effects.clone());
        self.collect_mine();
    }

    fn wears(&self, theme: &Theme) -> bool {
        let c = &self.config;
        c.style == theme.style
            && c.sound == theme.sound
            && c.face == theme.face
            && theme.wallpaper.as_ref().is_none_or(|w| *w == c.wallpaper && !c.rotation.on)
            && theme.effects.iter().all(|(name, look)| self.effect_look(name) == *look)
    }

    pub fn themes(&mut self, ui: &mut Ui) {
        ui::header(ui, "Themes", "A whole look at once: wallpaper, text style, clock and sound line.");
        ui::card(ui, "Yours", "", |ui| {
            ui.horizontal_wrapped(|ui| {
                let field = ui.add(ui::field(&mut self.theme_name, "Name", 240.0));
                let name = self.theme_name.trim().to_string();
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(eframe::egui::Key::Enter));
                let again = self.config.themes.contains_key(&name);
                let text = if again { "Replace it with the current look" } else { "Save the current look" };
                let pressed = ui.add_enabled_ui(!name.is_empty(), |ui| ui::main_button(ui, text).clicked()).inner;
                if (pressed || enter) && !name.is_empty() {
                    let look = self.look();
                    self.config.themes.insert(name, look);
                    self.theme_name.clear();
                }
            });
            let saved: Vec<_> = self.config.themes.clone().into_iter().collect();
            if saved.is_empty() {
                ui::quiet(ui, "Nothing saved yet. Make things look the way you like, then give that a name.");
            }
            ui::grid(ui, saved, 200.0, |ui, wide, (name, theme)| {
                ui.vertical(|ui| {
                    let rect = self.theme_tile(ui, wide, &name, &theme);
                    // On the name's line, at the right.
                    let at = Rect::from_min_size(rect.right_bottom() - vec2(26.0, 25.0), vec2(26.0, 24.0));
                    let r = ui.interact(at, ui.scope_id().with(("delete", &name)), Sense::click());
                    let label = format!("Delete {name}");
                    r.widget_info(|| eframe::egui::WidgetInfo::labeled(eframe::egui::Role::Button, true, &label));
                    let color = if r.hovered() || r.has_focus() { ui::WARN } else { ui::QUIET };
                    ui.painter().text(at.center(), eframe::egui::Align2::CENTER_CENTER, "\u{E74D}", ui::icons(13.0), color);
                    if r.on_hover_text(&label).clicked() {
                        self.config.themes.remove(&name);
                    }
                });
            });
        });
        let fonts = self.fonts();
        let ready: Vec<_> =
            looks::themes().into_iter().filter(|(_, t)| t.style.font.as_ref().is_none_or(|f| fonts.contains(f))).collect();
        ui::card(ui, "Ready-made", "They change nothing about which widgets you have or where they are.", |ui| {
            ui::grid(ui, ready, 200.0, |ui, wide, (name, theme)| {
                self.theme_tile(ui, wide, name, &theme);
            });
        });
    }

    fn theme_tile(&mut self, ui: &mut Ui, wide: f32, name: &str, theme: &Theme) -> Rect {
        let size = vec2(wide, (wide * 0.6).round());
        let chosen = self.wears(theme);
        let w = theme.wallpaper.clone().unwrap_or(Wallpaper::Windows);
        let look = match &w {
            Wallpaper::Effect { name } => theme.effects.get(name).copied().unwrap_or_default(),
            _ => EffectLook::default(),
        };
        let id = ui.scope_id().with(name).value();
        let inner = ui.new_child(eframe::egui::UiBuilder::new());
        let r = ui::tile(ui, size, name, chosen, |paint, rect| {
            let slot = format!("theme{id}");
            let (texture, colors) = self.wallpaper_picture(inner.ctx(), &slot, &w, look, [400, 240]);
            ui::picture(paint, rect, 9, texture.as_ref(), colors);
            // The clock in the middle, in its own face.
            let (cw, ch) = match theme.face {
                deskspace_core::config::Face::Digital => (228.0, 92.0),
                deskspace_core::config::Face::Stacked => (200.0, 220.0),
                deskspace_core::config::Face::Analog => (200.0, 200.0),
                deskspace_core::config::Face::Words => (250.0, 120.0),
            };
            let k = (rect.height() * 0.74 / ch).min(rect.width() * 0.66 / cw);
            let mut sample = self.sample(&theme.style, k, vec![(WidgetKind::Clock, [0.0, 0.0, cw, ch])]);
            (sample.face, sample.seconds) = (theme.face, false);
            let at = Rect::from_center_size(rect.center(), vec2(cw, ch) * k);
            self.paint_sample(&inner, &format!("{slot} clock"), at, sample);
        });
        if r.clicked() {
            self.wear(theme);
        }
        r.rect
    }

    pub fn fonts(&mut self) -> &Vec<String> {
        self.fonts.get_or_insert_with(crate::system::fonts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskspace_core::Config;

    #[test]
    fn a_saved_look_comes_back_whole() {
        let mut s = Settings::new(&eframe::egui::Context::default(), Config::default(), [86, 204, 164]);
        let (_, arcade) = looks::themes().swap_remove(1);
        s.config.rotation.on = true;
        s.wear(&arcade);
        assert!(s.wears(&arcade) && !s.config.rotation.on);
        let mine = s.look();
        s.wear(&looks::themes()[0].1);
        assert!(!s.wears(&mine));
        s.wear(&mine);
        assert!(s.wears(&arcade));
    }
}
