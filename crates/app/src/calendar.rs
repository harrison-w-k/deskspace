//! Upcoming events from a Google Calendar secret iCal address, or ShadowDesk's Apps Script address.

use chrono::{DateTime, Datelike, Duration, Local, Months, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use deskspace_core::http;
use rrule::{RRuleSet, Tz};
use serde::Deserialize;
use std::collections::{BTreeSet, HashSet};

/// How far ahead to list events.
const DAYS: i64 = 7;

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub title: String,
    pub location: String,
    pub start: DateTime<Local>,
    pub end: DateTime<Local>,
    pub all_day: bool,
    pub color: Option<u32>,
}

#[derive(Debug, Default)]
pub struct Agenda {
    /// Still to come or under way, soonest first.
    pub events: Vec<Event>,
    /// Days of this month, past ones too, that have something on them.
    pub busy: BTreeSet<NaiveDate>,
}

pub fn fetch(url: &str, now: DateTime<Local>) -> Result<Agenda, String> {
    let body = http::get(url)?;
    if body.trim_ascii_start().starts_with(b"{") {
        parse_script(&body, now)
    } else {
        parse_ics(&String::from_utf8_lossy(&body), now)
    }
}

/// The first of this month and of the next.
fn month(now: DateTime<Local>) -> [NaiveDate; 2] {
    let first = now.date_naive().with_day(1).unwrap_or_default();
    [first, first + Months::new(1)]
}

fn tidy(mut events: Vec<Event>, now: DateTime<Local>) -> Agenda {
    let [first, next] = month(now);
    let mut busy = BTreeSet::new();
    for e in &events {
        // One that ends at midnight isn't on the day that starts then.
        let last = (e.end - Duration::seconds(1)).max(e.start).date_naive();
        let days = e.start.date_naive().max(first).iter_days();
        busy.extend(days.take_while(|&d| d <= last && d < next));
    }
    let until = now + Duration::days(DAYS);
    events.retain(|e| e.end > now && e.start < until);
    events.sort_by(|a, b| (a.start, !a.all_day, &a.title).cmp(&(b.start, !b.all_day, &b.title)));
    events.truncate(20);
    Agenda { events, busy }
}

fn local(t: NaiveDateTime) -> DateTime<Local> {
    // A time skipped by a clock change doesn't exist; an hour later does.
    Local
        .from_local_datetime(&t)
        .earliest()
        .or_else(|| Local.from_local_datetime(&(t + Duration::hours(1))).earliest())
        .unwrap_or_else(|| t.and_utc().into())
}

fn hex(color: &str) -> Option<u32> {
    u32::from_str_radix(color.strip_prefix('#')?.get(..6)?, 16).ok()
}

fn parse_script(body: &[u8], now: DateTime<Local>) -> Result<Agenda, String> {
    #[derive(Deserialize)]
    struct Reply {
        #[serde(default)]
        events: Option<Vec<Item>>,
    }
    #[derive(Deserialize)]
    struct Item {
        title: Option<String>,
        location: Option<String>,
        color: Option<String>,
        start: String,
        end: Option<String>,
        #[serde(default)]
        all_day: bool,
    }
    let items = serde_json::from_slice::<Reply>(body).ok().and_then(|r| r.events);
    let items = items.ok_or("the script's answer isn't a list of events")?;
    let when = |text: &str, all_day: bool| {
        if all_day {
            Some(local(text.get(..10)?.parse::<NaiveDate>().ok()?.and_time(NaiveTime::MIN)))
        } else {
            Some(DateTime::parse_from_rfc3339(text).ok()?.into())
        }
    };
    let events = items.into_iter().filter_map(|i| {
        let start = when(&i.start, i.all_day)?;
        let end = i.end.and_then(|e| when(&e, i.all_day)).unwrap_or(start);
        Some(Event {
            title: i.title.filter(|t| !t.is_empty()).unwrap_or_else(|| "(no title)".into()),
            location: i.location.unwrap_or_default(),
            color: i.color.as_deref().and_then(hex),
            start,
            end: if i.all_day { end.max(start + Duration::days(1)) } else { end },
            all_day: i.all_day,
        })
    });
    Ok(tidy(events.collect(), now))
}

