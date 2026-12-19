use crate::{Settings, looks, ui};
use deskspace_core::{
    WidgetKind,
    config::{Card, Ink, Style, Tone, Weight},
};
use eframe::egui::{self, Rect, Sense, Ui, vec2};

impl Settings {
    /// A large sample that stays in view while the options scroll.
    pub fn style_top(&mut self, ui: &mut Ui) {
        ui::header(ui, "Style", "How text, bars and cards of every widget look.");
        let low = ui.available_height() < 560.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 14.0, if low { 128.0 } else { 196.0 }), Sense::hover());
        self.backdrop(ui, rect, ui::ROUND);
        // As many widgets as fit beside each other.
        use WidgetKind::*;
        let (gap, column) = (20.0, 300.0);
        let k = (rect.height() - 32.0) / 164.0;
        let across = (((rect.width() - 32.0) / k + gap) / (column + gap)) as usize;
        let columns = [vec![(Clock, 92.0), (Date, 52.0)], vec![(Media, 88.0), (Phone, 64.0)], vec![(Weather, 84.0), (Date, 52.0)]];
        let mut parts = vec![];
        for (i, widgets) in columns.into_iter().take(across.clamp(1, 3)).enumerate() {
            let mut y = 0.0;
            for (kind, h) in widgets {
                parts.push((kind, [i as f32 * (column + gap), y, column, h]));
                y += h + 14.0;
            }
        }
        let wide = across.clamp(1, 3) as f32 * (column + gap) - gap;
        let mut sample = self.sample(&self.config.style, k, parts);
        sample.seconds = false;
        sample.face = deskspace_core::config::Face::Digital;
        self.paint_sample(ui, "style sample", Rect::from_center_size(rect.center(), vec2(wide, 164.0) * k), sample);
        ui.add_space(12.0);
    }

    pub fn style(&mut self, ui: &mut Ui) {
        let fonts = self.fonts().clone();
        let ready: Vec<_> =
            looks::styles().into_iter().filter(|(_, s)| s.font.as_ref().is_none_or(|f| fonts.contains(f))).collect();
        ui::card(ui, "Ready-made", "", |ui| {
            ui::grid(ui, ready, 136.0, |ui, wide, (name, style)| self.style_tile(ui, wide, name, style));
        });

        let before = self.config.style.clone();
        let mut s = before.clone();
        ui::card(ui, "Text", "", |ui| {
            ui::row(ui, "Font", "", |ui| {
                let shown = s.font.clone().unwrap_or("Windows' own".into());
                ui::pick(ui, "font", &shown, 240.0, |ui| {
                    ui.selectable_value(&mut s.font, None, "Windows' own");
                    for name in &fonts {
                        ui.selectable_value(&mut s.font, Some(name.clone()), name.as_str());
                    }
                });
            });
            ui::row(ui, "Weight", "", |ui| {
                ui::choose(ui, &mut s.weight, &[(Weight::Light, "Light"), (Weight::Mixed, "Mixed"), (Weight::Bold, "Bold")])
            });
            ui::row(ui, "Color", "", |ui| {
                let mut own = if let Ink::Own(c) = s.ink { c } else { [255, 236, 200] };
                ui::choose(ui, &mut s.ink, &[(Ink::White, "White"), (Ink::Accent, "Accent"), (Ink::Own(own), "Yours")]);
                if own_color(ui, &mut own) {
                    s.ink = Ink::Own(own);
                }
            });
            ui::row(ui, "Capitals", "", |ui| ui::toggle(ui, &mut s.capitals, "Capitals"));
            ui::row(ui, "Blocky pixels", "Everything in large squares", |ui| ui::toggle(ui, &mut s.blocky, "Blocky pixels"));
            ui::row(ui, "Shadow", "Keeps text readable on a bright wallpaper", |ui| ui::percent(ui, &mut s.shadow, 0.0..=100.0));
        });
        ui::card(ui, "Highlights", "Bars, the sound line and whatever else stands out.", |ui| {
            ui::row(ui, "Color", "", |ui| tone(ui, &mut s.tone));
        });
        ui::card(ui, "Cards", "What is behind each widget.", |ui| {
            ui::row(ui, "Card", "", |ui| {
                let cards = [(Card::None, "None"), (Card::Dark, "Dark"), (Card::Light, "Light"), (Card::Tinted, "Tinted"), (Card::Outline, "Outline")];
                ui::choose(ui, &mut s.card, &cards)
            });
            ui.add_enabled_ui(s.card != Card::None, |ui| {
                ui::row(ui, "How solid", "", |ui| ui::percent(ui, &mut s.card_alpha, 0.0..=100.0));
                ui::row(ui, "Round corners", "", |ui| ui::slide32(ui, &mut s.corners, 0.0..=40.0, 1.0, ""));
            });
            ui::row(ui, "Whole widget", "Below 100% the wallpaper shows through everything", |ui| ui::percent(ui, &mut s.opacity, 20.0..=100.0));
        });
        if s != before {
            self.config.style = s;
        }
    }

    fn style_tile(&mut self, ui: &mut Ui, wide: f32, name: &str, style: Style) {
        let size = vec2(wide, (wide * 0.56).round());
        let chosen = self.config.style == style;
        let inner = ui.new_child(egui::UiBuilder::new());
        let r = ui::tile(ui, size, name, chosen, |_, rect| {
            self.backdrop(&inner, rect, 9);
            let (w, h) = (244.0, 92.0);
            let k = ((rect.width() - 20.0) / w).min((rect.height() - 20.0) / h);
            let mut sample = self.sample(&style, k, vec![(WidgetKind::Clock, [0.0, 0.0, w, h])]);
            (sample.face, sample.seconds) = (deskspace_core::config::Face::Digital, false);
            self.paint_sample(&inner, &format!("style {name}"), Rect::from_center_size(rect.center(), vec2(w, h) * k), sample);
        });
        if r.clicked() {
            self.config.style = style;
        }
    }
}

/// A colour of one's own. Returns whether it was changed.
fn own_color(ui: &mut Ui, color: &mut [u8; 3]) -> bool {
    ui.name_inputs("Your color", |ui| ui.color_edit_button_srgb(color)).on_hover_text("A color of your own").changed()
}

fn tone(ui: &mut Ui, tone: &mut Tone) {
    let mut own = if let Tone::Own(c) = *tone { c } else { [120, 200, 255] };
    ui::choose(ui, tone, &[(Tone::Windows, "Windows' accent"), (Tone::Wallpaper, "From the wallpaper"), (Tone::Own(own), "Yours")]);
    if own_color(ui, &mut own) {
        *tone = Tone::Own(own);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system;

    #[test]
    fn the_fonts_windows_has_include_the_usual_ones() {
        let fonts = system::fonts();
        for name in ["Arial", "Consolas", "Georgia", "Segoe UI"] {
            assert!(fonts.iter().any(|f| f == name), "{name} isn't in {fonts:?}");
        }
        assert!(!fonts.iter().any(|f| f == "Wingdings"));
        let missing: Vec<_> = looks::styles().into_iter().filter_map(|(_, s)| s.font).filter(|f| !fonts.contains(f)).collect();
        println!("styles left out on this PC: {missing:?}");
    }
}
