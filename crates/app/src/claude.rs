//! Plan limits, asked from Claude Code itself with its `/usage` command. That command is answered without
//! calling a model, so it uses none of the plan, and DeskSpace never sees the login.

use crate::app::CREATE_NO_WINDOW;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDateTime, NaiveTime, TimeZone};
use std::{
    io::Read,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    time::Instant,
};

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

pub fn fetch() -> Result<Limits, String> {
    let installed = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(r".local\bin\claude.exe");
    let program = if installed.exists() { installed } else { "claude.exe".into() };
    let mut child = Command::new(program)
        // If some later version took "/usage" for a question, the cheapest model and the cap keep it to a cent.
        .args(["-p", "/usage", "--safe-mode", "--tools", "", "--no-session-persistence"])
        .args(["--model", "haiku", "--max-budget-usd", "0.01"])
        .current_dir(std::env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Claude Code isn't installed")?;
    let started = Instant::now();
    // The answer is far smaller than the pipe's buffer, so it can be read once the program has ended.
    while matches!(child.try_wait(), Ok(None)) {
        if started.elapsed().as_secs() > 60 {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Claude Code didn't answer".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let mut text = String::new();
    let _ = child.stdout.take().ok_or("no answer")?.read_to_string(&mut text);
    parse(&text, Local::now()).ok_or("Sign in to Claude Code".into())
}

fn parse(text: &str, now: DateTime<Local>) -> Option<Limits> {
    let limit = |start: &str| {
        let line = text.lines().find_map(|l| l.trim().strip_prefix(start))?;
        let used = line.split_once("% used")?.0.trim().parse::<f32>().ok()?.round() as u32;
        let resets = line.split_once("resets ").and_then(|(_, when)| reset_time(when, now));
        Some(Limit { used, resets })
    };
    let limits = Limits { five_hours: limit("Current session:"), week: limit("Current week (all models):") };
    (limits.five_hours.is_some() || limits.week.is_some()).then_some(limits)
}

/// "Dec 23, 9am (America/Los_Angeles)", or "3:20am (...)" without a day.
fn reset_time(text: &str, now: DateTime<Local>) -> Option<DateTime<Local>> {
    let (when, zone) = text.trim().trim_end_matches(')').split_once(" (")?;
    let zone: chrono_tz::Tz = zone.parse().ok()?;
    let now = now.with_timezone(&zone);
    let (day, time) = when.rsplit_once(", ").map_or((None, when), |(d, t)| (Some(d), t));
    let time = if time.contains(':') { time.to_string() } else { time.replace("am", ":00am").replace("pm", ":00pm") };
    let time = NaiveTime::parse_from_str(&time, "%I:%M%p").ok()?;
    let on = |date: chrono::NaiveDate| zone.from_local_datetime(&NaiveDateTime::new(date, time)).earliest();
    let found = match day {
        Some(day) => {
            let in_year = |y: i32| chrono::NaiveDate::parse_from_str(&format!("{day} {y}"), "%b %d %Y").ok().and_then(on);
            // No year is given; around New Year it is the next one.
            in_year(now.year()).filter(|t| *t > now - Duration::days(30)).or_else(|| in_year(now.year() + 1))
        }
        None => on(now.date_naive()).filter(|t| *t > now).or_else(|| on(now.date_naive() + Duration::days(1))),
    };
    found.map(|t| t.with_timezone(&Local))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_limits_and_reset_times() {
        let la = chrono_tz::America::Los_Angeles;
        let at = |y, m, d, h, min| la.with_ymd_and_hms(y, m, d, h, min, 0).unwrap().with_timezone(&Local);
        let text = "You are currently using your subscription to power your Claude Code usage\n\n\
            Current session: 17% used · 55m of 5h · resets Dec 19, 3:20am (America/Los_Angeles)\n\
            Current week (all models): 9% used · day 3 of 7 · resets Dec 23, 9am (America/Los_Angeles)\n\
            Current week (Opus): 50% used · resets Dec 23, 9am (America/Los_Angeles)\n";
        let l = parse(text, at(2026, 12, 18, 23, 15)).unwrap();
        assert_eq!(l.five_hours, Some(Limit { used: 17, resets: Some(at(2026, 12, 19, 3, 20)) }));
        assert_eq!(l.week, Some(Limit { used: 9, resets: Some(at(2026, 12, 23, 9, 0)) }));
        assert_eq!(l.next_reset(), Some(at(2026, 12, 19, 3, 20)));

        let r = |text, now| reset_time(text, now).unwrap();
        assert_eq!(r("Jan 2, 12pm (America/Los_Angeles)", at(2026, 12, 30, 8, 0)), at(2027, 1, 2, 12, 0));
        assert_eq!(r("1:05am (America/Los_Angeles)", at(2026, 12, 18, 23, 0)), at(2026, 12, 19, 1, 5));
        assert_eq!(parse("Current session: 0% used\n", at(2026, 12, 18, 23, 0)).unwrap().five_hours.unwrap().resets, None);
        assert_eq!(parse("Please log in", at(2026, 12, 18, 23, 0)), None);
    }
}
