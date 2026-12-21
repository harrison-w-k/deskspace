//! Widgets with made-up contents, so that a look can be seen before it is used.

use super::{data::*, *};
use chrono::{Duration, NaiveDate, NaiveTime};
use deskspace_core::config::{City, Countdown, WorldClock};

/// Music at one of its moments.
pub fn music(i: usize) -> Bars {
    let beat = [1.0, 0.8, 0.62, 0.9, 0.7, 0.5][i % 6];
    std::array::from_fn(|b| (0.98 - b as f32 * 0.021) * (0.75 + 0.25 * ((b + i) as f32 * 1.7).sin()) * beat)
}

pub fn sample(now: DateTime<Local>) -> Data {
    let event = |title: &str, location: &str, from, color| Event {
        title: title.into(),
        location: location.into(),
        start: now + Duration::minutes(from),
        end: now + Duration::minutes(from + 60),
        all_day: false,
        color,
    };
    let limit = |used, hours| Some(Limit { used, resets: Some(now + Duration::hours(hours)) });
    // A cover with a sunset on it.
    let art = (0..112 * 112).flat_map(|i| {
        let (x, y) = ((i % 112) as f32 - 56.0, (i / 112) as f32);
        let sun = x * x + (y - 62.0) * (y - 62.0) < 700.0 && y < 72.0;
        if sun { [120, 200, 255, 255] } else if y < 72.0 { [90 + y as u8, 60, 90 + y as u8 * 2, 255] } else { [60, 30, 50, 255] }
    });
    let day = |i, code, high, low| Day { date: now.date_naive() + Duration::days(i), code, high, low };
    let next = vec![day(1, 0, 64, 48), day(2, 2, 61, 47), day(3, 63, 58, 46), day(4, 95, 52, 41)];
    Data {
        bars: music(0),
        weather: Some(Ok(Weather { now: 62, high: 66, low: 50, sky: "Partly cloudy", day: true, next })),
        media: Some(Media { title: "Weightless".into(), artist: "Marconi Union".into(), playing: true, art: Some((112, art.collect())) }),
        claude: Some(Ok(Limits { five_hours: limit(42, 3), week: limit(91, 80) })),
        gemini: Some(Ok(Limits { five_hours: limit(12, 4), week: limit(4, 150) })),
        chatgpt: Some(Ok(Limits { five_hours: limit(30, 2), week: limit(55, 100) })),
        calendar: Some(Ok(vec![
            event("Design review", "Room 4", -20, Some(0xE67C73)),
            event("Lunch with Sam", "", 90, None),
            event("A meeting whose name is far too long to fit here", "Somewhere", 1500, Some(0x33B679)),
        ])),
        busy: [3, 8, 10, 17, 21, 23].iter().filter_map(|&d| chrono::Datelike::with_day(&now.date_naive(), d)).collect(),
        phone: Some(Phone { level: 76, at: now.timestamp() - 300 }),
        health: Some(deskspace_core::config::Health { sleep: Some(7.4), steps: Some(8123), rest: Some(54), hrv: Some(62), at: now.timestamp() - 1800 }),
        phone_listening: true,
        vitals: Some(Vitals {
            cpu: 23,
            cpu_temp: Some(59),
            gpu: 94,
            gpu_temp: Some(57),
            used: 18.2,
            total: 31.5,
            disk: Some(Disk { free_gb: 412, full: 57, busy: Some(6) }),
            network: Some(Network { down: 12_000, up: 400, busy: 61 }),
            battery: Some(Battery { level: 82, left: Some(190), ..Default::default() }),
        }),
        ..Default::default()
    }
}

/// Days on which the habits were done: most, in streaks, with a gap now and then.
fn made_up(config: &Config, today: NaiveDate) -> deskspace_core::config::Done {
    let days = |id: i64| (0..380u64).filter(move |&d| (d * 7919 + id.unsigned_abs() % 97 * 31 + d / 9 * 17) % 10 < 7);
    let date = move |d| (today - chrono::Days::new(d)).to_string();
    config.habits.iter().map(|h| (h.id, days(h.id).map(date).collect())).collect()
}

