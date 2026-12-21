use crate::{Settings, looks, ui};
use deskspace_core::{Config, Wallpaper, WidgetKind, config::{EffectLook, Theme}};
use eframe::egui::{Rect, Sense, Ui, vec2};

impl Settings {
    /// Everything a theme keeps, as it is now.
    pub fn look(&self) -> Theme {
        let c = &self.config;
        let wallpaper = Some(c.wallpaper.clone());
        Theme { style: c.style.clone(), looks: c.looks.clone(), sound: c.sound, face: c.face, wallpaper, effects: c.effects.clone(), layout: Some(c.layout()) }
    }

    /// A theme as it would be put on now: without what is to stay as it is.
    fn dressed(&self, theme: &Theme) -> Theme {
        let (c, mut t) = (&self.config, theme.clone());
        if !c.keep_fonts {
            return t;
        }
        (t.style.font, t.style.digits) = (c.style.font.clone(), c.style.digits.clone());
        // The same for widgets with a look of their own.
        for name in ["font", "digits"] {
            t.looks.values_mut().for_each(|own| drop(own.remove(name)));
            for (kind, own) in &c.looks {
                if let Some(value) = own.get(name) {
                    t.looks.entry(*kind).or_default().insert(name.into(), value.clone());
                }
            }
        }
        t.looks.retain(|_, own| !own.is_empty());
        t
    }

    fn wear(&mut self, theme: &Theme) {
        let c = &mut self.config;
        (c.style, c.looks, c.sound, c.face) = (theme.style.clone(), theme.looks.clone(), theme.sound, theme.face);
        if let Some(w) = &theme.wallpaper {
            c.wallpaper = w.clone();
            // Or the wallpapers that take turns would hide it.
            c.rotation.on = false;
        }
        // Effects the theme says nothing about keep their options.
        c.effects.extend(theme.effects.clone());
        if let Some(l) = &theme.layout {
            c.set_layout(l);
        }
        self.collect_mine();
    }

    fn wears(&self, theme: &Theme) -> bool {
        let c = &self.config;
        c.style == theme.style
            && c.looks == theme.looks
            && c.sound == theme.sound
            && c.face == theme.face
            && theme.wallpaper.as_ref().is_none_or(|w| *w == c.wallpaper && !c.rotation.on)
            && theme.effects.iter().all(|(name, look)| self.effect_look(name) == *look)
            && theme.layout.as_ref().is_none_or(|l| *l == c.layout())
    }

    pub fn themes(&mut self, ui: &mut Ui) {
        ui::header(ui, "Themes", "A whole look at once: wallpaper, fonts, colors, clock and sound line.");
        ui::card(ui, "Fonts", "Of the look you have now. Save it below to keep them with it.", |ui| {
            let mut s = self.config.style.clone();
            self.font_rows(ui, &mut s);
            if s != self.config.style {
                self.config.style = s;
            }
            ui::row(ui, "Keep them in every theme", "Choosing a theme then changes everything else", |ui| {
                ui::toggle(ui, &mut self.config.keep_fonts, "Keep them in every theme")
            });
        });
        ui::card(ui, "Yours", "They keep which widgets you have, where they are and how they show things too.", |ui| {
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
                    let theme = self.dressed(&theme);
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
        let ready = looks::themes().into_iter().map(|(name, t)| (name, self.dressed(&t))).collect::<Vec<_>>();
        let fonts = self.fonts();
        let ready: Vec<_> = ready.into_iter().filter(|(_, t)| t.style.font.as_ref().is_none_or(|f| fonts.contains(f))).collect();
        ui::card(ui, "Ready-made", "They change nothing about which widgets you have, where they are or how they are aligned.", |ui| {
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
            let worn = Config { style: theme.style.clone(), looks: theme.looks.clone(), ..Default::default() };
            let mut sample = self.sample(&worn.look(WidgetKind::Clock), k, vec![(WidgetKind::Clock, [0.0, 0.0, cw, ch])]);
            (sample.config.face, sample.config.clock_seconds) = (theme.face, false);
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
    use deskspace_core::config::Style;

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
        // Saved themes keep where the widgets were too; ready-made ones leave them be.
        s.config.widgets.clear();
        s.config.clock_24h = !s.config.clock_24h;
        s.wear(&arcade);
        assert!(s.config.widgets.is_empty());
        s.wear(&mine);
        assert!(s.wears(&arcade) && s.wears(&mine) && !s.config.widgets.is_empty() && s.config.clock_24h == Config::default().clock_24h);
    }

    #[test]
    fn a_theme_leaves_kept_fonts_alone() {
        let mut s = Settings::new(&eframe::egui::Context::default(), Config::default(), [86, 204, 164]);
        let own = Style { digits: Some("Impact".into()), border: 2.0, ..Default::default() };
        s.config.set_look(WidgetKind::Clock, &own);
        (s.config.style.font, s.config.keep_fonts) = (Some("Georgia".into()), true);
        let (_, arcade) = looks::themes().swap_remove(1);
        let worn = s.dressed(&arcade);
        s.wear(&worn);
        let clock = s.config.look(WidgetKind::Clock);
        assert_eq!((clock.digits.as_deref(), clock.border), (Some("Impact"), 0.0));
        assert_eq!((clock.font.as_deref(), clock.capitals), (Some("Georgia"), arcade.style.capitals));
        assert!(s.wears(&s.dressed(&arcade)) && !s.wears(&arcade));
        s.config.keep_fonts = false;
        assert_eq!(s.dressed(&arcade).style.font, arcade.style.font);
    }
}
