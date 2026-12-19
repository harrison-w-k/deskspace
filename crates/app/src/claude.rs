//! Counts tokens from the logs Claude Code keeps on this PC. Nothing leaves it.

use serde::Deserialize;
use std::{
    collections::HashMap,
    fs::{self, File},
    hash::{DefaultHasher, Hash, Hasher},
    io::{BufRead, BufReader, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const DAY: i64 = 86_400;

/// Tokens written and newly read. Cached re-reads are left out: they dwarf everything else.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    pub five_hours: u64,
    pub today: u64,
    /// The last seven days, today last.
    pub days: [u64; 7],
}

#[derive(Default)]
pub struct Counter {
    /// How far into each log has been read.
    files: HashMap<PathBuf, u64>,
    /// Message -> when, tokens. A message is logged once per part, so the largest count wins.
    seen: HashMap<u64, (i64, u32)>,
}

#[derive(Deserialize)]
struct Line {
    timestamp: chrono::DateTime<chrono::Utc>,
    message: Message,
}
#[derive(Deserialize)]
struct Message {
    id: String,
    usage: Tokens,
}
#[derive(Deserialize)]
struct Tokens {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
}

impl Counter {
    /// `midnight` is the start of today, both in seconds since 1970.
    pub fn update(&mut self, folder: &Path, now: i64, midnight: i64) -> Usage {
        let oldest = midnight - 6 * DAY;
        self.scan(folder, oldest);
        self.seen.retain(|_, (t, _)| *t >= oldest);
        let mut u = Usage::default();
        for &(t, n) in self.seen.values() {
            if t > now - 5 * 3600 {
                u.five_hours += n as u64;
            }
            // Days are counted back from today's midnight; a clock change shifts them an hour at most.
            let day = 6 + (t - midnight).div_euclid(DAY).min(0);
            u.days[day.clamp(0, 6) as usize] += n as u64;
        }
        u.today = u.days[6];
        u
    }

    fn scan(&mut self, folder: &Path, oldest: i64) {
        let since = SystemTime::UNIX_EPOCH + Duration::from_secs(oldest.max(0) as u64);
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                self.scan(&path, oldest);
            } else if path.extension().is_some_and(|e| e == "jsonl") && meta.modified().is_ok_and(|m| m >= since) {
                let from = self.files.get(&path).copied().unwrap_or(0);
                if meta.len() != from {
                    // A file that got shorter was rewritten: read it again.
                    let from = if meta.len() < from { 0 } else { from };
                    if let Ok(end) = self.read(&path, from) {
                        self.files.insert(path, end);
                    }
                }
            }
        }
    }

    fn read(&mut self, path: &Path, mut at: u64) -> std::io::Result<u64> {
        let mut file = BufReader::new(File::open(path)?);
        file.seek(SeekFrom::Start(at))?;
        let mut line = vec![];
        loop {
            line.clear();
            file.read_until(b'\n', &mut line)?;
            // A line still being written is left for next time.
            if line.last() != Some(&b'\n') {
                return Ok(at);
            }
            at += line.len() as u64;
            // Cheap test first: most of the log is conversation, not usage.
            if !line.windows(15).any(|w| w == b"\"output_tokens\"") {
                continue;
            }
            if let Ok(l) = serde_json::from_slice::<Line>(&line) {
                let mut key = DefaultHasher::new();
                l.message.id.hash(&mut key);
                let u = l.message.usage;
                let tokens = (u.input_tokens + u.output_tokens + u.cache_creation_input_tokens) as u32;
                let slot = self.seen.entry(key.finish()).or_insert((l.timestamp.timestamp(), 0));
                slot.1 = slot.1.max(tokens);
            }
        }
    }
}

/// 1234567 -> "1.2M"
pub fn short(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..999_500 => format!("{:.0}K", n as f64 / 1e3),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn counts_each_message_once_and_picks_up_where_it_left_off() {
        let dir = std::env::temp_dir().join(format!("deskspace-claude-{}", std::process::id()));
        let sub = dir.join("project");
        fs::create_dir_all(&sub).unwrap();
        let midnight = chrono::Utc::now().timestamp() / DAY * DAY;
        let now = midnight + 12 * 3600;
        let line = |id: &str, ago: i64, out: u64| {
            let t = chrono::DateTime::from_timestamp(now - ago, 0).unwrap().to_rfc3339();
            format!(
                r#"{{"type":"assistant","timestamp":"{t}","message":{{"id":"{id}","model":"m","usage":{{"input_tokens":10,"cache_read_input_tokens":999999,"cache_creation_input_tokens":100,"output_tokens":{out}}}}}}}"#
            ) + "\n"
        };
        let file = sub.join("a.jsonl");
        let mut text = line("a", 60, 5) + &line("a", 59, 50) + &line("b", 8 * 3600, 90) + &line("c", 2 * DAY, 890);
        text += "{\"type\":\"user\",\"message\":\"about \\\"output_tokens\\\"\"}\n";
        let late = line("d", 30, 190);
        fs::write(&file, text + &late[..40]).unwrap();

        let mut c = Counter::default();
        let u = c.update(&dir, now, midnight);
        assert_eq!((u.five_hours, u.today, u.days), (160, 360, [0, 0, 0, 0, 1000, 0, 360]));
        // The half-written line is finished.
        File::options().append(true).open(&file).unwrap().write_all(&late.as_bytes()[40..]).unwrap();
        assert_eq!(c.update(&dir, now, midnight).five_hours, 460);
        assert_eq!(c.update(&dir, now, midnight).five_hours, 460);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn short_numbers() {
        let got: Vec<_> = [7, 1_000, 45_600, 999_600, 12_340_000].map(short).into();
        assert_eq!(got, ["7", "1K", "46K", "1.0M", "12.3M"]);
    }
}
