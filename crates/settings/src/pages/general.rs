use crate::{Settings, ui};
use deskspace_core::{WidgetKind, startup};
use eframe::egui::{DragValue, RichText, Ui, vec2};

const DAY: u16 = 24 * 60;

impl Settings {
    pub fn general(&mut self, ui: &mut Ui) {
        ui::header(ui, "General", "Goodnight, starting up, and keys worth knowing.");
        let help = "Every wallpaper turns pure black and the widgets hide, which lets an OLED screen rest.";
        ui::card(ui, "Goodnight", help, |ui| {
            let mut on = self.config.goodnight_hours.is_some();
            if ui::row(ui, "By itself every night", "", |ui| ui::toggle(ui, &mut on, "By itself every night")).changed() {
                self.config.goodnight_hours = on.then_some((23 * 60, 7 * 60));
            }
            if let Some((from, to)) = &mut self.config.goodnight_hours {
                let h24 = self.config.clock_24h;
                let long = (*to + DAY - *from) % DAY;
                let text = match (long / 60, long % 60) {
                    (0, 0) => "Never, while both are the same".into(),
                    (h, 0) => format!("{h} hours"),
                    (0, m) => format!("{m} minutes"),
                    (h, m) => format!("{h} hours {m} minutes"),
                };
                ui::row(ui, "From and to", &text, |ui| {
                    time(ui, "From", from, h24);
                    ui::quiet(ui, "to");
                    time(ui, "To", to, h24);
                });
            }
            ui::line(ui);
            let kind = WidgetKind::Goodnight;
            let mut shown = self.config.widgets.contains_key(&kind);
            ui::row(ui, "A button on the desktop", "", |ui| {
                if ui::toggle(ui, &mut shown, "A button on the desktop").changed() {
                    if shown {
                        self.config.widgets.insert(kind, None);
                    } else {
                        self.config.widgets.remove(&kind);
                    }
                }
            });
            if let Some(at) = self.config.widgets.get(&kind).cloned()
                && let Some(new) = ui::row(ui, "Its screen", "", |ui| self.pick_monitor(ui, "goodnight", at))
            {
                self.config.widgets.insert(kind, new);
            }
        });
        ui::card(ui, "Starting up", "", |ui| {
            let exe = std::env::current_exe().unwrap_or_default().with_file_name("deskspace.exe");
            let changed = ui::row(ui, "Start DeskSpace with Windows", "", |ui| {
                ui::toggle(ui, &mut self.startup, "Start DeskSpace with Windows").changed()
            });
            if changed && !startup::set(self.startup, &exe) {
                self.startup = !self.startup;
                self.error = Some("Couldn't change the startup setting".into());
            }
        });
        self.account_card(ui);
        ui::card(ui, "Keys", "", |ui| {
            let all: [(&str, &[&str]); 2] =
                [("Goodnight, on and off", &["Ctrl", "Alt", "G"]), ("Line up the cursor, on and off", &["Ctrl", "Alt", "Shift", "M"])];
            for (name, keys) in all {
                ui::row(ui, name, "", |ui| ui::keys(ui, keys));
            }
        });
        ui::card(ui, "", "", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("DeskSpace").font(ui::strong(15.5)));
                ui::quiet(ui, env!("CARGO_PKG_VERSION"));
            });
            ui::quiet(ui, "Closing this window leaves DeskSpace running in the tray. Settings stay on this PC unless you save them to your account.");
        });
    }
}

fn time(ui: &mut Ui, name: &str, minutes: &mut u16, h24: bool) {
    let field = DragValue::new(minutes)
        .range(0..=DAY - 1)
        .speed(1.0)
        .custom_formatter(move |m, _| write_time(m as u16, h24))
        .custom_parser(read_time);
    ui.name_inputs(name, |ui| ui.add_sized(vec2(96.0, 32.0), field)).on_hover_text("Drag, or click to type");
}

fn write_time(m: u16, h24: bool) -> String {
    if h24 {
        return format!("{:02}:{:02}", m / 60, m % 60);
    }
    format!("{}:{:02} {}", (m / 60 + 11) % 12 + 1, m % 60, if m < 12 * 60 { "AM" } else { "PM" })
}

/// Minutes after midnight, from "22:30", "10:30 pm", "7am" or "7".
fn read_time(text: &str) -> Option<f64> {
    let text = text.trim().to_lowercase().replace(' ', "");
    let (clock, half) = match (text.strip_suffix("am"), text.strip_suffix("pm")) {
        (Some(t), _) => (t, Some(0)),
        (_, Some(t)) => (t, Some(12)),
        _ => (text.as_str(), None),
    };
    let (hours, minutes) = clock.split_once(':').unwrap_or((clock, "0"));
    let (hours, minutes): (u16, u16) = (hours.parse().ok()?, minutes.parse().ok()?);
    let hours = match half {
        Some(half) => (1..=12).contains(&hours).then_some(hours % 12 + half)?,
        None => hours,
    };
    (hours < 24 && minutes < 60).then_some((hours * 60 + minutes) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_the_way_they_are_written() {
        for m in [0, 5, 719, 720, 725, 1350, 1439] {
            assert_eq!(read_time(&write_time(m, true)), Some(m as f64));
            assert_eq!(read_time(&write_time(m, false)), Some(m as f64));
        }
        assert_eq!((write_time(0, false).as_str(), write_time(1350, false).as_str()), ("12:00 AM", "10:30 PM"));
        assert_eq!((read_time("7am"), read_time(" 7 ")), (Some(420.0), Some(420.0)));
        assert!(["25:00", "13pm", "0am", "7:61", "late", ""].iter().all(|t| read_time(t).is_none()));
    }
}
