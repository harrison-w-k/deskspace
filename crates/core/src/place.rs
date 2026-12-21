//! Where widgets go. Shared, so the settings window shows exactly what the desktop does.

use crate::{Config, Monitor, Px, WidgetKind, config::{Align, Face, Position}};

/// The height at which a long note is cut off.
pub const NOTE_MOST: f32 = 264.0;

/// From a widget to the edge of its screen and to the next widget, at 100% scaling.
pub const EDGE: f32 = 24.0;
pub const GAP: f32 = 12.0;

/// Width and height at 100% scaling and normal size, when it has everything to show.
pub fn full_size(config: &Config, kind: WidgetKind, m: &Monitor) -> (f32, f32) {
    match kind {
        WidgetKind::Clock => match config.face {
            Face::Digital if config.clock_seconds && config.big_seconds => (380.0, 92.0),
            Face::Digital => (300.0, 92.0),
            Face::Stacked => (200.0, 220.0),
            Face::Analog => (200.0, 200.0),
            Face::Words => (300.0, 120.0),
        },
        WidgetKind::Date => (300.0, 52.0),
        WidgetKind::Weather => (300.0, if config.forecast { 188.0 } else { 84.0 }),
        WidgetKind::Media => (300.0, 88.0),
        WidgetKind::Visualizer => (m.px.w as f32 / m.scale * config.sound.width, config.sound.height),
        WidgetKind::Ai => (300.0, 16.0 + 108.0 * config.ai.len().max(1) as f32),
        WidgetKind::Vitals => (300.0, 13.0 + 37.0 * config.vitals.len().max(1) as f32),
        WidgetKind::Phone => (300.0, 70.0),
        WidgetKind::Health => (300.0, 96.0),
        WidgetKind::Calendar => (300.0, 240.0),
        WidgetKind::Month => (260.0, 236.0),
        WidgetKind::Note => {
            // About as tall as it will be; only the font can say exactly.
            let rows: usize = config.note.lines().map(|l| 1 + l.chars().count() / 38).sum();
            (300.0, (24.0 + 20.0 * rows as f32).clamp(52.0, NOTE_MOST))
        }
        WidgetKind::Countdown => (300.0, 92.0),
        WidgetKind::World => (300.0, 12.0 + 40.0 * config.world.len().clamp(1, 6) as f32),
        WidgetKind::Progress => (300.0, 100.0),
        WidgetKind::Habits => habits_size(config),
        WidgetKind::Goodnight => (52.0, 52.0),
    }
}

/// Of a square of the habit tracker with the space after it, and where they start.
pub const CELL: f32 = 13.0;
/// Week columns: a year touches 53 weeks, or 54 when it starts at the very end of one and is a leap year.
pub const WEEKS: u32 = 54;
pub const GRID_X: f32 = 44.0;
pub const GRID_Y: f32 = 48.0;
/// Where the habits' names start, and the height of each.
pub const HABITS_Y: f32 = 156.0;
pub const HABIT_ROW: f32 = 26.0;

/// How many habits go side by side.
/// The width of each habit's box and name, side by side.
pub const HABIT_WIDE: f32 = 190.0;

pub fn habit_columns(config: &Config) -> usize {
    ((habits_size(config).0 - 36.0) / HABIT_WIDE).max(1.0) as usize
}

pub fn habits_size(config: &Config) -> (f32, f32) {
    if config.habits.is_empty() {
        return (300.0, 52.0);
    }
    let w = GRID_X + CELL * WEEKS as f32 + 15.0;
    let n = config.habits.len();
    let across = ((w - 36.0) / HABIT_WIDE).max(1.0) as usize;
    (w, HABITS_Y + HABIT_ROW * n.div_ceil(across) as f32 + 8.0)
}