/// A DTSTART-style value: the moment, its time zone, and whether it is a whole day.
#[derive(Clone, Copy)]
struct Moment {
    at: DateTime<Tz>,
    all_day: bool,
}

/// "DTSTART;TZID=America/Los_Angeles" and its value.
fn moment(name: &str, value: &str) -> Option<Moment> {
    if value.len() == 8 {
        let day = NaiveDate::parse_from_str(value, "%Y%m%d").ok()?;
        return Some(Moment { at: zoned(Tz::LOCAL, day.and_time(NaiveTime::MIN))?, all_day: true });
    }
    let t = NaiveDateTime::parse_from_str(value.trim_end_matches('Z'), "%Y%m%dT%H%M%S").ok()?;
    let tz = if value.ends_with('Z') {
        Tz::UTC
    } else {
        let id = name.split(';').find_map(|p| p.strip_prefix("TZID=")).map(|s| s.trim_matches('"'));
        id.and_then(|id| id.parse::<chrono_tz::Tz>().ok()).map_or(Tz::LOCAL, Tz::Tz)
    };
    Some(Moment { at: zoned(tz, t)?, all_day: false })
}

fn zoned(tz: Tz, t: NaiveDateTime) -> Option<DateTime<Tz>> {
    tz.from_local_datetime(&t).earliest().or_else(|| tz.from_local_datetime(&(t + Duration::hours(1))).earliest())
}

/// "PT1H30M", "P1D"
fn duration(text: &str) -> Option<Duration> {
    let (mut total, mut n) = (Duration::zero(), 0i64);
    for c in text.trim_start_matches(['+', 'P']).chars() {
        match c {
            '0'..='9' => n = n.checked_mul(10)?.checked_add(c as i64 - 48)?,
            'T' => {}
            _ => {
                total += match c {
                    'W' => Duration::try_weeks(n)?,
                    'D' => Duration::try_days(n)?,
                    'H' => Duration::try_hours(n)?,
                    'M' => Duration::try_minutes(n)?,
                    'S' => Duration::try_seconds(n)?,
                    _ => return None,
                };
                n = 0;
            }
        }
    }
    Some(total)
}

fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => out.push(' '),
                Some(c) => out.push(c),
                None => {}
            },
            c => out.push(c),
        }
    }
    out.trim().to_string()
}

#[derive(Default)]
struct Raw {
    uid: String,
    title: String,
    location: String,
    color: Option<u32>,
    start: Option<Moment>,
    end: Option<Moment>,
    length: Option<Duration>,
    rule: Option<String>,
    skip: Vec<DateTime<Tz>>,
    extra: Vec<DateTime<Tz>>,
    /// Set when this replaces one day of a repeating event.
    replaces: Option<DateTime<Tz>>,
    cancelled: bool,
}

