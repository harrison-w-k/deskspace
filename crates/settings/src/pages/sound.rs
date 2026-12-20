use crate::{Settings, ui};
use deskspace_core::{
    WidgetKind,
    config::{Shape, Sound},
};
use eframe::egui::{Color32, Painter, Pos2, Rect, Sense, Shape as Drawn, Stroke, Ui, layers::ShapeIdx, pos2, vec2};
use std::time::Duration;

impl Settings {
    /// Made-up music, so every option can be seen. It moves only while this page is looked at.
    pub fn sound_top(&mut self, ui: &mut Ui) {
        ui::header(ui, "Sound", "The audio visualizer moves with whatever the PC is playing, bass in the middle.");
        let low = ui.available_height() < 560.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 14.0, if low { 128.0 } else { 196.0 }), Sense::hover());
        self.backdrop(ui, rect, ui::ROUND);
        let s = self.config.sound;
        // The screen's width is the box's width, so the widget's own size shows too.
        let m = &self.mons[self.picked];
        let k = (rect.width() * m.scale / m.px.w as f32).max(rect.height() / 330.0);
        let at = Rect::from_center_size(rect.center(), vec2(rect.width() * s.width, s.height * k));
        let look = self.config.look(WidgetKind::Visualizer);
        let [r, g, b] = self.tone(look.tone);
        let color = Color32::from_rgb(r, g, b).gamma_multiply(look.opacity);
        let time = if self.shot.is_some() { 1.7 } else { ui.input(|i| i.time) };
        visualize(&ui.painter_at(rect), at, &s, color, time as f32, k.max(0.6));
        if self.shot.is_none() && ui.input(|i| i.focused) {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
        ui.add_space(12.0);
    }

    pub fn sound(&mut self, ui: &mut Ui) {
        let mut on = self.config.widgets.contains_key(&WidgetKind::Visualizer);
        ui::card(ui, "", "", |ui| {
            ui::row(ui, "Show it on the desktop", "It rests while nothing plays, on battery and behind a maximized app", |ui| {
                if ui::toggle(ui, &mut on, "Show it on the desktop").changed() {
                    if on {
                        self.config.widgets.insert(WidgetKind::Visualizer, None);
                    } else {
                        self.config.widgets.remove(&WidgetKind::Visualizer);
                    }
                }
            });
        });
        ui.add_enabled_ui(on, |ui| {
            let s = &mut self.config.sound;
            ui::card(ui, "Shape", "", |ui| {
                ui::row(ui, "Drawn as", "", |ui| {
                    let shapes = [
                        (Shape::Line, "Line"),
                        (Shape::Ribbons, "Ribbons"),
                        (Shape::Bars, "Bars"),
                        (Shape::Dots, "Dots"),
                        (Shape::Wave, "Wave"),
                    ];
                    ui::choose(ui, &mut s.shape, &shapes)
                });
                ui::row(ui, "Thickness", "", |ui| ui::slide32(ui, &mut s.thickness, 1.0..=8.0, 0.5, ""));
                ui::row(ui, "Glow", "", |ui| ui::toggle(ui, &mut s.glow, "Glow"));
                ui::row(ui, "Jitter", "From smooth waves to nervous", |ui| ui::percent(ui, &mut s.jitter, 0.0..=100.0));
            });
            ui::card(ui, "Size", "", |ui| {
                ui::row(ui, "Width", "Of the screen", |ui| ui::percent(ui, &mut s.width, 15.0..=100.0));
                ui::row(ui, "Height", "", |ui| ui::slide32(ui, &mut s.height, 60.0..=300.0, 5.0, ""));
                ui.add_space(4.0);
                ui.add_enabled_ui(*s != Sound::default(), |ui| {
                    if ui::button(ui, "\u{E7A7}", "Back to how it came").clicked() {
                        *s = Sound::default();
                    }
                });
            });
        });
    }
}

