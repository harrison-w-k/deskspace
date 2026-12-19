//! The calendar month, note, countdown and world clocks, and the parts of the vitals and weather that can be chosen.

use super::*;
use crate::weather;
use chrono::{Datelike, NaiveDateTime, Offset, TimeZone};
use deskspace_core::{config::{Vital, WorldClock}, place::NOTE_MOST};
use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IFIRSTDAYOFWEEK, LOCALE_RETURN_NUMBER};

/// Nearly white and nearly black, for text on the highlight colour. Pure white would become the chosen ink.
const ON_DARK: u32 = 0xFEFEFE;
const ON_BRIGHT: u32 = 0x101418;

/// A row of the note, and the empty space above and below them all.
const ROW: f32 = 20.0;
const EDGE: f32 = 12.0;

/// Whether one of the widgets in this file has nothing to show yet.
pub fn unset(config: &Config, kind: WidgetKind) -> bool {
    match kind {
        WidgetKind::Vitals => config.vitals.is_empty(),
        WidgetKind::Note => config.note.trim().is_empty(),
        WidgetKind::Countdown => countdown_date(config).is_none(),
        WidgetKind::World => config.world.is_empty(),
        _ => false,
    }
}

fn countdown_date(config: &Config) -> Option<NaiveDate> {
    config.countdown.as_ref()?.date.trim().parse().ok()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mark {
    None,
    Point,
    Open,
    Done,
}

/// What a line of the note starts with, and the rest of it.
fn mark(line: &str) -> (Mark, &str) {
    let line = line.trim();
    let item = line.strip_prefix("- ").map(str::trim_start);
    let boxes = [("[ ]", Mark::Open), ("[]", Mark::Open), ("[x]", Mark::Done), ("[X]", Mark::Done)];
    match boxes.into_iter().find_map(|(b, m)| Some((m, item.unwrap_or(line).strip_prefix(b)?))) {
        Some((m, rest)) => (m, rest.trim_start()),
        None => item.map_or((Mark::None, line), |rest| (Mark::Point, rest)),
    }
}

struct NoteRow {
    /// Only on the first row of a wrapped line.
    mark: Mark,
    done: bool,
    x: f32,
    y: f32,
    text: String,
}

/// What a clock elsewhere shows, and how that differs from here: "+16h, tomorrow".
fn elsewhere<T: TimeZone>(now: &DateTime<T>, zone: &str) -> Option<(NaiveDateTime, String)> {
    let there = now.with_timezone(&zone.trim().parse::<chrono_tz::Tz>().ok()?);
    let minutes = (there.offset().fix().local_minus_utc() - now.offset().fix().local_minus_utc()) / 60;
    let sign = if minutes < 0 { '\u{2212}' } else { '+' };
    let away = match (minutes.abs() / 60, minutes.abs() % 60) {
        (0, 0) => "Same time".into(),
        (h, 0) => format!("{sign}{h}h"),
        (0, m) => format!("{sign}{m}m"),
        (h, m) => format!("{sign}{h}h {m}m"),
    };
    let day = match (there.date_naive() - now.date_naive()).num_days() {
        0 => "",
        1.. => ", tomorrow",
        _ => ", yesterday",
    };
    Some((there.naive_local(), away + day))
}

/// Days from Monday to the day weeks start with here.
fn week_start() -> u32 {
    let mut day = [0u16; 2]; // asked for as a number, it comes as 32 bits
    unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_IFIRSTDAYOFWEEK | LOCALE_RETURN_NUMBER, Some(&mut day)) };
    day[0] as u32 % 7
}

/// How many cells of the first week are before the first of the month, and how many weeks it takes.
fn weeks(first: NaiveDate, start: u32) -> (u32, u32) {
    let before = (first.weekday().num_days_from_monday() + 7 - start) % 7;
    (before, (before + first.num_days_in_month() as u32).div_ceil(7))
}