fn parse_ics(text: &str, now: DateTime<Local>) -> Result<Agenda, String> {
    if !text.trim_start().starts_with("BEGIN:VCALENDAR") {
        return Err("the address doesn't lead to a calendar".into());
    }
    // Long lines are folded: a line starting with a space continues the one before.
    let text = text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
    let mut raws = vec![];
    let mut current: Option<Raw> = None;
    let mut inner = 0; // inside an alarm or similar, whose fields aren't the event's
    for line in text.lines() {
        // The name may hold quoted text with colons: ATTENDEE;CN="a:b":mailto:...
        let mut quoted = false;
        let split = line.find(|c| {
            quoted ^= c == '"';
            c == ':' && !quoted
        });
        let Some((name, value)) = split.map(|i| (&line[..i], &line[i + 1..])) else { continue };
        match (name, value) {
            ("BEGIN", "VEVENT") => current = Some(Raw::default()),
            ("END", "VEVENT") => raws.extend(current.take()),
            ("BEGIN", _) if current.is_some() => inner += 1,
            ("END", _) if current.is_some() => inner -= 1,
            _ => {}
        }
        let Some(e) = current.as_mut().filter(|_| inner == 0) else { continue };
        let moments = || value.split(',').filter_map(|v| moment(name, v)).map(|m| m.at);
        match name.split(';').next().unwrap_or_default() {
            "UID" => e.uid = value.into(),
            "SUMMARY" => e.title = plain(value),
            "LOCATION" => e.location = plain(value),
            "COLOR" => e.color = hex(value),
            "STATUS" => e.cancelled = value == "CANCELLED",
            "DTSTART" => e.start = moment(name, value),
            "DTEND" => e.end = moment(name, value),
            "DURATION" => e.length = duration(value),
            "RRULE" => e.rule = Some(value.into()),
            "EXDATE" => e.skip.extend(moments()),
            "RDATE" => e.extra.extend(moments()),
            "RECURRENCE-ID" => e.replaces = moment(name, value).map(|m| m.at),
            _ => {}
        }
    }

    let replaced: HashSet<_> =
        raws.iter().filter_map(|r| Some((r.uid.clone(), r.replaces?.timestamp()))).collect();
    let mut events = vec![];
    for r in raws.iter().filter(|r| !r.cancelled) {
        let Some(start) = r.start else { continue };
        let length = match (r.end, r.length) {
            (Some(end), _) => end.at - start.at,
            (None, Some(d)) => d,
            (None, None) if start.all_day => Duration::days(1),
            (None, None) => Duration::zero(),
        };
        for at in times(r, start, length, now) {
            if r.replaces.is_none() && replaced.contains(&(r.uid.clone(), at.timestamp())) {
                continue;
            }
            events.push(Event {
                title: if r.title.is_empty() { "(no title)".into() } else { r.title.clone() },
                location: r.location.clone(),
                color: r.color,
                start: at.with_timezone(&Local),
                end: (at + length).with_timezone(&Local),
                all_day: start.all_day,
            });
        }
    }
    Ok(tidy(events, now))
}