/// Turns on the widgets for getting things done and lays them out on one screen: time and what is left of it on the
/// left, habits in the middle, the month and the agenda on the right. Others on that screen find room around them.
pub fn dashboard(config: &mut Config, m: &Monitor) {
    use WidgetKind::*;
    let (wide, high) = (m.px.w as f32 / m.scale, m.px.h as f32 / m.scale);
    let room = wide - 2.0 * EDGE - 2.0 * (300.0 + GAP);
    if config.habits.is_empty() {
        let habit = |id, name: &str| crate::config::Habit { id, name: name.into() };
        config.habits = vec![habit(1, "Exercise"), habit(2, "Read"), habit(3, "Drink water")];
    }
    let (habits_w, habits_h) = habits_size(config);
    let middle = room >= habits_w;
    let columns = [(EDGE, vec![Clock, Date, Progress, Note]), (wide - EDGE - 300.0, vec![Month, Calendar])];
    let mut put: Vec<(WidgetKind, f32, f32)> = vec![];
    for (x, kinds) in columns {
        let mut y = EDGE;
        for kind in kinds {
            config.widgets.insert(kind, Some(m.key.clone()));
            let (w, h) = full_size(config, kind, m);
            // Narrower ones keep to the side of the screen they are on.
            put.push((kind, if x > wide / 2.0 { wide - EDGE - w } else { x }, y));
            y += h + GAP;
        }
    }
    // Between the two columns, or else along the bottom.
    put.push(if middle { (Habits, (wide - habits_w) / 2.0, EDGE) } else { (Habits, EDGE, high - EDGE - habits_h) });
    let ours: Vec<WidgetKind> = put.iter().map(|p| p.0).collect();
    config.places.retain(|kind, p| p.monitor != m.key || !config.widgets.contains_key(kind) || ours.contains(kind));
    for (kind, x, y) in put {
        config.widgets.insert(kind, Some(m.key.clone()));
        config.sizes.remove(&kind);
        let at = Position { assigned: Some(m.key.clone()), monitor: m.key.clone(), x: (x / wide) as f64, y: (y / high).min(0.95) as f64 };
        config.places.insert(kind, at);
    }
}

/// Pixels for each unit of `full_size`. The visualizer has a width and height of its own instead.
pub fn scale(config: &Config, kind: WidgetKind, m: &Monitor) -> f32 {
    let own = config.sizes.get(&kind).copied().filter(|_| kind != WidgetKind::Visualizer);
    m.scale * own.unwrap_or(1.0)
}

/// Which way its text goes: as chosen, or towards the side of the screen it is on. `middle` is where its middle is,
/// from 0 at the left edge of the screen to 1 at the right.
pub fn align(config: &Config, kind: WidgetKind, middle: f64) -> Align {
    config.aligns.get(&kind).copied().unwrap_or(match middle {
        // Placed by eye, it is never exactly in the middle.
        0.45..=0.55 => Align::Center,
        m if m < 0.45 => Align::Left,
        _ => Align::Right,
    })
}

/// Where it was put, unless another monitor has been chosen for it since.
pub fn chosen(config: &Config, kind: WidgetKind) -> Option<&Position> {
    let assigned = config.widgets.get(&kind)?;
    config.places.get(&kind).filter(|p| p.assigned == *assigned)
}

/// The screen the widget itself is on, as opposed to its copies.
pub fn home(config: &Config, mons: &[Monitor], kind: WidgetKind) -> usize {
    let find = |key: &String| mons.iter().position(|m| m.key == *key);
    let primary = mons.iter().position(|m| m.primary).unwrap_or(0);
    let assigned = config.widgets.get(&kind).and_then(|a| a.as_ref());
    chosen(config, kind).and_then(|p| find(&p.monitor)).or_else(|| assigned.and_then(find)).unwrap_or(primary)
}

