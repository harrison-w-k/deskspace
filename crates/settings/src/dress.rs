//! The controls that change how widgets look: for all of them on the Style page, or for one on the Widgets page.

use crate::{Settings, pictures::Art, ui};
use deskspace_core::config::{Align, Card, Edge, Finish, Ink, Style, Tone, Weight};
use eframe::egui::{
    self, Align2, Color32, Id, Key, Popup, PopupCloseBehavior, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
    pos2, vec2,
};

/// Height of a font in the list.
const ROW: f32 = 38.0;

/// The list of fonts that is open.
pub struct Picking {
    id: Id,
    search: String,
}

impl Settings {
    /// A button that opens a list of all fonts, each in its own letters. `usual` is what None is called.
    pub fn pick_font(&mut self, ui: &mut Ui, name: &str, usual: &str, font: &mut Option<String>) {
        let wide = 280.0f32.min(ui.available_width());
        let (rect, r) = ui.allocate_exact_size(vec2(wide, 36.0), Sense::click());
        let shown = font.clone().unwrap_or(usual.into());
        r.widget_info(|| WidgetInfo::labeled(Role::ComboBox, ui.is_enabled(), format!("{name}: {shown}")));
        let id = Popup::default_response_id(&r);
        let open = Popup::is_id_open(ui.ctx(), id);
        let look = ui.style().interact_selectable(&r, open);
        ui.painter().rect(rect, 8.0, look.weak_bg_fill, look.bg_stroke, StrokeKind::Inside);
        ui.painter().text(rect.right_center() - vec2(16.0, 0.0), Align2::CENTER_CENTER, "\u{E70D}", ui::icons(10.0), ui::QUIET);
        let inner = Rect::from_min_max(rect.min + vec2(12.0, 0.0), rect.max - vec2(32.0, 0.0));
        self.lettering(ui, inner, font.as_deref(), usual);
        if self.shot.as_ref().is_some_and(|s| s.fonts) && !open && self.picking.is_none() {
            Popup::open_id(ui.ctx(), id);
        }
        let popup = Popup::from_toggle_button_response(&r).close_behavior(PopupCloseBehavior::CloseOnClickOutside).width(360.0);
        popup.show(|ui| {
            ui.set_width(360.0);
            let opened = self.picking.as_ref().is_none_or(|p| p.id != id);
            if opened {
                self.picking = Some(Picking { id, search: String::new() });
            }
            let mut search = self.picking.take().map(|p| p.search).unwrap_or_default();
            let field = ui.add(ui::field(&mut search, "Search", ui.available_width()));
            if opened {
                field.request_focus();
            }
            let words = search.trim().to_lowercase();
            let all = self.fonts().iter().filter(|f| f.to_lowercase().contains(&words)).cloned().map(Some);
            // The usual one comes first while nothing is searched for.
            let found: Vec<Option<String>> = words.is_empty().then_some(None).into_iter().chain(all).collect();
            if found.is_empty() {
                ui::quiet(ui, "No font here is called that");
            }
            let mut chosen = None;
            if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                chosen = found.first().cloned();
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut list = ScrollArea::vertical().max_height(8.5 * ROW).auto_shrink([false, true]);
            if opened && let Some(at) = found.iter().position(|f| f == font) {
                list = list.vertical_scroll_offset((at as f32 - 3.0).max(0.0) * ROW);
            }
            list.show_rows(ui, ROW, found.len(), |ui, rows| {
                for f in &found[rows] {
                    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                    let (on, name) = (f == font, f.as_deref().unwrap_or(usual));
                    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
                    let fill = if on { ui.visuals().selection.bg_fill } else { Color32::from_white_alpha(if r.hovered() { 14 } else { 0 }) };
                    let edge = if r.has_focus() { Stroke::new(1.5, ui::accent(ui)) } else { Stroke::NONE };
                    ui.painter().rect(rect, 7.0, fill, edge, StrokeKind::Inside);
                    self.lettering(ui, rect.shrink2(vec2(10.0, 0.0)), f.as_deref(), usual);
                    if r.clicked() {
                        chosen = Some(f.clone());
                    }
                    // Some write their own name in signs that can't be read.
                    r.on_hover_text(name);
                }
            });
            self.picking = Some(Picking { id, search });
            if let Some(new) = chosen {
                *font = new;
                ui.close();
            }
        });
        if !Popup::is_id_open(ui.ctx(), id) && self.picking.as_ref().is_some_and(|p| p.id == id) {
            self.picking = None;
        }
    }