fn on_highlight(color: u32) -> u32 {
    let [_, r, g, b] = color.to_be_bytes().map(|c| c as f32);
    if 0.2126 * r + 0.7152 * g + 0.0722 * b > 150.0 { ON_BRIGHT } else { ON_DARK }
}

impl Painter {
    pub(super) fn month(&self, s: &Scene, w: f32, h: f32) -> Result<()> {
        let (today, accent) = (s.now.date_naive(), s.data.accent);
        let first = today.with_day(1).unwrap_or(today);
        let start = week_start();
        let (before, rows) = weeks(first, start);
        self.text(&today.format("%B").to_string(), (18.0, 9.0, 150.0, 22.0), 15.0, WHITE, 0.95, Style::Bold)?;
        self.text(&today.format("%Y").to_string(), (w - 88.0, 9.0, 70.0, 22.0), 13.0, WHITE, 0.6, Style::Right)?;
        let wide = (w - 24.0) / 7.0;
        let top = 54.0;
        let tall = ((h - top - 8.0) / rows as f32).min(34.0);
        let weekend = |column: u32| (column + start) % 7 >= 5;
        for i in 0..7 {
            let name = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"][((i + start) % 7) as usize];
            let at = (12.0 + wide * i as f32, 35.0, wide, 16.0);
            self.text(name, at, 11.0, WHITE, if weekend(i) { 0.45 } else { 0.6 }, Style::Center)?;
        }
        for day in first.iter_days().take_while(|d| d.month() == first.month()) {
            let cell = before + day.day0();
            let (x, y) = (12.0 + wide * (cell % 7) as f32, top + tall * (cell / 7) as f32);
            let (cx, cy) = (x + wide / 2.0, y + tall / 2.0);
            let (color, alpha) = if day == today {
                self.round((cx - 13.0, cy - 13.0, 26.0, 26.0), 13.0, accent, 1.0)?;
                (on_highlight(accent), 1.0)
            } else {
                (WHITE, if day < today { 0.5 } else if weekend(cell % 7) { 0.75 } else { 0.95 })
            };
            let busy = s.data.busy.contains(&day);
            let up = if busy { 2.0 } else { 0.0 };
            self.text(&day.day().to_string(), (x, cy - 9.0 - up, wide, 18.0), 13.0, color, alpha, Style::Center)?;
            if busy {
                let dot = if day == today { color } else { accent };
                self.round((cx - 1.5, cy + 6.5, 3.0, 3.0), 1.5, dot, if day < today { 0.6 } else { 1.0 })?;
            }
        }
        Ok(())
    }

    /// Text as `text` would draw it, to measure. `large` is for `Style::Light`.
    fn layout(&self, text: &[u16], large: bool, size: f32, width: f32) -> Result<IDWriteTextLayout> {
        let weight = match self.weight {
            Weight::Mixed if !large => DWRITE_FONT_WEIGHT_NORMAL,
            Weight::Light | Weight::Mixed => DWRITE_FONT_WEIGHT_LIGHT,
            Weight::Bold => DWRITE_FONT_WEIGHT_BOLD,
        };
        unsafe {
            let (style, stretch) = (DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL);
            let font = PCWSTR(self.fonts[large as usize].as_ptr());
            let format = self.write.CreateTextFormat(font, None, weight, style, stretch, size, w!("en-us"))?;
            self.write.CreateTextLayout(text, &format, width, 1e6)
        }
    }

    /// Breaks a line where it gets wider than `width`.
    fn wrap(&self, line: &str, size: f32, width: f32) -> Result<Vec<String>> {
        let line = if self.capitals { line.to_uppercase() } else { line.into() };
        let wide: Vec<u16> = line.encode_utf16().collect();
        let mut lines = vec![DWRITE_LINE_METRICS::default(); wide.len() + 1];
        let mut count = 0;
        unsafe { self.layout(&wide, false, size, width)?.GetLineMetrics(Some(&mut lines), &mut count)? };
        let mut rest = &wide[..];
        let next = |l: &DWRITE_LINE_METRICS| {
            let (now, after) = rest.split_at((l.length as usize).min(rest.len()));
            rest = after;
            String::from_utf16_lossy(now).trim_end().to_string()
        };
        Ok(lines[..(count as usize).min(lines.len())].iter().map(next).collect())
    }

