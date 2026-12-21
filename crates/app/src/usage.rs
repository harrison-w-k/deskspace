//! Plan limits, asked from Claude Code with `/usage`, from Antigravity with `agy usage` and from Codex's app server.
//! None of these calls a model, so they use none of the plan, and DeskSpace never sees a login.

use crate::app::CREATE_NO_WINDOW;
use deskspace_widgets::data::{Limit, Limits};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDateTime, NaiveTime, TimeZone};
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc::channel,
    time::Instant,
};

pub fn claude() -> Result<Limits, String> {
    let installed = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(r".local\bin\claude.exe");
    let program = if installed.exists() { installed } else { "claude.exe".into() };
    let mut command = Command::new(program);
    command
        // If some later version took "/usage" for a question, the cheapest model and the cap keep it to a cent.
        .args(["-p", "/usage", "--safe-mode", "--tools", "", "--no-session-persistence"])
        .args(["--model", "haiku", "--max-budget-usd", "0.01"]);
    let text = answer(command, "Claude Code")?;
    parse(&text, Local::now()).ok_or("Sign in to Claude Code".into())
}

pub fn gemini() -> Result<Limits, String> {
    let installed = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"agy\bin\agy.exe");
    let mut command = Command::new(if installed.exists() { installed } else { "agy.exe".into() });
    command.arg("usage");
    let text = answer(command, "Antigravity")?;
    parse_gemini(&text).ok_or("Sign in to Antigravity".into())
}

/// ChatGPT's limits, from the Codex CLI: it is spoken to in lines of JSON, and stays until its input closes.
pub fn chatgpt() -> Result<Limits, String> {
    // npm installs it as a script; other installers as a program.
    let script = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"npm\codex.cmd");
    let mut child = Command::new(if script.exists() { script } else { "codex.exe".into() })
        .arg("app-server")
        .current_dir(std::env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Codex isn't installed")?;
    let mut to = child.stdin.take().ok_or("no answer")?;
    let from = BufReader::new(child.stdout.take().ok_or("no answer")?);
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for line in from.lines().map_while(Result::ok) {
            if let Some(answer) = parse_chatgpt(&line) {
                let _ = tx.send(answer);
                return;
            }
        }
    });
    let asked = [
        r#"{"method":"initialize","id":0,"params":{"clientInfo":{"name":"deskspace","version":"0.1"}}}"#,
        r#"{"method":"initialized"}"#,
        r#"{"method":"account/rateLimits/read","id":1}"#,
    ];
    let sent = asked.iter().try_for_each(|line| writeln!(to, "{line}"));
    let answer = sent.ok().and_then(|_| rx.recv_timeout(std::time::Duration::from_secs(30)).ok());
    drop(to);
    let _ = child.kill();
    let _ = child.wait();
    answer.unwrap_or(Err("Codex didn't answer".into()))
}

/// The answer to the second question, or None for any other line.
fn parse_chatgpt(line: &str) -> Option<Result<Limits, String>> {
    let message: serde_json::Value = serde_json::from_str(line).ok()?;
    if message["id"] != 1 {
        return None;
    }
    let found = &message["result"]["rateLimits"];
    let mut limits = Limits { five_hours: None, week: None };
    for window in [&found["primary"], &found["secondary"]] {
        let Some(used) = window["usedPercent"].as_f64() else { continue };
        // Seconds since 1970, or milliseconds in some versions.
        let at = window["resetsAt"].as_i64().map(|t| if t > 100_000_000_000 { t / 1000 } else { t });
        let limit = Limit { used: used.clamp(0.0, 100.0).round() as u32, resets: at.and_then(|t| Local.timestamp_opt(t, 0).single()) };
        let long = window["windowDurationMins"].as_i64().is_some_and(|m| m > 24 * 60);
        *if long { &mut limits.week } else { &mut limits.five_hours } = Some(limit);
    }
    let any = limits.five_hours.is_some() || limits.week.is_some();
    Some(if any { Ok(limits) } else { Err("Sign in to Codex with ChatGPT".into()) })
}

/// What it printed, if it finished within a minute.
fn answer(mut command: Command, name: &str) -> Result<String, String> {
    let mut child = command
        .current_dir(std::env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| format!("{name} isn't installed"))?;
    let started = Instant::now();
    // The answer is far smaller than the pipe's buffer, so it can be read once the program has ended.
    while matches!(child.try_wait(), Ok(None)) {
        if started.elapsed().as_secs() > 60 {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{name} didn't answer"));
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let mut text = String::new();
    let _ = child.stdout.take().ok_or("no answer")?.read_to_string(&mut text);
    Ok(text)
}

/// Tab separated: "Gemini Models", "Weekly Limit Remaining", "96%", "2026-12-28T21:12:53Z".
fn parse_gemini(text: &str) -> Option<Limits> {
    let limit = |name: &str| {
        let mut parts = text.lines().map(|l| l.split('\t').map(str::trim).collect::<Vec<_>>());
        let row = parts.find(|p| p.len() >= 3 && p[0] == "Gemini Models" && p[1].starts_with(name))?;
        let left: f32 = row[2].strip_suffix('%')?.parse().ok()?;
        let resets = row.get(3).and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&Local));
        Some(Limit { used: (100.0 - left).clamp(0.0, 100.0).round() as u32, resets })
    };
    let limits = Limits { five_hours: limit("Five Hour"), week: limit("Weekly") };
    (limits.five_hours.is_some() || limits.week.is_some()).then_some(limits)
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
    fn reads_what_is_left_of_gemini_as_used() {
        let text = "Gemini Models\tWeekly Limit Remaining\t96%\t2026-12-28T21:12:53Z\n\
            Gemini Models\tFive Hour Limit Remaining\t88%\t2026-12-22T02:12:53Z\n\
            Other Models\tWeekly Limit Remaining\t1%\t2026-12-28T21:12:53Z\n";
        let l = parse_gemini(text).unwrap();
        assert_eq!((l.week.unwrap().used, l.five_hours.as_ref().unwrap().used), (4, 12));
        assert_eq!(l.five_hours.unwrap().resets.unwrap().timestamp(), 1_797_905_573);
        assert_eq!(parse_gemini("Please sign in"), None);
    }

    #[test]
    fn reads_chatgpt_windows_by_their_length() {
        let line = r#"{"id":1,"result":{"rateLimits":{"primary":{"usedPercent":30,"windowDurationMins":300,"resetsAt":1797905573},"secondary":{"usedPercent":55,"windowDurationMins":10080,"resetsAt":1798405573000}}}}"#;
        let l = parse_chatgpt(line).unwrap().unwrap();
        assert_eq!((l.five_hours.unwrap().used, l.week.as_ref().unwrap().used), (30, 55));
        assert_eq!(l.week.unwrap().resets.unwrap().timestamp(), 1_798_405_573);
        assert!(parse_chatgpt(r#"{"id":0,"result":{}}"#).is_none());
        assert!(parse_chatgpt(r#"{"id":1,"error":{"message":"not signed in"}}"#).unwrap().is_err());
    }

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
