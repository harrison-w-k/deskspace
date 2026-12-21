//! The calendar month, note, countdown and world clocks, and the parts of the vitals and weather that can be chosen.

use super::*;
use crate::data;
use chrono::{Datelike, NaiveDateTime, Offset, TimeZone};
use deskspace_core::{
    config::{Vital, WorldClock},
    place::{CELL, GRID_X, GRID_Y, HABIT_ROW, HABIT_WIDE, HABITS_Y, NOTE_MOST, WEEKS, habit_columns},
};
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
        WidgetKind::Habits => config.habits.is_empty(),
        _ => false,
    }
}

/// What a click on the habit tracker landed on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tap {
    Day(NaiveDate),
    Habit(i64),
}

/// The first day of the habit tracker's first column: the start of the week the year starts in.
fn first_day(today: NaiveDate) -> NaiveDate {
    let new_year = today.with_ordinal(1).unwrap_or(today);
    new_year - chrono::Days::new(((new_year.weekday().num_days_from_monday() + 7 - week_start()) % 7) as u64)
}

/// The day or habit at a point of the habit tracker, at 100% scaling.
pub fn habit_tap(config: &Config, today: NaiveDate, x: f32, y: f32) -> Option<Tap> {
    let (w, _) = deskspace_core::place::habits_size(config);
    if (GRID_Y..GRID_Y + 7.0 * CELL).contains(&y) && x >= GRID_X {
        let (column, row) = (((x - GRID_X) / CELL) as u32, ((y - GRID_Y) / CELL) as u32);
        let day = first_day(today) + chrono::Days::new((column * 7 + row) as u64);
        return (column < WEEKS && day.year() == today.year() && day <= today).then_some(Tap::Day(day));
    }
    if y < HABITS_Y || x < 18.0 {
        return None;
    }
    let columns = habit_columns(config);
    let column = ((x - 18.0) / HABIT_WIDE) as usize;
    if column >= columns || x > w {
        return None;
    }
    let i = ((y - HABITS_Y) / HABIT_ROW) as usize * columns + column;
    config.habits.get(i).map(|h| Tap::Habit(h.id))
}

