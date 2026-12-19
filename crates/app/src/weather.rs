//! Current weather from Open-Meteo, which needs no account or key.

use deskspace_core::{config::City, http};
use serde::Deserialize;

#[derive(Debug, PartialEq)]
pub struct Weather {
    pub now: i32,
    pub high: i32,
    pub low: i32,
    pub sky: &'static str,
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
}
#[derive(Deserialize)]
struct Daily {
    temperature_2m_max: Vec<f64>,
    temperature_2m_min: Vec<f64>,
}

pub fn fetch(city: &City, fahrenheit: bool) -> Result<Weather, String> {
    let unit = if fahrenheit { "fahrenheit" } else { "celsius" };
    parse(&http::get(&format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.2}&longitude={:.2}&current=temperature_2m,weather_code\
         &daily=temperature_2m_max,temperature_2m_min&forecast_days=1&timezone=auto&temperature_unit={unit}",
        city.lat, city.lon
    ))?)
}

fn parse(body: &[u8]) -> Result<Weather, String> {
    let r: Reply = serde_json::from_slice(body).map_err(|_| "the weather couldn't be read")?;
    let (Some(high), Some(low)) = (r.daily.temperature_2m_max.first(), r.daily.temperature_2m_min.first()) else {
        return Err("the weather couldn't be read".into());
    };
    Ok(Weather {
        now: r.current.temperature_2m.round() as i32,
        high: high.round() as i32,
        low: low.round() as i32,
        sky: sky(r.current.weather_code),
    })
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
        let body = br#"{"latitude":1,"current":{"time":"x","temperature_2m":61.6,"weather_code":2},
            "daily":{"temperature_2m_max":[66.4],"temperature_2m_min":[49.5]}}"#;
        assert_eq!(parse(body).unwrap(), Weather { now: 62, high: 66, low: 50, sky: "Partly cloudy" });
        assert!(parse(b"<html>").is_err());
    }
}
