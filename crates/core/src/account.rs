//! The DeskSpace account: Google sign-in through our own server, saved settings, and what the phone sent there.

use crate::{
    Config,
    config::{self, Health, Phone},
    http, secret,
};
use serde::Deserialize;
use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener},
    time::{Duration, Instant},
};

/// See `cloud/`. Fixed, so a changed settings file can't send the sign-in somewhere else.
/// Set `DESKSPACE_SERVER` when building, for example under `[env]` in `.cargo/config.toml`.
pub const SERVER: &str = match option_env!("DESKSPACE_SERVER") {
    Some(server) => server,
    None => "https://deskspace.example.workers.dev",
};

#[derive(Deserialize)]
pub struct Me {
    pub email: String,
    /// The address the phone's Shortcuts send to.
    pub phone: String,
}

#[derive(Deserialize, Default)]
pub struct Inbox {
    pub battery: Option<Phone>,
    pub health: Option<Health>,
}

fn file() -> std::path::PathBuf {
    config::dir().join("account")
}

fn token() -> Option<String> {
    secret::unprotect(fs::read_to_string(file()).ok()?.trim())
}

pub fn signed_in() -> bool {
    file().exists()
}

/// Opens the browser with `open`, and waits there for Google to send it back to this PC.
pub fn sign_in(open: impl FnOnce(&str)) -> Result<(), String> {
    let failed = || "couldn't start signing in".to_string();
    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| failed())?;
    socket.set_nonblocking(true).map_err(|_| failed())?;
    let port = socket.local_addr().map_err(|_| failed())?.port();
    let (state, verifier) = (secret::random(24).ok_or_else(failed)?, secret::random(24).ok_or_else(failed)?);
    let challenge = secret::sha256(&verifier).ok_or_else(failed)?;
    open(&format!("{SERVER}/login?port={port}&state={state}&challenge={challenge}"));
    let until = Instant::now() + Duration::from_secs(300);
    let code = loop {
        if Instant::now() > until {
            return Err("signing in took too long".into());
        }
        let Ok((mut stream, _)) = socket.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut request = [0; 2048];
        let n = stream.read(&mut request).unwrap_or(0);
        let code = answer_code(&String::from_utf8_lossy(&request[..n]), &state);
        let text = if code.is_some() { "Signed in. You can close this tab and go back to DeskSpace." } else { "Not found" };
        let status = if code.is_some() { "200 OK" } else { "404 Not Found" };
        let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len());
        if let Some(code) = code {
            break code;
        }
    };
    #[derive(Deserialize)]
    struct Token {
        token: String,
    }
    let body = serde_json::json!({ "code": code, "verifier": verifier }).to_string();
    let answer = http::send("POST", &format!("{SERVER}/token"), None, Some(body.as_bytes()))?;
    let Token { token } = serde_json::from_slice(&answer).map_err(|_| failed())?;
    let hidden = secret::protect(&token).ok_or_else(failed)?;
    fs::create_dir_all(config::dir()).and_then(|_| fs::write(file(), hidden)).map_err(|e| format!("couldn't keep the sign-in: {e}"))
}

/// The code in "GET /?code=…&state=… HTTP/1.1", if it answers this sign-in.
fn answer_code(request: &str, state: &str) -> Option<String> {
    let query = request.strip_prefix("GET /?")?.split(' ').next()?;
    let value = |name: &str| query.split('&').find_map(|p| p.strip_prefix(name)?.strip_prefix('='));
    let code = value("code")?;
    (value("state")? == state && !code.is_empty() && code.chars().all(|c| c.is_ascii_hexdigit())).then(|| code.to_string())
}

fn ask(method: &str, path: &str, body: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let token = token().ok_or("sign in first")?;
    let answer = http::send(method, &format!("{SERVER}{path}"), Some(&token), body);
    if answer.as_ref().is_err_and(|e| e.ends_with(" 401")) {
        let _ = fs::remove_file(file());
        return Err("signed out: sign in again".into());
    }
    answer
}

fn read<T: serde::de::DeserializeOwned>(path: &str) -> Result<T, String> {
    serde_json::from_slice(&ask("GET", path, None)?).map_err(|_| "the server's answer made no sense".into())
}

pub fn me() -> Result<Me, String> {
    read("/me")
}

pub fn inbox() -> Result<Inbox, String> {
    read("/inbox")
}

pub fn sign_out() {
    let _ = ask("POST", "/signout", Some(b""));
    let _ = fs::remove_file(file());
}

/// Without what only means something on this PC.
fn portable(config: &Config) -> Config {
    Config { calendar: None, phone: None, tracker: None, ..config.clone() }
}

pub fn upload(config: &Config) -> Result<(), String> {
    let body = serde_json::to_vec(&portable(config)).map_err(|e| e.to_string())?;
    ask("PUT", "/settings", Some(&body)).map(drop).map_err(|e| if e.ends_with(" 413") { "the settings are too big to save".into() } else { e })
}

/// The saved settings, with this PC's own secrets and paths kept from `here`.
pub fn download(here: &Config) -> Result<Config, String> {
    let saved = ask("GET", "/settings", None).map_err(|e| if e.ends_with(" 404") { "nothing is saved to the account yet".into() } else { e })?;
    merge(&saved, here)
}

fn merge(saved: &[u8], here: &Config) -> Result<Config, String> {
    let saved: Config = serde_json::from_slice(saved).map_err(|_| "the saved settings can't be read")?;
    Ok(Config { calendar: here.calendar.clone(), phone: here.phone.clone(), tracker: here.tracker.clone(), ..saved })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_the_answer_to_its_own_sign_in() {
        let get = |q: &str| answer_code(&format!("GET /?{q} HTTP/1.1\r\n"), "abc");
        assert_eq!(get("code=0f&state=abc").as_deref(), Some("0f"));
        assert_eq!(get("code=0f&state=other"), None);
        assert_eq!(get("state=abc"), None);
        assert_eq!(answer_code("GET /favicon.ico HTTP/1.1", "abc"), None);
    }

    #[test]
    fn this_pcs_secrets_stay_here() {
        let here = Config { calendar: Some("aa".into()), phone: Some("bb".into()), fps: 30, ..Config::default() };
        let sent = serde_json::to_vec(&portable(&here)).unwrap();
        assert!(!String::from_utf8_lossy(&sent).contains("\"aa\""));
        let other = Config { phone: Some("cc".into()), fps: 60, ..Config::default() };
        let got = merge(&sent, &other).unwrap();
        assert_eq!((got.fps, got.calendar, got.phone.as_deref()), (30, None, Some("cc")));
    }
}
