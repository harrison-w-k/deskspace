//! Finding a city by name, for the weather and for its time zone, and a little arithmetic with dates.

use crate::{later, ui};
use deskspace_core::{config::City, http};
use eframe::egui::{Key, Ui};
use std::sync::mpsc::Receiver;

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// "London, England, United Kingdom"
    pub label: String,
    pub city: City,
    /// "Europe/London"
    pub zone: Option<String>,
}

/// A field to type a city in, and what was found.
#[derive(Default)]
pub struct Finder {
    pub text: String,
    found: Vec<Found>,
    note: Option<String>,
    searching: Option<Receiver<Result<Vec<Found>, String>>>,
}

impl Finder {
    pub fn new(text: String) -> Self {
        Self { text, ..Default::default() }
    }

    /// Returns the city that was chosen.
    pub fn show(&mut self, ui: &mut Ui, name: &str) -> Option<Found> {
        if let Some(found) = self.searching.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.searching = None;
            match found {
                Ok(found) if found.is_empty() => self.note = Some("No city by that name".into()),
                Ok(found) => self.found = found,
                Err(e) => self.note = Some(format!("Couldn't search: {e}")),
            }
        }
        ui::row(ui, name, "", |ui| {
            let field = ui.add(ui::field(&mut self.text, "City", 200.0));
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let ready = self.searching.is_none() && !self.text.trim().is_empty();
            let pressed = ui.add_enabled_ui(ready, |ui| ui::button(ui, "\u{E721}", "Find").clicked()).inner;
            if pressed || (enter && ready) {
                let text = self.text.trim().to_string();
                (self.note, self.found) = (None, vec![]);
                self.searching = Some(later(ui.ctx(), move || search(&text)));
            }
        });
        if let Some(note) = &self.note {
            ui::warn(ui, note);
        }
        let mut chosen = None;
        if !self.found.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for found in &self.found {
                    if ui::button(ui, "", &found.label).clicked() {
                        chosen = Some(found.clone());
                    }
                }
            });
        }
        if chosen.is_some() {
            self.found.clear();
        }
        chosen
    }
}

fn search(text: &str) -> Result<Vec<Found>, String> {
    let encoded: String = text
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    let body = http::get(&format!("https://geocoding-api.open-meteo.com/v1/search?name={encoded}&count=6"))?;
    parse(&body)
}

fn parse(body: &[u8]) -> Result<Vec<Found>, String> {
    #[derive(serde::Deserialize)]
    struct Reply {
        #[serde(default)]
        results: Vec<Place>,
    }
    #[derive(serde::Deserialize)]
    struct Place {
        name: String,
        latitude: f64,
        longitude: f64,
        admin1: Option<String>,
        country: Option<String>,
        timezone: Option<String>,
    }
    let reply: Reply = serde_json::from_slice(body).map_err(|_| "unexpected answer")?;
    Ok(reply
        .results
        .into_iter()
        .map(|p| Found {
            // The whole label is too long for a widget.
            city: City { name: p.name.clone(), lat: p.latitude, lon: p.longitude },
            label: [Some(p.name), p.admin1, p.country].into_iter().flatten().collect::<Vec<_>>().join(", "),
            zone: p.timezone,
        })
        .collect())
}

/// Days since 1970, by the calendar used today.
fn days(year: i64, month: i64, day: i64) -> i64 {
    // Years that start in March, so a leap day is the last of its year.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let of_year = (153 * month + 2) / 5 + day - 1;
    365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + of_year - 719_468
}

pub fn days_in(year: i64, month: i64) -> i64 {
    let next = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    days(next.0, next.1, 1) - days(year, month, 1)
}

/// "2027-01-31" as year, month and day, if there is such a day.
pub fn read_date(text: &str) -> Option<[i64; 3]> {
    let mut parts = text.split('-').map(|p| p.parse::<i64>().ok());
    let [y, m, d] = [parts.next()??, parts.next()??, parts.next()??];
    let real = (1..=9999).contains(&y) && (1..=12).contains(&m) && (1..=days_in(y, m)).contains(&d);
    (parts.next().is_none() && real).then_some([y, m, d])
}

pub fn write_date([y, m, d]: [i64; 3]) -> String {
    format!("{y:04}-{m:02}-{:02}", d.clamp(1, days_in(y, m)))
}

/// Below 0 once the day is past.
pub fn days_until(date: &str) -> Option<i64> {
    let ([y, m, d], (ty, tm, td)) = (read_date(date)?, crate::system::today());
    Some(days(y, m, d) - days(ty as i64, tm as i64, td as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_cities() {
        let body = br#"{"results":[{"name":"London","latitude":51.5,"longitude":-0.1,"admin1":"England","country":"UK",
            "timezone":"Europe/London"}]}"#;
        let found = &parse(body).unwrap()[0];
        assert_eq!((found.label.as_str(), found.city.name.as_str()), ("London, England, UK", "London"));
        assert_eq!(found.zone.as_deref(), Some("Europe/London"));
        assert!(parse(b"{}").unwrap().is_empty());
        assert!(parse(b"<html>").is_err());
    }

    #[test]
    fn dates_are_real_and_counted_right() {
        assert_eq!(days(1970, 1, 1), 0);
        // From Unix time 1,000,000,000: 9 September 2001.
        assert_eq!(days(2001, 9, 9), 1_000_000_000 / 86_400);
        assert_eq!((days_in(2028, 2), days_in(2100, 2), days_in(2026, 12)), (29, 28, 31));
        assert_eq!(read_date("2027-01-31"), Some([2027, 1, 31]));
        assert!(["2027-02-30", "2027-13-01", "soon", "2027-01", ""].iter().all(|t| read_date(t).is_none()));
        assert_eq!(write_date([2027, 2, 31]), "2027-02-28");
    }
}
