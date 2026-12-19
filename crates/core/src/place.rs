//! Where widgets go. Shared, so the settings window shows exactly what the desktop does.

use crate::{Config, Monitor, Px, WidgetKind, config::{Face, Position}};

/// The height at which a long note is cut off.
pub const NOTE_MOST: f32 = 264.0;

/// Width and height at 100% scaling and normal size, when it has everything to show.
pub fn full_size(config: &Config, kind: WidgetKind, m: &Monitor) -> (f32, f32) {
    match kind {
        WidgetKind::Clock => match config.face {
            Face::Digital => (300.0, 92.0),
            Face::Stacked => (200.0, 220.0),
            Face::Analog => (200.0, 200.0),
            Face::Words => (300.0, 120.0),
        },
        WidgetKind::Date => (300.0, 52.0),
        WidgetKind::Weather => (300.0, if config.forecast { 188.0 } else { 84.0 }),
        WidgetKind::Media => (300.0, 88.0),
        WidgetKind::Visualizer => (m.px.w as f32 / m.scale * config.sound.width, config.sound.height),
        WidgetKind::Claude => (300.0, 124.0),
        WidgetKind::Vitals => (300.0, 13.0 + 37.0 * config.vitals.len().max(1) as f32),
        WidgetKind::Phone => (300.0, 70.0),
        WidgetKind::Calendar => (300.0, 240.0),
        WidgetKind::Month => (260.0, 236.0),
        WidgetKind::Note => {
            // About as tall as it will be; only the font can say exactly.
            let rows: usize = config.note.lines().map(|l| 1 + l.chars().count() / 38).sum();
            (300.0, (24.0 + 20.0 * rows as f32).clamp(52.0, NOTE_MOST))
        }
        WidgetKind::Countdown => (300.0, 92.0),
        WidgetKind::World => (300.0, 12.0 + 40.0 * config.world.len().clamp(1, 6) as f32),
        WidgetKind::Goodnight => (52.0, 52.0),
    }
}

/// Pixels for each unit of `full_size`. The visualizer has a width and height of its own instead.
pub fn scale(config: &Config, kind: WidgetKind, m: &Monitor) -> f32 {
    let own = config.sizes.get(&kind).copied().filter(|_| kind != WidgetKind::Visualizer);
    m.scale * own.unwrap_or(1.0)
}

/// Where it was put, unless another monitor has been chosen for it since.
pub fn chosen(config: &Config, kind: WidgetKind) -> Option<&Position> {
    let assigned = config.widgets.get(&kind)?;
    config.places.get(&kind).filter(|p| p.assigned == *assigned)
}

/// Each shown widget, the monitor it is on and its place there, in pixels: where it was put, or in a column
/// down the right side.
pub fn widgets(
    config: &Config,
    mons: &[Monitor],
    size: impl Fn(WidgetKind, &Monitor) -> (f32, f32),
) -> Vec<(WidgetKind, usize, Px)> {
    if mons.is_empty() {
        return vec![];
    }
    let primary = mons.iter().position(|m| m.primary).unwrap_or(0);
    let find = |key: &String| mons.iter().position(|m| m.key == *key);
    let mut column = vec![24.0f32; mons.len()];
    let place = |(&kind, assigned): (&WidgetKind, &Option<String>)| {
        let put = chosen(config, kind).and_then(|p| Some((find(&p.monitor)?, p)));
        let on = put.map(|p| p.0).or_else(|| assigned.as_ref().and_then(find)).unwrap_or(primary);
        let m = &mons[on];
        let (dw, dh) = size(kind, m);
        let k = scale(config, kind, m);
        let (w, h) = ((dw * k).round() as i32, (dh * k).round() as i32);
        let (x, y) = match put {
            Some((_, p)) => (m.px.x + (p.x * m.px.w as f64) as i32, m.px.y + (p.y * m.px.h as f64) as i32),
            // In the middle, below the column and clear of the taskbar.
            None if kind == WidgetKind::Visualizer => (m.px.x + (m.px.w - w) / 2, m.px.y + m.px.h * 9 / 10 - h),
            None => {
                let y = column[on];
                column[on] += h as f32 / m.scale + 12.0;
                (m.px.right() - w - (24.0 * m.scale) as i32, m.px.y + (y * m.scale) as i32)
            }
        };
        let x = x.clamp(m.px.x, (m.px.right() - w).max(m.px.x));
        let y = y.clamp(m.px.y, (m.px.bottom() - h).max(m.px.y));
        (kind, on, Px { x, y, w, h })
    };
    config.widgets.iter().map(place).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rect;

    #[test]
    fn a_place_holds_until_another_monitor_is_chosen() {
        let mon = |key: &str, x, primary| Monitor {
            key: key.into(),
            name: String::new(),
            path: String::new(),
            px: Px { x, y: 0, w: 2000, h: 1000 },
            mm: Rect { x: 0.0, y: 0.0, w: 400.0, h: 200.0 },
            primary,
            scale: 2.0,
            angle: Default::default(),
        };
        let mons = [mon("a", 0, true), mon("b", 2000, false)];
        let put = Position { assigned: None, monitor: "b".into(), x: 0.5, y: 0.99 };
        let mut c = Config {
            widgets: [(WidgetKind::Clock, None), (WidgetKind::Visualizer, None)].into(),
            places: [(WidgetKind::Clock, put)].into(),
            ..Default::default()
        };
        let at = |c: &Config| widgets(c, &mons, |kind, m| full_size(c, kind, m));
        // Kept whole on its screen, though its place is nearly at the bottom.
        assert_eq!(at(&c)[0], (WidgetKind::Clock, 1, Px { x: 3000, y: 816, w: 600, h: 184 }));
        assert_eq!(at(&c)[1], (WidgetKind::Visualizer, 0, Px { x: 400, y: 620, w: 1200, h: 280 }));
        c.widgets.insert(WidgetKind::Clock, Some("a".into()));
        assert_eq!(at(&c)[0], (WidgetKind::Clock, 0, Px { x: 1352, y: 48, w: 600, h: 184 }));
        c.sizes.insert(WidgetKind::Clock, 1.5);
        assert_eq!(at(&c)[0], (WidgetKind::Clock, 0, Px { x: 1052, y: 48, w: 900, h: 276 }));
        assert!(widgets(&c, &[], |kind, m| full_size(&c, kind, m)).is_empty());
    }
}
