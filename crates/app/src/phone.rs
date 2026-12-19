//! Receives the phone's battery level. A Shortcut on the phone opens `http://<this PC>:8377/<key>/<level>`.
//!
//! Anyone on the network can connect, so a request has a fixed size, two seconds in all, and must know the key.

use deskspace_core::config::PHONE_PORT;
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

/// Runs until dropped.
pub struct Listener {
    pub key: String,
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    pub fn start(key: String, got: impl Fn(u8) + Send + 'static) -> io::Result<Self> {
        // Debug builds stay off the network, so testing doesn't make Windows ask about the firewall.
        let on = if cfg!(debug_assertions) { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
        Self::serve(TcpListener::bind((on, PHONE_PORT))?, key, got)
    }

    fn serve(socket: TcpListener, key: String, got: impl Fn(u8) + Send + 'static) -> io::Result<Self> {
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
                        if let Ok(Some(level)) = answer(stream, &expected) {
                            got(level);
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

fn answer(mut stream: TcpStream, key: &str) -> io::Result<Option<u8>> {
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
    let level = level(&String::from_utf8_lossy(&request[..n]), key);
    let (status, text) = match level {
        Some(level) => ("200 OK", format!("DeskSpace got {level}%")),
        None => ("404 Not Found", "Not found".into()),
    };
    // The level counts even if the phone has already hung up.
    let reply = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    let _ = stream.write_all(reply.as_bytes());
    Ok(level)
}

/// "GET /<key>/85 HTTP/1.1". Phones may also write 85% or 85.0.
fn level(request: &str, key: &str) -> Option<u8> {
    let rest = request.strip_prefix("GET /")?.strip_prefix(key)?.strip_prefix('/')?;
    rest.split([' ', '%', '.', ',']).next()?.parse().ok().filter(|&l| l <= 100)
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
    fn answers_visitors_and_frees_the_port() {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let at = socket.local_addr().unwrap();
        let (tx, rx) = channel();
        let listener = Listener::serve(socket, "k3y".into(), move |l| tx.send(l).unwrap()).unwrap();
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
        drop(listener);
        assert_eq!(rx.iter().collect::<Vec<_>>(), [42]);
        TcpListener::bind(at).unwrap();
    }
}