    fn note_rows(&self, note: &str) -> Result<(Vec<NoteRow>, f32)> {
        let (mut rows, mut y): (Vec<NoteRow>, f32) = (vec![], EDGE);
        // Far more than fits, so a whole book pasted in costs nothing.
        for line in note.trim().lines().take(50) {
            let (mark, text) = mark(line);
            if text.is_empty() && mark == Mark::None {
                y += ROW / 2.0;
                continue;
            }
            let x = match mark {
                Mark::None => 18.0,
                Mark::Point => 32.0,
                Mark::Open | Mark::Done => 42.0,
            };
            let text: String = text.chars().take(1000).collect();
            for (i, text) in self.wrap(&text, 14.0, 300.0 - 22.0 - x)?.into_iter().enumerate() {
                if y + ROW > NOTE_MOST - EDGE {
                    if let Some(last) = rows.last_mut() {
                        last.text += "\u{2026}";
                        y = last.y + ROW;
                    }
                    return Ok((rows, y + EDGE));
                }
                rows.push(NoteRow { mark: if i == 0 { mark } else { Mark::None }, done: mark == Mark::Done, x, y, text });
                y += ROW;
            }
        }
        Ok((rows, y + EDGE))
    }

    /// At 100% scaling, for `Data`.
    pub fn note_height(&self, note: &str) -> f32 {
        self.note_rows(note).map_or(52.0, |(_, h)| h)
    }

    pub(super) fn jotting(&self, s: &Scene, w: f32) -> Result<()> {
        if unset(s.config, WidgetKind::Note) {
            return self.note("Note", "Write it in DeskSpace", w);
        }
        for r in self.note_rows(&s.config.note)?.0 {
            let middle = r.y + ROW / 2.0;
            match r.mark {
                Mark::None => {}
                Mark::Point => self.round((20.0, middle - 2.0, 4.0, 4.0), 2.0, s.data.accent, 1.0)?,
                Mark::Open => self.square((18.5, middle - 6.5, 13.0, 13.0))?,
                Mark::Done => {
                    self.round((18.0, middle - 7.0, 14.0, 14.0), 3.5, s.data.accent, 1.0)?;
                    self.icon("\u{E73E}", (18.0, middle - 7.0, 14.0, 14.0), 10.0, on_highlight(s.data.accent), 1.0)?;
                }
            }
            let alpha = if r.done { 0.5 } else { 0.95 };
            self.text(&r.text, (r.x, r.y, w - r.x - 16.0, ROW), 14.0, WHITE, alpha, Style::Normal)?;
        }
        Ok(())
    }

    /// An empty box to tick.
    fn square(&self, at: Box4) -> Result<()> {
        unsafe {
            for (color, alpha, thick) in [(0, 0.3, 3.5), (self.ink, 0.8, 1.4)] {
                let brush = self.target.CreateSolidColorBrush(&rgb(color, alpha), None)?;
                self.target.DrawRoundedRectangle(&rounded(at, 3.0), &brush, thick, None);
            }
        }
        Ok(())
    }

