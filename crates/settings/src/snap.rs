//! Guide lines for what is dragged.

pub use deskspace_core::snap::*;
use eframe::egui::{self, Color32, Stroke};

/// How close things get, in points of the window, before they snap.
pub const NEAR: f32 = 6.0;

pub fn draw(paint: &egui::Painter, across: Option<f32>, down: Option<f32>, color: Color32) {
    let area = paint.clip_rect();
    if let Some(x) = across {
        paint.vline(x, area.y_range(), Stroke::new(1.0, color));
    }
    if let Some(y) = down {
        paint.hline(area.x_range(), y, Stroke::new(1.0, color));
    }
}