    /// Writes a font's name in that font. Until its picture is made, in the window's own.
    fn lettering(&mut self, ui: &Ui, rect: Rect, font: Option<&str>, usual: &str) {
        let Some(font) = font else {
            ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, usual, egui::FontId::proportional(15.0), ui::TEXT);
            return;
        };
        let ppp = ui.pixels_per_point();
        let size = [(rect.width() * ppp) as u32, (rect.height() * ppp) as u32].map(|s| s.max(1));
        let key = format!("font {font} {size:?}");
        match self.pictures.get(ui.ctx(), &key, &key, size, || Art::Lettering(font.into(), ppp)) {
            Some(t) => {
                let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                // Pixel for pixel, or small letters become blurred.
                let at = Rect::from_min_size((rect.min * ppp).round() / ppp, vec2(size[0] as f32, size[1] as f32) / ppp);
                ui.painter().image(t.id(), at, whole, ui::TEXT);
            }
            None => {
                ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, font, egui::FontId::proportional(15.0), ui::QUIET);
            }
        }
    }

    pub fn font_rows(&mut self, ui: &mut Ui, s: &mut Style) {
        ui::row(ui, "Font", "", |ui| self.pick_font(ui, "Font", "Windows' own", &mut s.font));
        ui::row(ui, "Clock and large numbers", "", |ui| self.pick_font(ui, "Font of numbers", "The same font", &mut s.digits));
    }

    pub fn text_rows(&mut self, ui: &mut Ui, s: &mut Style) {
        self.font_rows(ui, s);
        ui::row(ui, "Weight", "", |ui| {
            ui::choose(ui, &mut s.weight, &[(Weight::Light, "Light"), (Weight::Mixed, "Mixed"), (Weight::Bold, "Bold")])
        });
        ink(ui, s);
        let finishes = [(Finish::Plain, "Plain"), (Finish::Glass, "Liquid glass"), (Finish::Contrast, "High contrast")];
        ui::row(ui, "Finish", "Glass is clear inside with light on its edges; high contrast is solid with an outline", |ui| {
            ui::choose(ui, &mut s.finish, &finishes)
        });
        match s.finish {
            Finish::Glass => drop(ui::row(ui, "Clearness", "", |ui| ui::percent(ui, &mut s.clear, 0.0..=100.0))),
            Finish::Contrast => drop(ui::row(ui, "Outline", "", |ui| ui::slide32(ui, &mut s.outline, 1.0..=5.0, 0.5, " px"))),
            Finish::Plain => {}
        }
        ui::row(ui, "Italic", "", |ui| ui::toggle(ui, &mut s.italic, "Italic"));
        ui::row(ui, "Capitals", "", |ui| ui::toggle(ui, &mut s.capitals, "Capitals"));
        ui::row(ui, "Space between letters", "", |ui| ui::percent(ui, &mut s.spacing, -5.0..=30.0));
        ui::row(ui, "Blocky pixels", "Everything in large squares", |ui| ui::toggle(ui, &mut s.blocky, "Blocky pixels"));
    }
}

/// None: by its place on the screen.
pub fn align(ui: &mut Ui, way: &mut Option<Align>) {
    let all = [(None, "Automatic"), (Some(Align::Left), "Left"), (Some(Align::Center), "Center"), (Some(Align::Right), "Right")];
    ui::row(ui, "Align", "Automatic follows the side of the screen it is on", |ui| {
        ui::choose(ui, way, &all)
    });
}

