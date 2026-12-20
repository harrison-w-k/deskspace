use crate::{Settings, dress, ui};
use deskspace_core::light::{Glow, KEYBOARD, Light, MOUSE, Speed, find};
use eframe::egui::{Color32, Id, Rect, Sense, Ui, pos2, vec2};
use std::time::Duration;

/// The keys of each row: how wide, and how much space is before them. A normal key is 4 wide.
const ROWS: [&[(f32, f32, usize)]; 6] = [
    &[(4.0, 0.0, 1), (4.0, 4.0, 4), (4.0, 2.0, 4), (4.0, 2.0, 4), (4.0, 1.0, 3)],
    &[(4.0, 0.0, 13), (8.0, 0.0, 1), (4.0, 1.0, 3), (4.0, 1.0, 4)],
    &[(6.0, 0.0, 1), (4.0, 0.0, 12), (6.0, 0.0, 1), (4.0, 1.0, 3), (4.0, 1.0, 4)],
    &[(7.0, 0.0, 1), (4.0, 0.0, 11), (9.0, 0.0, 1), (4.0, 14.0, 3), (4.0, 0.0, 1)],
    &[(9.0, 0.0, 1), (4.0, 0.0, 10), (11.0, 0.0, 1), (4.0, 5.0, 1), (4.0, 5.0, 4)],
    &[(5.0, 0.0, 3), (25.0, 0.0, 1), (5.0, 0.0, 4), (4.0, 1.0, 3), (8.0, 1.0, 1), (4.0, 0.0, 2)],
];

impl Settings {
    /// The keyboard and the mouse as they will shine.
    pub fn lighting_top(&mut self, ui: &mut Ui) {
        ui::header(ui, "Lighting", "The lights of your HyperX Alloy Origins keyboard and Glorious Model O mouse.");
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 14.0, 176.0), Sense::hover());
        let paint = ui.painter_at(rect);
        paint.rect_filled(rect, ui::ROUND, Color32::from_rgb(8, 9, 12));
        let l = self.config.lighting;
        let time = if self.shot.is_some() { 1.0 } else { ui.input(|i| i.time) };
        // 92 wide and 24 high, and the mouse beside it.
        let k = ((rect.width() - 40.0) / 108.0).min((rect.height() - 32.0) / 24.0);
        let corner = rect.center() - vec2(108.0, 24.0) * k / 2.0;
        let color = |light: Light, x: f32| {
            let [r, g, b] = if light.on { light.at(self.tone(light.color), x, time) } else { [44, 48, 58] };
            Color32::from_rgb(r.max(22), g.max(24), b.max(30))
        };
        for (y, row) in ROWS.iter().enumerate() {
            let mut x = 0.0;
            for &(wide, space, count) in *row {
                x += space;
                for _ in 0..count {
                    let key = Rect::from_min_size(corner + vec2(x, y as f32 * 4.0) * k, vec2(wide, 4.0) * k);
                    paint.rect_filled(key.shrink(k * 0.3), k * 0.6, color(l.keyboard, (x + wide / 2.0) / 92.0));
                    x += wide;
                }
            }
        }
        let body = Rect::from_min_size(corner + vec2(97.0, 2.0) * k, vec2(11.0, 20.0) * k);
        paint.rect_filled(body, k * 5.0, Color32::from_rgb(30, 33, 41));
        for side in [body.left() + k * 0.9, body.right() - k * 0.9] {
            for i in 0..12 {
                let part = i as f32 / 11.0;
                let at = pos2(side, body.top() + k * (5.0 + 10.0 * part));
                paint.circle_filled(at, k * 0.55, color(l.mouse, part));
            }
        }
        paint.rect_filled(Rect::from_center_size(body.center_top() + vec2(0.0, k * 5.0), vec2(1.4, 3.4) * k), k * 0.7, color(l.mouse, 0.5));
        let moves = |l: Light| l.on && !matches!(l.glow, Glow::Off | Glow::Still);
        if self.shot.is_none() && (moves(l.keyboard) || moves(l.mouse)) && ui.input(|i| i.focused) {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
        ui.add_space(12.0);
    }

    pub fn lighting(&mut self, ui: &mut Ui) {
        // Looked up every few seconds while this page is drawn.
        let (id, now) = (Id::unique("lit devices"), ui.input(|i| i.time));
        let known = ui.data(|d| d.get_temp::<(f64, [bool; 2])>(id)).filter(|k| now - k.0 < 3.0);
        let there = known.map_or_else(|| [KEYBOARD, MOUSE[0]].map(|d| find(d).is_some()), |k| k.1);
        if known.is_none() {
            ui.data_mut(|d| d.insert_temp(id, (now, there)));
        }
        let l = &mut self.config.lighting;
        let devices = [
            ("Keyboard", "HyperX Alloy Origins", &mut l.keyboard, "When off, it goes back to its own lights"),
            ("Mouse", "Glorious Model O, wired", &mut l.mouse, "When off, it keeps the lights it has now"),
        ];
        for ((name, model, light, help), there) in devices.into_iter().zip(there) {
            ui::card(ui, name, if there { model } else { "Not connected" }, |ui| {
                ui.push_id(name, |ui| options(ui, light, help, name == "Mouse"));
            });
        }
        ui::card(ui, "", "", |ui| {
            ui::row(ui, "Off during goodnight", "Only those that are controlled above", |ui| {
                ui::toggle(ui, &mut l.sleeps, "Off during goodnight")
            });
        });
        ui::quiet(ui, "Close HyperX NGENUITY and the Glorious software while you use this, or they change the lights too.");
    }
}

fn options(ui: &mut Ui, l: &mut Light, help: &str, mouse: bool) {
    ui::row(ui, "Let DeskSpace control it", help, |ui| ui::toggle(ui, &mut l.on, "Let DeskSpace control it"));
    ui.add_enabled_ui(l.on, |ui| {
        let glows =
            [(Glow::Still, "Still"), (Glow::Breathe, "Breathing"), (Glow::Cycle, "All colors"), (Glow::Rainbow, "Rainbow"), (Glow::Off, "Off")];
        ui::row(ui, "Effect", if mouse { "" } else { "Stands still on battery" }, |ui| ui::choose(ui, &mut l.glow, &glows));
        if matches!(l.glow, Glow::Still | Glow::Breathe) {
            let help = if mouse { "A color that changes by itself is followed once an hour, to spare the mouse's memory" } else { "" };
            dress::pick_tone(ui, "Color", help, &mut l.color);
        }
        if l.glow != Glow::Off {
            ui::row(ui, "Brightness", "", |ui| ui::percent(ui, &mut l.brightness, 10.0..=100.0));
        }
        if !matches!(l.glow, Glow::Off | Glow::Still) {
            ui::row(ui, "Speed", "", |ui| {
                ui::choose(ui, &mut l.speed, &[(Speed::Slow, "Slow"), (Speed::Normal, "Normal"), (Speed::Fast, "Fast")])
            });
        }
    });
}
