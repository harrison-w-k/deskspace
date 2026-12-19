use crate::{Settings, dress, looks, ui};
use deskspace_core::{WidgetKind, config::{Face, Style}};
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
        (sample.config.face, sample.config.clock_seconds) = (Face::Digital, false);
        self.paint_sample(ui, "style sample", Rect::from_center_size(rect.center(), vec2(wide, 164.0) * k), sample);
        ui.add_space(12.0);
    }

    pub fn style(&mut self, ui: &mut Ui) {
        let fonts = self.fonts().clone();
        let ready: Vec<_> =
            looks::styles().into_iter().filter(|(_, s)| s.font.as_ref().is_none_or(|f| fonts.contains(f))).collect();
        let own: Vec<_> = self.config.looks.keys().map(|k| k.label()).collect();
        if !own.is_empty() {
            let text = format!("Some of this is different for: {}. The Widgets page has their own settings.", own.join(", "));
            ui::quiet(ui, text);
            ui.add_space(6.0);
        }
        ui::card(ui, "Ready-made", "", |ui| {
            ui::grid(ui, ready, 136.0, |ui, wide, (name, style)| self.style_tile(ui, wide, name, style));
        });

        let before = self.config.style.clone();
        let mut s = before.clone();
        ui::card(ui, "Text", "", |ui| {
            dress::align(ui, &mut s);
            self.text_rows(ui, &mut s);
            dress::shadow(ui, &mut s);
        });
        ui::card(ui, "Highlights", "", |ui| dress::tone(ui, &mut s));
        ui::card(ui, "Cards and borders", "What is behind and around each widget.", |ui| {
            dress::card(ui, &mut s);
            ui::line(ui);
            dress::border(ui, &mut s);
            ui::line(ui);
            dress::opacity(ui, &mut s);
        });
        if s != before {
            self.config.style = s;
        }
    }

    fn style_tile(&mut self, ui: &mut Ui, wide: f32, name: &str, style: Style) {
        // Where text goes is not part of a ready-made style.
        let style = Style { align: self.config.style.align, ..style };
        let size = vec2(wide, (wide * 0.56).round());
        let chosen = self.config.style == style;
        let inner = ui.new_child(egui::UiBuilder::new());
        let r = ui::tile(ui, size, name, chosen, |_, rect| {
            self.backdrop(&inner, rect, 9);
            let (w, h) = (244.0, 92.0);
            let k = ((rect.width() - 20.0) / w).min((rect.height() - 20.0) / h);
            let mut sample = self.sample(&style, k, vec![(WidgetKind::Clock, [0.0, 0.0, w, h])]);
            (sample.config.face, sample.config.clock_seconds) = (Face::Digital, false);
            self.paint_sample(&inner, &format!("style {name}"), Rect::from_center_size(rect.center(), vec2(w, h) * k), sample);
        });
        if r.clicked() {
            self.config.style = style;
        }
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