    pub(super) fn countdown(&self, s: &Scene, w: f32) -> Result<()> {
        let (Some(c), Some(date)) = (&s.config.countdown, countdown_date(s.config)) else {
            return self.note("Countdown", "Pick a date in DeskSpace", w);
        };
        let today = s.now.date_naive();
        let days = (date - today).num_days();
        let (large, detail) = match days {
            0 => ("Today".to_string(), ""),
            1 => ("1".into(), "day to go"),
            -1 => ("1".into(), "day ago"),
            2.. => (days.to_string(), "days to go"),
            _ => ((-days).to_string(), "days ago"),
        };
        let size = if large.len() > 3 { 38.0 } else { 52.0 };
        let large = if self.capitals { large.to_uppercase() } else { large };
        let mut is = DWRITE_TEXT_METRICS::default();
        unsafe { self.layout(&large.encode_utf16().collect::<Vec<_>>(), true, size, 1e6)?.GetMetrics(&mut is)? };
        let wide = is.width.ceil() + 4.0;
        let alpha = if days < 0 { 0.7 } else { 0.96 };
        self.text(&large, (18.0, 10.0, wide, 70.0), size, WHITE, alpha, Style::Light)?;
        let x = 18.0 + wide + 8.0;
        let right = |y: f32| (x, y, w - 18.0 - x, 20.0);
        let name = if c.name.trim().is_empty() { "Countdown" } else { c.name.trim() };
        let same_year = date.year() == today.year();
        let when = date.format(if same_year { "%a, %b %-d" } else { "%b %-d, %Y" }).to_string();
        let y = if detail.is_empty() { 25.0 } else { 15.0 };
        self.text(name, right(y), 14.0, WHITE, 0.95, Style::RightBold)?;
        if !detail.is_empty() {
            self.text(detail, right(35.0), 13.0, WHITE, 0.7, Style::Right)?;
        }
        self.text(&when, right(if detail.is_empty() { 45.0 } else { 54.0 }), 12.0, WHITE, 0.55, Style::Right)
    }

    pub(super) fn world(&self, s: &Scene, w: f32) -> Result<()> {
        if s.config.world.is_empty() {
            return self.note("World", "Add clocks in DeskSpace", w);
        }
        for (i, WorldClock { name, zone }) in s.config.world.iter().take(6).enumerate() {
            let y = 6.0 + 40.0 * i as f32;
            let there = elsewhere(&s.now, zone);
            let city = zone.rsplit('/').next().unwrap_or_default().replace('_', " ");
            let name = if name.trim().is_empty() { &city } else { name.trim() };
            let detail = there.as_ref().map_or("Unknown time zone", |t| &t.1);
            self.text(name, (18.0, y + 2.0, w - 146.0, 20.0), 14.0, WHITE, 0.95, Style::Bold)?;
            self.text(detail, (18.0, y + 20.0, w - 146.0, 17.0), 12.0, WHITE, 0.6, Style::Normal)?;
            let Some((t, _)) = there else { continue };
            let end = w - 18.0 - if s.config.clock_24h { 0.0 } else { 26.0 };
            let time = t.format(if s.config.clock_24h { "%H:%M" } else { "%-I:%M" }).to_string();
            self.text(&time, (end - 90.0, y + 4.0, 90.0, 32.0), 24.0, WHITE, 0.95, Style::Right)?;
            if !s.config.clock_24h {
                self.text(&t.format("%p").to_string(), (end, y + 12.0, 26.0, 18.0), 11.0, WHITE, 0.6, Style::Right)?;
            }
        }
        Ok(())
    }