/// What has not been set up yet is made up too.
fn furnished(config: &Config, now: DateTime<Local>) -> Config {
    let mut c = config.clone();
    c.city.get_or_insert_with(|| City { name: "Your city".into(), lat: 0.0, lon: 0.0 });
    c.calendar.get_or_insert_default();
    c.phone.get_or_insert_default();
    let date = (now.date_naive() + Duration::days(12)).to_string();
    c.countdown.get_or_insert(Countdown { name: "Something nice".into(), date });
    if c.note.trim().is_empty() {
        c.note = "A note to yourself".into();
    }
    if c.world.is_empty() {
        c.world = vec![WorldClock { name: "Seoul".into(), zone: "Asia/Seoul".into() }];
    }
    c
}

/// Draws widgets in `config.style`, aligned as in `config.aligns` or else to the left, each in its box (left, top, width, height, `scale` pixels for each unit), as
/// blue, green, red and alpha, with the colours already multiplied by alpha.
pub fn preview(config: &Config, tone: u32, parts: &[(WidgetKind, [f32; 4])], scale: f32, (w, h): (usize, usize)) -> Result<Vec<Pixel>> {
    let now = Local::now();
    let now = NaiveTime::from_hms_opt(10, 24, 36).and_then(|t| now.with_time(t).single()).unwrap_or(now);
    let (config, mut data) = (furnished(config, now), sample(now));
    data.done = made_up(&config, now.date_naive());
    if !config.fahrenheit && let Some(Ok(w)) = &mut data.weather {
        let all = [&mut w.now, &mut w.high, &mut w.low].into_iter().chain(w.next.iter_mut().flat_map(|d| [&mut d.high, &mut d.low]));
        all.for_each(|t| *t = (*t - 32) * 5 / 9);
    }
    let painter = Painter::new(&config.style, tone)?;
    let mut all = vec![[0; 4]; w * h];
    for &(kind, [x, y, wide, high]) in parts {
        let (left, top) = ((x * scale).round() as usize, (y * scale).round() as usize);
        let align = config.aligns.get(&kind).copied().unwrap_or_default();
        let scene = Scene { config: &config, data: &data, now, goodnight: false, seconds: config.clock_seconds, align, loose: false, picked: false };
        painter.draw_at(kind, (wide, high), scale, &scene, |_, (pw, ph), pixels| {
            for py in 0..(ph as usize).min(h.saturating_sub(top)) {
                for px in 0..(pw as usize).min(w.saturating_sub(left)) {
                    // As many as it says there are.
                    let from = unsafe { *pixels.add(py * pw as usize + px) };
                    all[(top + py) * w + left + px] = from.map(|c| (c as f32 * painter.look.opacity) as u8);
                }
            }
        })?;
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_widget_can_be_previewed_however_it_is_aligned() {
        let mut config = Config { vitals: deskspace_core::config::Vital::ALL.into(), forecast: true, ..Default::default() };
        config.style = Look { italic: true, spacing: 0.1, border: 3.0, card: Card::Own([250, 240, 200]), ..Default::default() };
        for align in [Align::Left, Align::Center, Align::Right] {
            for kind in WidgetKind::ALL {
                config.aligns.insert(kind, align);
                let all = preview(&config, 0x4CC2FF, &[(kind, [0.0, 0.0, 300.0, 240.0])], 1.0, (300, 240)).unwrap();
                assert!(all.iter().filter(|p| p[3] > 60).count() > 60, "{kind:?} {align:?}");
            }
        }
    }

    #[test]
    fn a_centred_clock_has_as_much_air_on_both_sides() {
        let mut config = Config { clock_24h: true, ..Default::default() };
        config.style.shadow = 0.0;
        let mut air = |align| {
            config.aligns.insert(WidgetKind::Clock, align);
            let all = preview(&config, 0, &[(WidgetKind::Clock, [0.0, 0.0, 300.0, 92.0])], 1.0, (300, 92)).unwrap();
            let used = |x: &usize| (0..92).any(|y| all[y * 300 + x][3] > 60);
            ((0..300).position(|x| used(&x)).unwrap() as i32, (0..300).rev().position(|x| used(&x)).unwrap() as i32)
        };
        let (left, center, right) = (air(Align::Left), air(Align::Center), air(Align::Right));
        assert!(left.0 < 30 && left.1 > 80, "{left:?}");
        assert!((center.0 - center.1).abs() < 8 && center.0 > 40, "{center:?}");
        assert!(right.1 < 30 && right.0 > 80, "{right:?}");
    }
}