pub fn ink(ui: &mut Ui, s: &mut Style) {
    ui::row(ui, "Text color", "", |ui| {
        let mut own = if let Ink::Own(c) = s.ink { c } else { [255, 236, 200] };
        ui::choose(ui, &mut s.ink, &[(Ink::White, "White"), (Ink::Accent, "Highlight"), (Ink::Own(own), "Yours")]);
        if own_color(ui, &mut own) {
            s.ink = Ink::Own(own);
        }
    });
}

pub fn tone(ui: &mut Ui, s: &mut Style) {
    pick_tone(ui, "Highlight color", "Bars, the sound line and whatever else stands out", &mut s.tone);
}

pub fn pick_tone(ui: &mut Ui, name: &str, help: &str, tone: &mut Tone) {
    ui::row(ui, name, help, |ui| {
        let mut own = if let Tone::Own(c) = *tone { c } else { [120, 200, 255] };
        let tones = [(Tone::Windows, "Windows' accent"), (Tone::Wallpaper, "From the wallpaper"), (Tone::Own(own), "Yours")];
        ui::choose(ui, tone, &tones);
        if own_color(ui, &mut own) {
            *tone = Tone::Own(own);
        }
    });
}

pub fn shadow(ui: &mut Ui, s: &mut Style) {
    ui::row(ui, "Behind the text", "Keeps it readable on a bright wallpaper", |ui| {
        ui::choose(ui, &mut s.glow, &[(false, "Shadow"), (true, "Glow")])
    });
    ui::row(ui, "How strong", "", |ui| ui::percent(ui, &mut s.shadow, 0.0..=100.0));
}

pub fn card(ui: &mut Ui, s: &mut Style) {
    ui::row(ui, "Card", "", |ui| {
        let mut own = if let Card::Own(c) = s.card { c } else { [32, 44, 72] };
        let cards = [
            (Card::None, "None"),
            (Card::Dark, "Dark"),
            (Card::Light, "Light"),
            (Card::Tinted, "Tinted"),
            (Card::Outline, "Outline"),
            (Card::Own(own), "Yours"),
        ];
        ui::choose(ui, &mut s.card, &cards);
        if own_color(ui, &mut own) {
            s.card = Card::Own(own);
        }
    });
    ui.add_enabled_ui(s.card != Card::None, |ui| {
        ui::row(ui, "How solid", "", |ui| ui::percent(ui, &mut s.card_alpha, 0.0..=100.0));
    });
    ui.add_enabled_ui(s.card != Card::None || s.border > 0.0, |ui| {
        ui::row(ui, "Round corners", "", |ui| ui::slide32(ui, &mut s.corners, 0.0..=60.0, 1.0, ""));
    });
}

pub fn border(ui: &mut Ui, s: &mut Style) {
    ui::row(ui, "Border", "With or without a card. 0 is none", |ui| ui::slide32(ui, &mut s.border, 0.0..=8.0, 0.5, ""));
    ui.add_enabled_ui(s.border > 0.0, |ui| {
        ui::row(ui, "Border color", "", |ui| {
            let mut own = if let Edge::Own(c) = s.border_ink { c } else { [255, 196, 92] };
            ui::choose(ui, &mut s.border_ink, &[(Edge::Text, "As the text"), (Edge::Accent, "Highlight"), (Edge::Own(own), "Yours")]);
            if own_color(ui, &mut own) {
                s.border_ink = Edge::Own(own);
            }
        });
        ui::row(ui, "How solid the border is", "", |ui| ui::percent(ui, &mut s.border_alpha, 5.0..=100.0));
    });
}

pub fn opacity(ui: &mut Ui, s: &mut Style) {
    ui::row(ui, "Whole widget", "Below 100% the wallpaper shows through everything", |ui| {
        ui::percent(ui, &mut s.opacity, 20.0..=100.0)
    });
}

/// A colour of one's own. Returns whether it was changed.
fn own_color(ui: &mut Ui, color: &mut [u8; 3]) -> bool {
    ui.name_inputs("Your color", |ui| ui.color_edit_button_srgb(color)).on_hover_text("A color of your own").changed()
}
