//! What the widgets show.

use chrono::{DateTime, Local, NaiveDate};

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub title: String,
    pub location: String,
    pub start: DateTime<Local>,
    pub end: DateTime<Local>,
    pub all_day: bool,
    pub color: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    /// Percent of the limit used.
    pub used: u32,
    pub resets: Option<DateTime<Local>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    pub five_hours: Option<Limit>,
    pub week: Option<Limit>,
}

impl Limits {
    pub fn next_reset(&self) -> Option<DateTime<Local>> {
        [&self.five_hours, &self.week].into_iter().flatten().filter_map(|l| l.resets).min()
    }
}

#[derive(Default)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Cover art as a square of BGRA pixels.
    pub art: Option<(u32, Vec<u8>)>,
}

#[derive(Clone, Copy)]
pub enum Command {
    Previous,
    Toggle,
    Next,
}

#[derive(Debug, PartialEq)]
pub struct Weather {
    pub now: i32,
    pub high: i32,
    pub low: i32,
    pub sky: &'static str,
    pub day: bool,
    /// After today.
    pub next: Vec<Day>,
}

#[derive(Debug, PartialEq)]
pub struct Day {
    pub date: NaiveDate,
    pub code: u32,
    pub high: i32,
    pub low: i32,
}

/// WMO weather codes.
pub fn sky(code: u32) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Cloudy",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 | 80..=82 => "Rain",
        71..=77 | 85 | 86 => "Snow",
        95..=99 => "Thunderstorm",
        _ => "",
    }
}

/// Loads in percent, temperatures in °C, memory in GB. Only the rows asked for are filled in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vitals {
    pub cpu: u32,
    pub cpu_temp: Option<u32>,
    /// The busiest GPU's busiest part, as in Task Manager.
    pub gpu: u32,
    /// The warmest GPU that is doing something.
    pub gpu_temp: Option<u32>,
    pub used: f32,
    pub total: f32,
    pub disk: Option<Disk>,
    pub network: Option<Network>,
    pub battery: Option<Battery>,
}

/// The drive Windows is on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Disk {
    pub free_gb: u32,
    pub full: u32,
    /// None where Windows doesn't count it.
    pub busy: Option<u32>,
}

/// In KB a second, rounded so that small changes don't count as news.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Network {
    pub down: u32,
    pub up: u32,
    /// Both together, in percent of the most there was lately.
    pub busy: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Battery {
    pub level: u32,
    pub charging: bool,
    pub plugged: bool,
    /// Minutes, once Windows has a guess.
    pub left: Option<u32>,
}

/// The sound now, from bass to treble, each 0 to 1.
pub const BARS: usize = 32;
pub type Bars = [f32; BARS];