/// Simpler than the real one, which has real sound to go by.
fn visualize(paint: &Painter, at: Rect, s: &Sound, color: Color32, time: f32, k: f32) {
    let (middle, half) = (at.center(), at.height() / 2.0);
    let loud = |x: f32| {
        let beat = 0.55 + 0.45 * (time * 5.2).sin().max(0.0);
        let bands = 0.6 + 0.4 * (x * 7.0 - time * 2.1).sin() * (x * 3.0 + time * 1.3).cos();
        (1.0 - x * x).powf(1.6) * bands * (beat + x.abs() * 0.3).min(1.0)
    };
    let wave = |x: f32, shift: f32| {
        let far = x.abs() * at.width() / k / 2.0;
        let smooth = (far / 46.0 - time * 4.0 + shift).sin() * 0.7 + (far / 90.0 - time * 2.4 + shift).sin() * 0.3;
        let shake = (time * 20.0).floor() * 2.4;
        let nervous = (far / 13.0 - time * 11.0 + shift).sin() * 0.55 + (far / 6.5 + shake).sin() * 0.45;
        loud(x) * (smooth + (nervous - smooth) * s.jitter)
    };
    let thick = s.thickness * k;
    let steps = (at.width() / 2.0).max(8.0) as usize;
    let line = |shift: f32, part: f32| -> Vec<Pos2> {
        let point = |i: usize| {
            let x = i as f32 / steps as f32 * 2.0 - 1.0;
            pos2(middle.x + x * at.width() / 2.0, middle.y - wave(x, shift) * half * part)
        };
        (0..=steps).map(point).collect()
    };
    let glowing = |add: &dyn Fn(f32, Color32) -> ShapeIdx| {
        if s.glow {
            for (more, alpha) in [(12.0, 0.06), (7.0, 0.1), (3.5, 0.18)] {
                add(more * k, color.gamma_multiply(alpha));
            }
        }
        add(0.0, color);
    };
    match s.shape {
        Shape::Line => {
            let points = line(0.0, 0.9);
            glowing(&|more, color| paint.line(points.clone(), Stroke::new(thick + more, color)));
        }
        Shape::Ribbons => {
            for (i, alpha) in [(3, 0.22), (2, 0.4), (1, 0.65), (0, 1.0)] {
                let points = line(i as f32 * 0.7, 0.9 - 0.14 * i as f32);
                let draw = |more: f32, c: Color32| paint.line(points.clone(), Stroke::new(thick + more, c.gamma_multiply(alpha)));
                if i == 0 { glowing(&draw) } else { let _ = draw(0.0, color); }
            }
        }
        Shape::Wave => {
            let edge = |i: usize| {
                let x = i as f32 / steps as f32 * 2.0 - 1.0;
                let up = (loud(x) * (0.72 + 0.28 * wave(x, 0.0).abs())) * half * 0.9;
                (middle.x + x * at.width() / 2.0, up)
            };
            let mut mesh = eframe::egui::Mesh::default();
            for i in 0..=steps {
                let (x, up) = edge(i);
                let fade = color.gamma_multiply(0.35);
                for (y, c) in [(-up, color), (0.0, fade), (up, color)] {
                    mesh.colored_vertex(pos2(x, middle.y + y), c.gamma_multiply(0.75));
                }
                if i > 0 {
                    let n = i as u32 * 3;
                    for (a, b) in [(0, 1), (1, 2)] {
                        mesh.add_triangle(n - 3 + a, n - 3 + b, n + a);
                        mesh.add_triangle(n - 3 + b, n + a, n + b);
                    }
                }
            }
            for side in [-1.0, 1.0] {
                let points: Vec<_> = (0..=steps).map(edge).map(|(x, up)| pos2(x, middle.y + side * up)).collect();
                glowing(&|more, c| paint.line(points.clone(), Stroke::new(thick * 0.6 + more, c)));
            }
            paint.add(Drawn::mesh(mesh));
        }
        Shape::Bars | Shape::Dots => {
            let (wide, gap) = (thick.max(1.5) * 1.6, thick.max(1.5) * 1.4 + 2.0 * k);
            let count = (at.width() / (wide + gap)) as i32 / 2;
            for i in -count..=count {
                let x = i as f32 / count.max(1) as f32;
                let up = (wave(x, 0.0).abs() * 0.75 + loud(x) * 0.25) * half * 0.95;
                let center = middle.x + i as f32 * (wide + gap);
                if s.shape == Shape::Dots {
                    let size = wide * 0.75;
                    glowing(&|more, c| paint.circle_filled(pos2(center, middle.y - up * wave(x, 0.0).signum()), size + more / 2.0, c));
                } else {
                    let bar = Rect::from_center_size(pos2(center, middle.y), vec2(wide, (up * 2.0).max(wide)));
                    glowing(&|more, c| paint.rect_filled(bar.expand(more / 2.0), wide / 2.0 + more / 2.0, c));
                }
            }
        }
    }
}