/// How much of the time from `from` to `to` is left, in percent, and the days from today on.
fn left(now: NaiveDateTime, from: NaiveDate, to: NaiveDate) -> (u32, i64) {
    let start = |d: NaiveDate| d.and_hms_opt(0, 0, 0).unwrap_or_default();
    let (all, rest) = ((start(to) - start(from)).num_seconds().max(1), (start(to) - now).num_seconds().max(0));
    let percent = (100.0 * rest as f64 / all as f64).round() as u32;
    // Never none while some is left.
    (if rest > 0 { percent.max(1) } else { 0 }, (to - now.date()).num_days())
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
        let (today, accent) = (s.now.date_naive(), self.tone);
        let first = today.with_day(1).unwrap_or(today);
        let start = week_start();
        let (before, rows) = weeks(first, start);
        let [month, year] = ["%B", "%Y"].map(|f| today.format(f).to_string());
        self.pair((&month, 15.0, 0.95), (&year, 13.0, 0.74), 9.0, 22.0, w)?;
        let wide = (w - 24.0) / 7.0;
        let top = 54.0;
        let tall = ((h - top - 8.0) / rows as f32).min(34.0);
        let weekend = |column: u32| (column + start) % 7 >= 5;
        for i in 0..7 {
            let name = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"][((i + start) % 7) as usize];
            let at = (12.0 + wide * i as f32, 35.0, wide, 16.0);
            self.text(name, at, 11.0, WHITE, if weekend(i) { 0.62 } else { 0.76 }, Style::Center)?;
        }
        for day in first.iter_days().take_while(|d| d.month() == first.month()) {
            let cell = before + day.day0();
            let (x, y) = (12.0 + wide * (cell % 7) as f32, top + tall * (cell / 7) as f32);
            let (cx, cy) = (x + wide / 2.0, y + tall / 2.0);
            let (color, alpha) = if day == today {
                self.round((cx - 13.0, cy - 13.0, 26.0, 26.0), 13.0, accent, 1.0)?;
                (on_highlight(accent), 1.0)
            } else {
                (WHITE, if day < today { 0.62 } else if weekend(cell % 7) { 0.8 } else { 0.95 })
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

    /// Breaks a line where it gets wider than `width`.
    fn wrap(&self, line: &str, size: f32, width: f32) -> Result<Vec<String>> {
        let line = if self.look.capitals { line.to_uppercase() } else { line.into() };
        let wide: Vec<u16> = line.encode_utf16().collect();
        let mut lines = vec![DWRITE_LINE_METRICS::default(); wide.len() + 1];
        let mut count = 0;
        let all = self.layout(&line, (width, 1e6), size, Style::Normal)?;
        unsafe {
            all.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            // Or a word longer than a line would be cut off instead of broken.
            all.SetTrimming(&DWRITE_TRIMMING::default(), None)?;
            all.GetLineMetrics(Some(&mut lines), &mut count)?;
        }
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
            // Its mark goes where the text goes.
            let (before, room) = (r.x - 18.0, w - r.x - 16.0);
            let wide = before + self.width(&r.text, 14.0, Style::Normal)?.min(room);
            let by = (self.start(wide, 18.0, w) - 18.0).max(0.0);
            match r.mark {
                Mark::None => {}
                Mark::Point => self.round((20.0 + by, middle - 2.0, 4.0, 4.0), 2.0, self.tone, 1.0)?,
                Mark::Open => self.square((18.5 + by, middle - 6.5, 13.0, 13.0))?,
                Mark::Done => {
                    self.round((18.0 + by, middle - 7.0, 14.0, 14.0), 3.5, self.tone, 1.0)?;
                    self.icon("\u{E73E}", (18.0 + by, middle - 7.0, 14.0, 14.0), 10.0, on_highlight(self.tone), 1.0)?;
                }
            }
            let alpha = if r.done { 0.62 } else { 0.95 };
            self.text(&r.text, (r.x + by, r.y, room - by + 1.0, ROW), 14.0, WHITE, alpha, Style::Normal)?;
        }
        Ok(())
    }

    /// An empty box to tick.
    fn square(&self, at: Box4) -> Result<()> {
        unsafe { self.target.DrawRoundedRectangle(&rounded(at, 3.0), &self.brush(WHITE, 0.8)?, 1.4, None) };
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
        let wide = self.width(&large, size, Style::Light)?.ceil() + 4.0;
        let name = if c.name.trim().is_empty() { "Countdown" } else { c.name.trim() };
        let same_year = date.year() == today.year();
        let when = date.format(if same_year { "%a, %b %-d" } else { "%b %-d, %Y" }).to_string();
        let (top, low) = if detail.is_empty() { (25.0, 45.0) } else { (15.0, 54.0) };
        let lines = [
            (name, top, 14.0, 0.95, Style::Bold),
            (detail, 35.0, 13.0, 0.84, Style::Normal),
            (&when, low, 12.0, 0.72, Style::Normal),
        ];
        let by = self.beside(&lines, 18.0 + wide + 8.0, w)?;
        let alpha = if days < 0 { 0.7 } else { 0.96 };
        self.text(&large, (18.0 + by, 10.0, wide, 70.0), size, WHITE, alpha, Style::Light)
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
            let half = if s.config.clock_24h { 0.0 } else { 26.0 };
            let (room, end, bold, normal) = match self.align.get() {
                Align::Left => (w - 146.0, w - 18.0 - half, Style::Bold, Style::Normal),
                // Names end and times start at the same line in every row.
                Align::Center => (w / 2.0 - 16.0, w / 2.0 + 76.0, Style::RightBold, Style::Right),
                Align::Right => (w - 146.0, w - 18.0 - half, Style::RightBold, Style::Right),
            };
            self.text(name, (18.0, y + 2.0, room, 20.0), 14.0, WHITE, 0.95, bold)?;
            self.text(detail, (18.0, y + 20.0, room, 17.0), 12.0, WHITE, 0.74, normal)?;
            let Some((t, _)) = there else { continue };
            let time = t.format(if s.config.clock_24h { "%H:%M" } else { "%-I:%M" }).to_string();
            self.text(&time, (end - 90.0, y + 4.0, 90.0, 32.0), 24.0, WHITE, 0.95, Style::Right)?;
            if !s.config.clock_24h {
                self.text(&t.format("%p").to_string(), (end, y + 12.0, 26.0, 18.0), 11.0, WHITE, 0.74, Style::Right)?;
            }
        }
        Ok(())
    }

    pub(super) fn progress(&self, s: &Scene, w: f32) -> Result<()> {
        let (now, today) = (s.now.naive_local(), s.now.date_naive());
        let month = today.with_day(1).unwrap_or(today);
        let year = today.with_ordinal(1).unwrap_or(today);
        let parts = [
            (today.format("%B").to_string(), month, month.checked_add_months(chrono::Months::new(1))),
            (today.format("%Y").to_string(), year, year.with_year(year.year() + 1)),
        ];
        for (i, (name, from, to)) in parts.into_iter().enumerate() {
            let (percent, days) = left(now, from, to.unwrap_or(from));
            let y = 10.0 + 44.0 * i as f32;
            let days = if days == 1 { "1 day left".into() } else { format!("{days} days left") };
            self.pair((&name, 14.0, 0.95), (&format!("{}% done  ·  {days}", 100 - percent), 13.0, 0.84), y, 20.0, w)?;
            self.bar(y + 25.0, w, 100 - percent, self.tone)?;
        }
        Ok(())
    }

    /// Squares for days, as on GitHub, darker the fewer habits were done, and today's habits to tick below.
    pub(super) fn habits(&self, s: &Scene, w: f32) -> Result<()> {
        let c = s.config;
        if c.habits.is_empty() {
            return self.note("Habits", "Add some in DeskSpace", w);
        }
        self.clickable((0.0, 0.0, w, HABITS_Y + HABIT_ROW * c.habits.len() as f32))?;
        let today = s.now.date_naive();
        let done = |id: &i64, day: NaiveDate| s.data.done.get(id).is_some_and(|d| d.contains(&day.to_string()));
        let count = |day| c.habits.iter().filter(|h| done(&h.id, day)).count();
        let picked = s.data.habit_day.filter(|&d| d <= today).unwrap_or(today);
        let all = c.habits.len();
        let mut streak = 0;
        let mut day = if count(today) > 0 { today } else { today.pred_opt().unwrap_or(today) };
        while count(day) > 0 && streak < 10_000 {
            streak += 1;
            day = day.pred_opt().unwrap_or(day);
        }
        let mut told = if picked == today {
            format!("{} of {all} today", count(today))
        } else {
            format!("{}  ·  {} of {all}", picked.format("%a, %b %-d"), count(picked))
        };
        if picked == today && streak > 1 {
            told += &format!("  ·  {streak} day streak");
        }
        self.pair((&format!("Habits {}", today.year()), 14.0, 0.95), (&told, 13.0, 0.84), 8.0, 20.0, w)?;
        let (first, start) = (first_day(today), week_start());
        for row in [1, 3, 5] {
            let name = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][((row + start) % 7) as usize];
            self.text(name, (16.0, GRID_Y + CELL * row as f32 - 2.0, 26.0, 15.0), 10.0, WHITE, 0.7, Style::Normal)?;
        }
        for column in 0..WEEKS {
            let monday = first + chrono::Days::new(column as u64 * 7);
            // A month is named above the week its first day is in.
            if let Some(first) = (0..7).map(|r| monday + chrono::Days::new(r)).find(|d| d.day() == 1 && d.year() == today.year()) {
                let at = (GRID_X + CELL * column as f32, 29.0, 44.0, 15.0);
                self.text(&first.format("%b").to_string(), at, 10.0, WHITE, 0.7, Style::Normal)?;
            }
            for row in 0..7 {
                let day = monday + chrono::Days::new(row);
                if day.year() != today.year() {
                    continue;
                }
                let at = (GRID_X + CELL * column as f32, GRID_Y + CELL * row as f32, CELL - 3.0, CELL - 3.0);
                match count(day) {
                    _ if day > today => self.round(at, 2.5, WHITE, 0.05)?,
                    0 => self.round(at, 2.5, WHITE, 0.13)?,
                    n => {
                        let level = (4 * n).div_ceil(all).clamp(1, 4);
                        self.round(at, 2.5, self.tone, [0.4, 0.6, 0.8, 1.0][level - 1])?;
                    }
                }
                if day == picked && picked != today {
                    let ring = (at.0 - 1.0, at.1 - 1.0, at.2 + 2.0, at.3 + 2.0);
                    unsafe { self.target.DrawRoundedRectangle(&rounded(ring, 3.0), &self.brush(WHITE, 0.95)?, 1.4, None) };
                }
            }
        }
        let columns = habit_columns(c);
        let wide = HABIT_WIDE;
        for (i, habit) in c.habits.iter().enumerate() {
            let (x, y) = (18.0 + wide * (i % columns) as f32, HABITS_Y + HABIT_ROW * (i / columns) as f32);
            let middle = y + HABIT_ROW / 2.0;
            if done(&habit.id, picked) {
                self.round((x, middle - 7.0, 14.0, 14.0), 3.5, self.tone, 1.0)?;
                self.icon("\u{E73E}", (x, middle - 7.0, 14.0, 14.0), 10.0, on_highlight(self.tone), 1.0)?;
            } else {
                self.square((x + 0.5, middle - 6.5, 13.0, 13.0))?;
            }
            let alpha = if done(&habit.id, picked) { 0.7 } else { 0.95 };
            self.text(&habit.name, (x + 22.0, y, wide - 26.0, HABIT_ROW), 13.5, WHITE, alpha, Style::Normal)?;
        }
        Ok(())
    }

    pub(super) fn vitals(&self, v: &Vitals, s: &Scene, w: f32) -> Result<()> {
        let with = |load, temp: Option<u32>| match temp {
            Some(t) => format!("{load}%  ·  {t}°C"),
            None => format!("{load}%"),
        };
        for (i, row) in s.config.vitals.iter().enumerate() {
            let tone = |percent| if percent >= 90 { NEARLY_OUT } else { self.tone };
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
                    ("Network", speeds(n.down, n.up), n.busy, self.tone)
                }
                Vital::Battery => {
                    let b = v.battery.unwrap_or_default();
                    let color = if b.level <= 20 && !b.plugged { NEARLY_OUT } else { CHARGED };
                    ("Battery", v.battery.map_or("None".into(), charge), b.level, color)
                }
            };
            let y = 8.0 + 37.0 * i as f32;
            self.pair((name, 14.0, 0.95), (&value, 14.0, 0.95), y, 20.0, w)?;
            self.bar(y + 23.0, w, percent, color)?;
        }
        Ok(())
    }

    /// What the phone sent, side by side: a number with what it is under it.
    pub(super) fn health(&self, h: &deskspace_core::config::Health, w: f32) -> Result<()> {
        let sleep = h.sleep.map(|s| ((s * 60.0).round() as u32, "asleep")).map(|(m, n)| (format!("{}h {:02}m", m / 60, m % 60), n));
        let steps = h.steps.map(|n| (thousands(n), "steps"));
        let parts: Vec<_> =
            [sleep, steps, h.rest.map(|n| (n.to_string(), "resting bpm")), h.hrv.map(|n| (n.to_string(), "HRV ms"))].into_iter().flatten().collect();
        let wide = (w - 24.0) / parts.len().max(1) as f32;
        for (i, (value, name)) in parts.iter().enumerate() {
            let at = |y: f32, h: f32| (12.0 + wide * i as f32, y, wide, h);
            self.text(value, at(38.0, 28.0), 20.0, WHITE, 0.95, Style::Center)?;
            self.text(name, at(66.0, 18.0), 12.0, WHITE, 0.74, Style::Center)?;
        }
        Ok(())
    }

    pub(super) fn forecast(&self, days: &[data::Day], w: f32) -> Result<()> {
        let wide = (w - 24.0) / 4.0;
        for (i, d) in days.iter().take(4).enumerate() {
            let row = |y: f32, h: f32| (12.0 + wide * i as f32, y, wide, h);
            self.text(&d.date.format("%a").to_string(), row(86.0, 18.0), 12.0, WHITE, 0.76, Style::Center)?;
            self.sky(data::sky(d.code), (12.0 + wide * (i as f32 + 0.5) - 14.0, 106.0), 28.0, false)?;
            self.text(&format!("{}°", d.high), row(140.0, 18.0), 14.0, WHITE, 0.95, Style::Center)?;
            self.text(&format!("{}°", d.low), row(157.0, 18.0), 12.0, WHITE, 0.74, Style::Center)?;
        }
        Ok(())
    }
}