    pub(super) fn vitals(&self, v: &Vitals, s: &Scene, w: f32) -> Result<()> {
        let with = |load, temp: Option<u32>| match temp {
            Some(t) => format!("{load}%  ·  {t}°C"),
            None => format!("{load}%"),
        };
        for (i, row) in s.config.vitals.iter().enumerate() {
            let tone = |percent| if percent >= 90 { NEARLY_OUT } else { s.data.accent };
            let (name, value, percent, color) = match row {
                Vital::Processor => ("Processor", with(v.cpu, v.cpu_temp), v.cpu, tone(v.cpu)),
                Vital::Graphics => ("Graphics", with(v.gpu, v.gpu_temp), v.gpu, tone(v.gpu)),
                Vital::Memory => {
                    let full = (100.0 * v.used / v.total.max(1.0)) as u32;
                    ("Memory", format!("{:.1} of {:.0} GB", v.used, v.total), full, tone(full))
                }
                Vital::Disk => {
                    let d = v.disk.unwrap_or_default();
                    let free = match d.free_gb {
                        _ if v.disk.is_none() => String::new(),
                        gb @ 1000.. => format!("{:.1} TB free", gb as f32 / 1024.0),
                        gb => format!("{gb} GB free"),
                    };
                    let busy = d.busy.map(|b| format!("{b}% busy  ·  ")).unwrap_or_default();
                    ("Disk", busy + &free, d.full, tone(d.full))
                }
                Vital::Network => {
                    let n = v.network.unwrap_or_default();
                    ("Network", speeds(n.down, n.up), n.busy, s.data.accent)
                }
                Vital::Battery => {
                    let b = v.battery.unwrap_or_default();
                    let color = if b.level <= 20 && !b.plugged { NEARLY_OUT } else { CHARGED };
                    ("Battery", v.battery.map_or("None".into(), charge), b.level, color)
                }
            };
            let y = 8.0 + 37.0 * i as f32;
            // The last three say more, and have short names.
            let x = if *row >= Vital::Disk { 88.0 } else { 128.0 };
            self.text(name, (18.0, y, x - 18.0, 20.0), 14.0, WHITE, 0.95, Style::Bold)?;
            self.text(&value, (x, y, w - 18.0 - x, 20.0), 14.0, WHITE, 0.95, Style::Right)?;
            self.bar(y + 23.0, w, percent, color)?;
        }
        Ok(())
    }

    pub(super) fn forecast(&self, days: &[weather::Day], w: f32) -> Result<()> {
        let wide = (w - 24.0) / 4.0;
        for (i, d) in days.iter().take(4).enumerate() {
            let row = |y: f32, h: f32| (12.0 + wide * i as f32, y, wide, h);
            self.text(&d.date.format("%a").to_string(), row(86.0, 18.0), 12.0, WHITE, 0.65, Style::Center)?;
            self.icon(weather::icon(d.code, true), row(104.0, 34.0), 24.0, WHITE, 0.95)?;
            self.text(&format!("{}°", d.high), row(140.0, 18.0), 14.0, WHITE, 0.95, Style::Center)?;
            self.text(&format!("{}°", d.low), row(157.0, 18.0), 12.0, WHITE, 0.6, Style::Center)?;
        }
        Ok(())
    }
}

/// Both in the unit that suits the larger one: "↓ 12  ↑ 0.4 MB/s"
fn speeds(down: u32, up: u32) -> String {
    let of = |kb: u32| match down.max(up) {
        ..1000 => kb.to_string(),
        _ if kb >= 10_000 => (kb / 1000).to_string(),
        _ => format!("{:.1}", kb as f32 / 1000.0),
    };
    format!("↓ {}  ↑ {} {}", of(down), of(up), if down.max(up) < 1000 { "KB/s" } else { "MB/s" })
}

