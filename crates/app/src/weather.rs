//! Current weather from Open-Meteo, which needs no account or key.

use chrono::NaiveDate;
use deskspace_core::{config::City, http};
use serde::Deserialize;

#[derive(Debug, PartialEq)]
pub struct Weather {
    pub now: i32,
    pub high: i32,
    pub low: i32,
    pub sky: &'static str,
    /// For `icon`.
    pub code: u32,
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

#[derive(Deserialize)]
struct Reply {
    current: Current,
    daily: Daily,
}
#[derive(Deserialize)]
struct Current {
    temperature_2m: f64,
    weather_code: u32,
    is_day: u8,
}
#[derive(Deserialize)]
struct Daily {
    time: Vec<NaiveDate>,
    weather_code: Vec<u32>,
    temperature_2m_max: Vec<f64>,
    temperature_2m_min: Vec<f64>,
}

pub fn fetch(city: &City, fahrenheit: bool) -> Result<Weather, String> {
    let unit = if fahrenheit { "fahrenheit" } else { "celsius" };
    parse(&http::get(&format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.2}&longitude={:.2}&current=temperature_2m,weather_code,is_day\
         &daily=weather_code,temperature_2m_max,temperature_2m_min&forecast_days=5&timezone=auto&temperature_unit={unit}",
        city.lat, city.lon
    ))?)
}

fn parse(body: &[u8]) -> Result<Weather, String> {
    let r: Reply = serde_json::from_slice(body).map_err(|_| "the weather couldn't be read")?;
    let d = r.daily;
    let temps = d.temperature_2m_max.iter().zip(&d.temperature_2m_min);
    let mut days = d.time.iter().zip(&d.weather_code).zip(temps).map(|((&date, &code), (high, low))| Day {
        date,
        code,
        high: high.round() as i32,
        low: low.round() as i32,
    });
    let today = days.next().ok_or("the weather couldn't be read")?;
    Ok(Weather {
        now: r.current.temperature_2m.round() as i32,
        high: today.high,
        low: today.low,
        sky: sky(r.current.weather_code),
        code: r.current.weather_code,
        day: r.current.is_day != 0,
        next: days.collect(),
    })
}

/// A glyph for a WMO weather code, from Windows' emoji font, since its icon font has only a few.
pub fn icon(code: u32, day: bool) -> &'static str {
    match code {
        0 | 1 if day => "\u{2600}",
        0 | 1 => "\u{1F319}",
        2 if day => "\u{1F324}",
        2 | 3 => "\u{2601}",
        45 | 48 => "\u{1F32B}",
        51..=67 | 80..=82 => "\u{1F327}",
        71..=77 | 85 | 86 => "\u{1F328}",
        95..=99 => "\u{26C8}",
        _ => "",
    }
}

/// WMO weather codes.
fn sky(code: u32) -> &'static str {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_reply() {
        let body = br#"{"latitude":1,"current":{"time":"x","temperature_2m":61.6,"weather_code":2,"is_day":0},
            "daily":{"time":["2026-12-31","2027-01-01"],"weather_code":[3,71],
            "temperature_2m_max":[66.4,40],"temperature_2m_min":[49.5,-3.2]}}"#;
        let next = vec![Day { date: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(), code: 71, high: 40, low: -3 }];
        let all = Weather { now: 62, high: 66, low: 50, sky: "Partly cloudy", code: 2, day: false, next };
        assert_eq!(parse(body).unwrap(), all);
        assert!(parse(b"<html>").is_err());
    }

    #[test]
    fn every_kind_of_sky_has_an_icon() {
        for code in (0..100).filter(|&c| !sky(c).is_empty()) {
            assert!(!icon(code, true).is_empty() && !icon(code, false).is_empty(), "{code}");
        }
        assert_ne!(icon(0, true), icon(0, false));
    }
}