/// Each shown widget, the monitor it is on and its place there, in pixels: where it was put, or in a column
/// down the right side, around those that were put there, and then in another column beside it.
pub fn widgets(
    config: &Config,
    mons: &[Monitor],
    size: impl Fn(WidgetKind, &Monitor) -> (f32, f32),
) -> Vec<(WidgetKind, usize, Px)> {
    if mons.is_empty() {
        return vec![];
    }
    let find = |key: &String| mons.iter().position(|m| m.key == *key);
    let inside = |m: &Monitor, x: i32, y: i32, (w, h): (i32, i32)| Px {
        x: x.clamp(m.px.x, (m.px.right() - w).max(m.px.x)),
        y: y.clamp(m.px.y, (m.px.bottom() - h).max(m.px.y)),
        w,
        h,
    };
    let sized = |kind, m: &Monitor| {
        let ((w, h), k) = (size(kind, m), scale(config, kind, m));
        ((w * k).round() as i32, (h * k).round() as i32)
    };
    // Those with a place of their own first, so the others can go around them.
    let mut all: Vec<_> = config
        .widgets
        .iter()
        .map(|(&kind, _)| {
            let put = chosen(config, kind).and_then(|p| Some((find(&p.monitor)?, p)));
            let on = home(config, mons, kind);
            let m = &mons[on];
            let (w, h) = sized(kind, m);
            let at = match put {
                Some((_, p)) => Some((m.px.x + (p.x * m.px.w as f64).round() as i32, m.px.y + (p.y * m.px.h as f64).round() as i32)),
                // In the middle, clear of the taskbar.
                None if kind == WidgetKind::Visualizer => Some((m.px.x + (m.px.w - w) / 2, m.px.y + m.px.h * 9 / 10 - h)),
                None => None,
            };
            (kind, on, at.map(|(x, y)| inside(m, x, y, (w, h))))
        })
        .collect();
    // Copies have places of their own too. One each screen: none where the widget itself is.
    for (&kind, spots) in &config.copies {
        if !config.widgets.contains_key(&kind) {
            continue;
        }
        for (key, [x, y]) in spots {
            let Some(on) = find(key).filter(|&on| on != home(config, mons, kind)) else { continue };
            let m = &mons[on];
            let (w, h) = sized(kind, m);
            let (x, y) = (m.px.x + (x * m.px.w as f64).round() as i32, m.px.y + (y * m.px.h as f64).round() as i32);
            all.push((kind, on, Some(inside(m, x, y, (w, h)))));
        }
    }
    for i in 0..all.len() {
        let (kind, on, None) = all[i] else { continue };
        let m = &mons[on];
        let (w, h) = sized(kind, m);
        let [edge, gap, taskbar] = [EDGE, GAP, 48.0].map(|d| (d * m.scale) as i32);
        let first = (m.px.right() - w - edge, m.px.y + edge);
        let (mut x, mut y) = first;
        let free = loop {
            if x < m.px.x {
                break inside(m, first.0, first.1, (w, h)); // everything is full
            }
            let spot = inside(m, x, y, (w, h));
            // The visualizer is mostly air, and as wide as several columns.
            let taken = all.iter().filter(|o| o.0 != WidgetKind::Visualizer).filter_map(|o| o.2).find(|o| {
                o.x < spot.right() && spot.x < o.right() && o.y < y + h + gap && y < o.bottom() + gap
            });
            match taken {
                Some(o) => y = o.bottom() + gap,
                None if y + h > m.px.bottom() - taskbar && y > first.1 => {
                    (x, y) = (x - (300.0 * m.scale) as i32 - gap, first.1);
                }
                None => break spot,
            }
        };
        all[i].2 = Some(free);
    }
    all.into_iter().filter_map(|(kind, on, px)| Some((kind, on, px?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rect;

    #[test]
    fn copies_show_on_other_screens_only() {
        let screen = |key: &str, x, primary| Monitor {
            key: key.into(), name: key.into(), path: key.into(), px: Px { x, y: 0, w: 1000, h: 800 },
            mm: Rect { x: 0.0, y: 0.0, w: 500.0, h: 400.0 }, angle: Default::default(), primary, scale: 1.0,
        };
        let mons = [screen("a", 0, true), screen("b", 1000, false)];
        let mut c = Config::default();
        c.widgets = [(WidgetKind::Clock, None)].into();
        c.copies.insert(WidgetKind::Clock, [("a".to_string(), [0.5, 0.5]), ("b".to_string(), [0.1, 0.25]), ("gone".to_string(), [0.0, 0.0])].into());
        c.copies.insert(WidgetKind::Date, [("b".to_string(), [0.0, 0.0])].into());
        let got = widgets(&c, &mons, |_, _| (100.0, 50.0));
        assert_eq!(got.iter().map(|w| (w.0, w.1)).collect::<Vec<_>>(), [(WidgetKind::Clock, 0), (WidgetKind::Clock, 1)]);
        assert_eq!((got[1].2.x, got[1].2.y), (1100, 200));
    }

    #[test]
    fn a_dashboard_fits_on_a_laptop_screen_without_overlaps() {
        let m = Monitor {
            key: "laptop".into(),
            name: String::new(),
            path: String::new(),
            px: Px { x: 0, y: 0, w: 2560, h: 1600 },
            mm: Rect::default(),
            primary: true,
            scale: 1.75,
            angle: Default::default(),
        };
        for (wide, high, scale) in [(2560, 1600, 1.75), (1920, 1080, 1.5), (1080, 1920, 1.0)] {
            let m = Monitor { px: Px { x: 0, y: 0, w: wide, h: high }, scale, ..m.clone() };
            let mut c = Config::default();
            c.places.insert(WidgetKind::Media, Position { assigned: None, monitor: "laptop".into(), x: 0.1, y: 0.1 });
            dashboard(&mut c, &m);
            assert!(!c.places.contains_key(&WidgetKind::Media), "makes room for its own");
            let all = widgets(&c, std::slice::from_ref(&m), |kind, m| full_size(&c, kind, m));
            let all: Vec<_> = all.into_iter().filter(|a| a.0 != WidgetKind::Visualizer).collect();
            for (i, a) in all.iter().enumerate() {
                assert!(a.2.x >= 0 && a.2.right() <= m.px.w && a.2.bottom() <= m.px.h, "{wide} {a:?}");
                for b in &all[i + 1..] {
                    let (p, q) = (a.2, b.2);
                    assert!(p.right() <= q.x || q.right() <= p.x || p.bottom() <= q.y || q.bottom() <= p.y, "{wide} {a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn text_goes_to_the_side_the_widget_is_on_unless_chosen() {
        let mut c = Config::default();
        let found = |c: &Config| [0.1, 0.44, 0.46, 0.5, 0.54, 0.56, 0.9].map(|m| align(c, WidgetKind::Clock, m));
        use Align::*;
        assert_eq!(found(&c), [Left, Left, Center, Center, Center, Right, Right]);
        c.aligns.insert(WidgetKind::Clock, Left);
        assert_eq!(found(&c), [Left; 7]);
        assert_eq!(align(&c, WidgetKind::Date, 0.9), Right);
    }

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
        c.sizes.clear();
        // One put at the top of the column is passed by, and what doesn't fit below starts another column.
        c.widgets.extend([(WidgetKind::Date, None), (WidgetKind::Month, None), (WidgetKind::Weather, None)]);
        c.places = [(WidgetKind::Date, Position { assigned: None, monitor: "a".into(), x: 0.7, y: 0.0 })].into();
        let found = at(&c);
        let of = |kind| found.iter().find(|f| f.0 == kind).unwrap().2;
        assert_eq!(of(WidgetKind::Clock), Px { x: 1352, y: 128, w: 600, h: 184 });
        for (i, a) in found.iter().enumerate().filter(|a| a.1.0 != WidgetKind::Visualizer) {
            for b in found[i + 1..].iter().filter(|b| b.0 != WidgetKind::Visualizer) {
                let (p, q) = (a.2, b.2);
                let apart = p.right() <= q.x || q.right() <= p.x || p.bottom() <= q.y || q.bottom() <= p.y;
                assert!(apart, "{a:?} {b:?}");
            }
        }
        assert!(of(WidgetKind::Month).x < 1352 || of(WidgetKind::Weather).x < 1352);
        assert!(widgets(&c, &[], |kind, m| full_size(&c, kind, m)).is_empty());
    }
}