/// "8,123"
fn thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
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

fn charge(b: data::Battery) -> String {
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
    use crate::data::{Battery, Day, Disk, Network, Weather};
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
    fn what_is_left_counts_down() {
        let at = |m, d, h| NaiveDate::from_ymd_opt(2026, m, d).unwrap().and_hms_opt(h, 0, 0).unwrap();
        let day = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        let next_year = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        assert_eq!(left(at(12, 20, 0), day(12, 1), next_year), (39, 12));
        assert_eq!(left(at(12, 20, 0), day(1, 1), next_year), (3, 12));
        assert_eq!(left(at(12, 31, 23), day(12, 1), next_year), (1, 1));
        assert_eq!(left(at(1, 1, 0), day(1, 1), next_year), (100, 365));
    }

    #[test]
    fn big_numbers_get_commas() {
        let all: Vec<_> = [0, 999, 1000, 8123, 123_456, 1_000_000].map(thousands).into();
        assert_eq!(all, ["0", "999", "1,000", "8,123", "123,456", "1,000,000"]);
    }

    #[test]
    fn a_tap_finds_its_day_and_habit() {
        use deskspace_core::config::Habit;
        let habit = |id, name: &str| Habit { id, name: name.into() };
        let c = Config { habits: vec![habit(7, "Read"), habit(9, "Run")], ..Default::default() };
        let today = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let first = first_day(today);
        assert!(first <= NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() && first.year() >= 2025);
        // The first column holds New Year's Day, and only the days of this year answer.
        let column = |c0: f32| -> Vec<Tap> {
            (0..7).filter_map(|r| habit_tap(&c, today, GRID_X + CELL * c0 + 5.0, GRID_Y + CELL * r as f32 + 5.0)).collect()
        };
        let new_year = Tap::Day(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
        assert!(column(0.0).contains(&new_year) && column(0.0).iter().all(|t| matches!(t, Tap::Day(d) if d.year() == 2026)));
        let weeks = (0..WEEKS).filter(|&k| column(k as f32).contains(&Tap::Day(today))).count();
        assert_eq!(weeks, 1);
        assert!((0..WEEKS).all(|k| column(k as f32).iter().all(|t| matches!(t, Tap::Day(d) if *d <= today))));
        assert_eq!(habit_tap(&c, today, 40.0, HABITS_Y + 10.0), Some(Tap::Habit(7)));
        assert_eq!(habit_tap(&c, today, 40.0 + HABIT_WIDE, HABITS_Y + 10.0), Some(Tap::Habit(9)));
        assert_eq!(habit_tap(&c, today, 40.0, HABITS_Y + HABIT_ROW + 10.0), None);
        assert_eq!(habit_tap(&c, today, 40.0, HABITS_Y + 3.0 * HABIT_ROW), None);
        assert_eq!(habit_tap(&c, today, 10.0, 10.0), None);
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
        let painter = Painter::new(&look, 0x4CC2FF).unwrap();
        let date = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let day = |d, code, high, low| Day { date: date(d), code, high, low };
        let next = vec![day(19, 0, 64, 48), day(20, 2, 61, 47), day(21, 63, 104, 88), day(22, 95, 52, -3)];
        let weather = Weather { now: 62, high: 66, low: 50, sky: "Partly cloudy", day: true, next };
        let mut data = Data {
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
        let habit = |id, name: &str| deskspace_core::config::Habit { id, name: name.into() };
        let habits = Config { habits: vec![habit(1, "Exercise"), habit(2, "Read"), habit(3, "Drink water")], ..full.clone() };
        let phoned = Config { phone: Some("k3y".into()), ..full.clone() };
        data.phone_listening = true;
        data.health = Some(deskspace_core::config::Health { sleep: Some(7.4), steps: Some(8123), rest: Some(54), hrv: Some(62), at: now.timestamp() - 1800 });
        let day = now.date_naive();
        data.done = (1..4).map(|id| (id, (0..120).filter(|d| (d * 7 + id * 3) % 5 < 3 + id % 2).map(|d| (day - chrono::Days::new(d as u64)).to_string()).collect())).collect();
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
            vec![(&habits, K::Progress), (&phoned, K::Health), (&none, K::Habits), (&habits, K::Habits)],
        ];
        // The habit tracker is wider than a column, so each half has room for it at its right.
        let (w, h) = (2 * columns.len() * 540 + 1600, 1560);
        let shade = |i| if i % w < w / 2 { [235, 225, 170, 255] } else { [30, 18, 12, 255] };
        let mut sheet: Vec<[u8; 4]> = (0..w * h).map(shade).collect();
        for (column, widgets) in columns.iter().chain(&columns).enumerate() {
            let mut y = 20;
            for &(config, kind) in widgets {
                data.note_height = painter.note_height(&config.note);
                let scene = Scene { config, data: &data, now, goodnight: false, seconds: false, align: Align::Left, loose: false, picked: false };
                let draw = |_: HDC, (pw, ph): (i32, i32), pixels: *const [u8; 4]| {
                    for i in 0..(pw * ph) as usize {
                        let (px, left) = (unsafe { *pixels.add(i) }, column * 540 + (column / columns.len()) * 800 + i % pw as usize);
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
        write_png(file.as_ref(), w as u32, h as u32, w as u32 * 4, sheet.as_flattened()).unwrap();
    }
}