/// Every start that could show now, within the next days or in this month.
fn times(r: &Raw, start: Moment, length: Duration, now: DateTime<Local>) -> Vec<DateTime<Tz>> {
    let Some(rule) = r.rule.as_ref().filter(|_| r.replaces.is_none()) else {
        return std::iter::once(start.at).chain(r.extra.iter().copied()).collect();
    };
    // The rule's end must be in UTC when the start has a time zone; Google writes plain dates for whole days.
    let rule: Vec<String> = rule
        .split(';')
        .map(|p| match p.strip_prefix("UNTIL=") {
            Some(day) if day.len() == 8 => format!("UNTIL={day}T235959Z"),
            Some(t) if !t.ends_with('Z') => format!("UNTIL={t}Z"),
            _ => p.to_string(),
        })
        .collect();
    let Some(set) = rule
        .join(";")
        .parse::<rrule::RRule<rrule::Unvalidated>>()
        .ok()
        .and_then(|u| u.validate(start.at).ok())
        .map(|v| RRuleSet::new(start.at).rrule(v))
    else {
        return vec![start.at]; // an unusual rule: at least show the first one
    };
    let set = r.skip.iter().fold(set, |s, &d| s.exdate(d));
    let set = r.extra.iter().fold(set, |s, &d| s.rdate(d));
    let [first, next] = month(now).map(|d| local(d.and_time(NaiveTime::MIN)));
    let from = (first - length - Duration::days(1)).with_timezone(&Tz::UTC);
    let to = (now + Duration::days(DAYS)).max(next).with_timezone(&Tz::UTC);
    set.after(from).before(to).all(1000).dates
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> DateTime<Local> {
        DateTime::parse_from_rfc3339(text).unwrap().into()
    }

    const ICS: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:class\r\nDTSTART;TZID=America/Los_Angeles:20260901T100000\r\nDTEND;TZID=America/Los_Angeles:20260901T110000\r\n\
RRULE:FREQ=WEEKLY;UNTIL=20270101T075959Z;BYDAY=TU,TH\r\nEXDATE;TZID=America/Los_Angeles:20261222T100000\r\n\
SUMMARY:MATH 10\\, lec\r\n ture\r\nLOCATION:Library\\nHall\r\n\
BEGIN:VALARM\r\nDURATION:PT5M\r\nSUMMARY:wrong\r\nEND:VALARM\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:class\r\nRECURRENCE-ID;TZID=America/Los_Angeles:20261224T100000\r\n\
DTSTART;TZID=America/Los_Angeles:20261224T140000\r\nDURATION:PT1H30M\r\nSUMMARY:Moved\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:trip\r\nDTSTART;VALUE=DATE:20261220\r\nDTEND;VALUE=DATE:20261222\r\nSUMMARY:Trip\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:gone\r\nDTSTART:20261220T200000Z\r\nSTATUS:CANCELLED\r\nSUMMARY:No\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:old\r\nDTSTART:20251220T200000Z\r\nDTEND:20251220T210000Z\r\nSUMMARY:Old\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:bday\r\nDTSTART;VALUE=DATE:19901223\r\nRRULE:FREQ=YEARLY\r\nSUMMARY:Birthday\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";

    #[test]
    fn repeats_moves_skips_and_whole_days() {
        let Agenda { events: got, busy } = parse_ics(ICS, at("2026-12-18T20:00:00-08:00")).unwrap();
        let titles: Vec<_> = got.iter().map(|e| e.title.as_str()).collect();
        // Tuesday the 22nd is skipped and Thursday the 24th is moved, so no plain lecture is left.
        assert_eq!(titles, ["Trip", "Birthday", "Moved"]);
        assert!(got[0].all_day);
        assert_eq!(got[0].end - got[0].start, Duration::days(2));
        assert_eq!(got[2].start, at("2026-12-24T14:00:00-08:00"));
        assert_eq!(got[2].end, at("2026-12-24T15:30:00-08:00"));
        // Lectures of the whole month, the two days of the trip, the birthday and the moved one.
        let days: Vec<_> = busy.iter().map(|d| d.day()).collect();
        assert_eq!(days, [1, 3, 8, 10, 15, 17, 20, 21, 23, 24, 29, 31]);

        let earlier = parse_ics(ICS, at("2026-12-15T10:30:00-08:00")).unwrap().events;
        assert_eq!(earlier[0].title, "MATH 10, lecture"); // under way
        assert_eq!(earlier[0].location, "Library Hall");
        assert_eq!(earlier[0].start, at("2026-12-15T10:00:00-08:00"));
    }

    #[test]
    fn repeating_times_follow_daylight_saving() {
        let got = parse_ics(ICS, at("2026-10-29T08:00:00-07:00")).unwrap().events;
        assert_eq!(got[0].start, at("2026-10-29T10:00:00-07:00"));
        assert_eq!(got[1].start, at("2026-11-03T10:00:00-08:00"));
    }

    #[test]
    fn reads_shadowdesks_script() {
        let body = br##"{"events":[
            {"title":"Lab","start":"2026-12-19T18:00:00Z","end":"2026-12-19T19:00:00Z","color":"#4b99d2","location":""},
            {"title":"Off","start":"2026-12-19","end":"2026-12-19","all_day":true},
            {"title":"odd","start":"??"}]}"##;
        let got = parse_script(body, at("2026-12-18T20:00:00-08:00")).unwrap().events;
        assert_eq!(got.len(), 2);
        assert_eq!(got.iter().find(|e| e.title == "Lab").unwrap().color, Some(0x4b99d2));
        assert!(parse_script(br#"{"error":"x"}"#, Local::now()).is_err());
        assert!(parse_ics("<html>sign in</html>", Local::now()).is_err());
    }
}