fn charge(b: crate::vitals::Battery) -> String {
    let more = match b.left {
        _ if b.charging => "charging".into(),
        _ if b.plugged => "plugged in".into(),
        Some(m @ ..60) => format!("{m}m left"),
        Some(m) => format!("{}h {}m left", m / 60, m % 60),
        None => return format!("{}%", b.level),
    };
    format!("{}%  ·  {more}", b.level)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        vitals::{Battery, Disk, Network},
        weather::{Day, Weather},
    };
    use chrono_tz::America::Los_Angeles;
    use deskspace_core::{
        Px,
        config::{City, Countdown},
    };
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    #[test]
    fn other_places_follow_their_own_clock_changes() {
        let away = |m, d, h, zone| {
            let (t, away) = elsewhere(&Los_Angeles.with_ymd_and_hms(2026, m, d, h, 30, 0).unwrap(), zone)?;
            Some(format!("{} {away}", t.format("%H:%M")))
        };
        assert_eq!(away(12, 19, 3, "Asia/Seoul").unwrap(), "20:30 +17h");
        assert_eq!(away(7, 19, 9, "Asia/Seoul").unwrap(), "01:30 +16h, tomorrow");
        // In between, only one of the two has changed its clocks.
        assert_eq!(away(3, 15, 9, "Europe/London").unwrap(), "16:30 +7h");
        assert_eq!(away(12, 19, 9, "Asia/Kolkata").unwrap(), "23:00 +13h 30m");
        assert_eq!(away(12, 19, 1, " Pacific/Honolulu").unwrap(), "23:30 \u{2212}2h, yesterday");
        assert_eq!(away(12, 19, 1, "America/Vancouver").unwrap(), "01:30 Same time");
        assert_eq!(away(12, 19, 1, "Mars/Base"), None);
    }

    #[test]
    fn months_start_on_the_right_weekday() {
        let of = |y, m, start| weeks(NaiveDate::from_ymd_opt(y, m, 1).unwrap(), start);
        assert_eq!(of(2026, 12, 6), (2, 5)); // a Tuesday, weeks from Sunday
        assert_eq!(of(2026, 12, 0), (1, 5));
        assert_eq!(of(2026, 2, 6), (0, 4));
        assert_eq!(of(2026, 8, 6), (6, 6));
        assert!(week_start() < 7);
    }

    #[test]
    fn note_lines_become_a_checklist() {
        let read = ["milk", "- milk", "[ ] milk", "- [x] milk", "[X]milk", "-5 outside", "  "].map(mark);
        use Mark::*;
        let are = [(None, "milk"), (Point, "milk"), (Open, "milk"), (Done, "milk"), (Done, "milk")];
        assert_eq!(read[..5], are);
        assert_eq!(read[5..], [(None, "-5 outside"), (None, "")]);
    }

    #[test]
    fn notes_wrap_and_stop_at_the_most() {
        let p = Painter::new(&Look::default(), 0).unwrap();
        assert_eq!(p.note_height("one"), 44.0);
        assert_eq!(p.note_height("one\n\n- two"), 74.0);
        assert!(p.note_height("a line that is certainly too long to fit into the width of one widget") > 60.0);
        let (rows, h) = p.note_rows(&"word ".repeat(500)).unwrap();
        assert!(h <= NOTE_MOST && rows.len() == 12 && rows[11].text.ends_with('\u{2026}'), "{h}");
        assert!(p.note_rows(&"x".repeat(300)).unwrap().0.len() > 5, "even one endless word is broken");
    }

    #[test]
    fn numbers_read_naturally() {
        assert_eq!(speeds(0, 0), "↓ 0  ↑ 0 KB/s");
        assert_eq!(speeds(340, 12), "↓ 340  ↑ 12 KB/s");
        assert_eq!(speeds(12_000, 400), "↓ 12  ↑ 0.4 MB/s");
        let b = Battery { level: 82, left: Some(190), ..Default::default() };
        assert_eq!(charge(b), "82%  ·  3h 10m left");
        assert_eq!(charge(Battery { charging: true, plugged: true, ..b }), "82%  ·  charging");
        assert_eq!(charge(Battery { left: None, ..b }), "82%");
    }

    /// What this file draws, over a bright and a dark picture:
    /// `DESKSPACE_OUT=file.png cargo test -p deskspace extras_sheet -- --ignored`
    #[test]
    #[ignore]
    fn extras_sheet() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let look = std::env::var("DESKSPACE_STYLE").map_or_else(|_| Look::default(), |s| serde_json::from_str(&s).unwrap());
        let now = Local.with_ymd_and_hms(2026, 12, 18, 15, 20, 0).unwrap();
        let painter = Painter::new(&look, accent()).unwrap();
        let date = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let day = |d, code, high, low| Day { date: date(d), code, high, low };
        let next = vec![day(19, 0, 64, 48), day(20, 2, 61, 47), day(21, 63, 104, 88), day(22, 95, 52, -3)];
        let weather = Weather { now: 62, high: 66, low: 50, sky: "Partly cloudy", code: 2, day: true, next };
        let mut data = Data {
            accent: accent(),
            busy: [1, 3, 8, 10, 15, 17, 18, 20, 21, 23, 31].map(date).into(),
            weather: Some(Ok(weather)),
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
        };
        let clock = |name: &str, zone: &str| WorldClock { name: name.into(), zone: zone.into() };
        let countdown = |name: &str, date: &str| Some(Countdown { name: name.into(), date: date.into() });
        let full = Config {
            city: Some(City { name: "Springfield".into(), lat: 0.0, lon: 0.0 }),
            forecast: true,
            vitals: Vital::ALL.into(),
            note: "Weekend\n- Call home before Sunday dinner, and ask about the flight\n[ ] Laundry\n\
                [x] Finish problem set 9\n\nA thought is only worth something once it has been written down."
                .into(),
            countdown: countdown("Winter break", "2027-01-31"),
            world: vec![
                clock("Seoul", "Asia/Seoul"),
                clock("", "America/New_York"),
                clock("Honolulu, where it is warm", "Pacific/Honolulu"),
                clock("Base", "Mars/Base"),
            ],
            ..Default::default()
        };
        let today = Config {
            countdown: countdown("Graduation from university at last", "2027-06-12"),
            note: "word ".repeat(200),
            clock_24h: true,
            ..full.clone()
        };
        let past = Config { countdown: countdown("Moved in", "2024-03-01"), clock_24h: true, ..Default::default() };
        let none = Config { vitals: Default::default(), ..Default::default() };
        let m = Monitor {
            key: String::new(),
            name: String::new(),
            path: String::new(),
            px: Px { x: 0, y: 0, w: 2560, h: 1600 },
            mm: Default::default(),
            angle: Default::default(),
            primary: true,
            scale: 1.75,
        };
        use WidgetKind as K;
        let columns = [
            vec![(&full, K::Month), (&full, K::Note), (&full, K::Countdown), (&full, K::Weather)],
            vec![(&full, K::Vitals), (&full, K::World), (&today, K::Countdown), (&past, K::Countdown), (&past, K::Vitals)],
            vec![
                (&today, K::Note),
                (&today, K::World),
                (&none, K::Countdown),
                (&none, K::Note),
                (&none, K::World),
                (&none, K::Weather),
                (&none, K::Vitals),
            ],
        ];
        let (w, h) = (2 * columns.len() * 540, 1560);
        let shade = |i| if i % w < w / 2 { [235, 225, 170, 255] } else { [30, 18, 12, 255] };
        let mut sheet: Vec<[u8; 4]> = (0..w * h).map(shade).collect();
        for (column, widgets) in columns.iter().chain(&columns).enumerate() {
            let mut y = 20;
            for &(config, kind) in widgets {
                data.note_height = painter.note_height(&config.note);
                let scene = Scene { config, data: &data, now, goodnight: false };
                let draw = |_: HDC, (pw, ph): (i32, i32), pixels: *const [u8; 4]| {
                    for i in 0..(pw * ph) as usize {
                        let (px, left) = (unsafe { *pixels.add(i) }, column * 540 + i % pw as usize);
                        let to = (y + i / pw as usize) * w + left;
                        for c in 0..3 {
                            sheet[to][c] = px[c] + (sheet[to][c] as u32 * (255 - px[3] as u32) / 255) as u8;
                        }
                    }
                    y += ph as usize + 20;
                };
                painter.draw(kind, &m, &scene, draw).unwrap();
            }
        }
        let file = std::env::var("DESKSPACE_OUT").expect("set DESKSPACE_OUT");
        crate::still::write_png(file.as_ref(), w as u32, h as u32, w as u32 * 4, sheet.as_flattened()).unwrap();
    }
}
