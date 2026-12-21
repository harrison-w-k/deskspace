//! Receives the phone's battery level and Apple Health numbers. A Shortcut on the phone opens
//! `http://<this PC>:8377/<key>/<level>` or `http://<this PC>:8377/<key>/health?sleep=7.5&steps=8000&rest=54&hrv=62`.
//!
//! Anyone on the network can connect, so a request has a fixed size, two seconds in all, and must know the key.

use deskspace_core::config::{Health, PHONE_PORT};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::{JoinHandle, sleep},
    time::{Duration, Instant},
};

/// What the phone sent.
#[derive(Debug, PartialEq)]
pub enum Report {
    Battery(u8),
    /// Its `at` is left for the one who gets it.
    Health(Health),
}

/// Runs until dropped.
pub struct Listener {
    pub key: String,
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    pub fn start(key: String, got: impl Fn(Report) + Send + 'static) -> io::Result<Self> {
        // Debug builds stay off the network, so testing doesn't make Windows ask about the firewall.
        let on = if cfg!(debug_assertions) { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
        Self::serve(TcpListener::bind((on, PHONE_PORT))?, key, got)
    }

    fn serve(socket: TcpListener, key: String, got: impl Fn(Report) + Send + 'static) -> io::Result<Self> {
        let port = socket.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let (stopped, expected) = (stop.clone(), key.clone());
        let thread = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || {
            loop {
                let visitor = socket.accept();
                if stopped.load(Relaxed) {
                    return;
                }
                match visitor {
                    Ok((stream, _)) => {
                        if let Ok(Some(report)) = answer(stream, &expected) {
                            got(report);
                        }
                    }
                    Err(_) => sleep(Duration::from_secs(1)),
                }
            }
        })?;
        Ok(Self { key, port, stop, thread: Some(thread) })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        // A visit wakes the thread. Waiting for it frees the port for the next listener.
        if TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).is_ok()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

fn answer(mut stream: TcpStream, key: &str) -> io::Result<Option<Report>> {
    let until = Instant::now() + Duration::from_secs(2);
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let (mut request, mut n) = ([0; 4096], 0);
    // It may come in pieces, and half of "85" would be 8.
    while !request[..n].ends_with(b"\r\n\r\n") {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || n == request.len() {
            return Ok(None);
        }
        stream.set_read_timeout(Some(left))?;
        match stream.read(&mut request[n..])? {
            0 => return Ok(None),
            more => n += more,
        }
    }
    let request = String::from_utf8_lossy(&request[..n]);
    let report = level(&request, key).map(Report::Battery).or_else(|| health(&request, key).map(Report::Health));
    let (status, text) = match &report {
        Some(Report::Battery(level)) => ("200 OK", format!("DeskSpace got {level}%")),
        Some(Report::Health(_)) => ("200 OK", "DeskSpace got your health numbers".into()),
        // Opened by hand, say from the QR code: the address is right, there is just nothing in it yet.
        None if request.strip_prefix("GET /").and_then(|r| r.strip_prefix(key)).is_some_and(|r| r.starts_with('/')) => {
            ("200 OK", "DeskSpace is listening. Copy this address from Safari into your Shortcut and fill in the numbers.".into())
        }
        None => ("404 Not Found", "Not found".into()),
    };
    // The level counts even if the phone has already hung up.
    let reply = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    let _ = stream.write_all(reply.as_bytes());
    Ok(report)
}

/// "GET /<key>/85 HTTP/1.1". Phones may also write 85% or 85.0.
fn level(request: &str, key: &str) -> Option<u8> {
    let rest = request.strip_prefix("GET /")?.strip_prefix(key)?.strip_prefix('/')?;
    rest.split([' ', '%', '.', ',']).next()?.parse().ok().filter(|&l| l <= 100)
}

/// "GET /<key>/health?sleep=7.5&steps=8,123&rest=54&hrv=62 HTTP/1.1". Any may be left out, but not all; numbers
/// that can't be right are dropped.
fn health(request: &str, key: &str) -> Option<Health> {
    let rest = request.strip_prefix("GET /")?.strip_prefix(key)?.strip_prefix("/health?")?;
    let mut h = Health::default();
    for pair in rest.split(' ').next()?.split('&') {
        let (name, value) = pair.split_once('=')?;
        // Shortcuts writes "8,123" and may add a unit after a space ("%20").
        let value = value.replace("%2C", "").replace(',', "");
        let Ok(n) = value.split("%20").next()?.parse::<f32>() else { continue };
        let whole = |lo: f32, hi: f32| (lo..=hi).contains(&n).then_some(n.round() as u32);
        match name {
            // Hours, or minutes or seconds from a duration that Shortcuts didn't turn into hours.
            "sleep" => h.sleep = [1.0, 60.0, 3600.0].iter().map(|per| n / per).find(|&hours| hours <= 24.0).filter(|&h| h >= 0.0),
            "steps" => h.steps = whole(0.0, 200_000.0),
            "rest" => h.rest = whole(20.0, 250.0),
            "hrv" => h.hrv = whole(1.0, 400.0),
            _ => {}
        }
    }
    (h != Health::default()).then_some(h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn reads_only_levels_with_the_key() {
        let get = |path: &str| level(&format!("GET {path} HTTP/1.1\r\nHost: pc\r\n\r\n"), "k3y");
        assert_eq!(get("/k3y/85"), Some(85));
        assert_eq!(get("/k3y/85%25"), Some(85));
        assert_eq!(get("/k3y/100.0"), Some(100));
        assert_eq!(get("/k3y/0"), Some(0));
        for bad in ["/k3y/101", "/k3y/-5", "/k3y/", "/k3y", "/k3y85", "/other/85", "/", "/k3y/9999999999"] {
            assert_eq!(get(bad), None, "{bad}");
        }
        assert_eq!(level("", "k3y"), None);
    }

    #[test]
    fn reads_health_numbers_with_the_key() {
        let get = |path: &str| health(&format!("GET {path} HTTP/1.1\r\n\r\n"), "k3y");
        let h = get("/k3y/health?sleep=7.5&steps=8%2C123&rest=54.0&hrv=62%20ms").unwrap();
        assert_eq!((h.sleep, h.steps, h.rest, h.hrv), (Some(7.5), Some(8123), Some(54), Some(62)));
        assert_eq!(get("/k3y/health?sleep=450").unwrap().sleep, Some(7.5));
        assert_eq!(get("/k3y/health?sleep=27000").unwrap().sleep, Some(7.5));
        assert_eq!(get("/k3y/health?steps=12&rest=900").unwrap(), Health { steps: Some(12), ..Default::default() });
        for bad in ["/k3y/health?rest=900", "/k3y/health?", "/other/health?steps=5", "/k3y/health", "/k3y/health?steps=x"] {
            assert_eq!(get(bad), None, "{bad}");
        }
    }

    #[test]
    fn answers_visitors_and_frees_the_port() {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let at = socket.local_addr().unwrap();
        let (tx, rx) = channel();
        let listener = Listener::serve(socket, "k3y".into(), move |r| tx.send(r).unwrap()).unwrap();
        let ask = |request: &str| {
            let mut s = TcpStream::connect(at).unwrap();
            for piece in request.as_bytes().chunks(8) {
                s.write_all(piece).unwrap();
                sleep(Duration::from_millis(5));
            }
            let mut reply = String::new();
            s.read_to_string(&mut reply).unwrap();
            reply
        };
        drop(TcpStream::connect(at).unwrap()); // hangs up without a word
        assert!(ask("GET /wrong/50 HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 404"));
        assert!(ask("GET /k3y/42 HTTP/1.1\r\n\r\n").ends_with("DeskSpace got 42%"));
        assert!(ask("GET /k3y/health?steps=900 HTTP/1.1\r\n\r\n").ends_with("health numbers"));
        drop(listener);
        let steps = Report::Health(Health { steps: Some(900), ..Default::default() });
        assert_eq!(rx.iter().collect::<Vec<_>>(), [Report::Battery(42), steps]);
        TcpListener::bind(at).unwrap();
    }
}
