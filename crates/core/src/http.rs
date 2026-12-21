//! Small HTTPS requests through Windows' own HTTP stack.

use std::ffi::c_void;
use windows::{Win32::Networking::WinHttp::*, core::HSTRING};

const MAX_BYTES: usize = 5_000_000;

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn open(h: *mut c_void) -> Result<Handle, String> {
    if h.is_null() { Err("no connection".into()) } else { Ok(Handle(h)) }
}

/// Errors never contain the address: calendar addresses are secrets.
pub fn get(url: &str) -> Result<Vec<u8>, String> {
    send("GET", url, None, None)
}

/// A request with an account's token or something to say.
pub fn send(method: &str, url: &str, token: Option<&str>, body: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let rest = url.strip_prefix("https://").ok_or("the address must start with https://")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    if host.is_empty() || host.contains(['@', ':']) || url.contains(char::is_whitespace) {
        return Err("the address isn't valid".into());
    }
    let offline = |_| "no connection".to_string();
    unsafe {
        let session = open(WinHttpOpen(
            &HSTRING::from("DeskSpace/0.1"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            None,
            None,
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 20_000).map_err(offline)?;
        let server = open(WinHttpConnect(session.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT as u16, 0))?;
        let request = open(WinHttpOpenRequest(
            server.0,
            &HSTRING::from(method),
            &HSTRING::from(format!("/{path}")),
            None,
            None,
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let headers: Option<Vec<u16>> = token.map(|t| format!("Authorization: Bearer {t}").encode_utf16().collect());
        let length = body.map_or(0, |b| b.len() as u32);
        WinHttpSendRequest(request.0, headers.as_deref(), body.map(|b| b.as_ptr().cast()), length, length, 0).map_err(offline)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(offline)?;
        let (mut status, mut len) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some((&raw mut status).cast()),
            &mut len,
            std::ptr::null_mut(),
        )
        .map_err(offline)?;
        if status != 200 {
            return Err(format!("the server answered {status}"));
        }
        let mut body = vec![];
        loop {
            let start = body.len();
            body.resize(start + 16 * 1024, 0);
            let mut read = 0;
            WinHttpReadData(request.0, body[start..].as_mut_ptr().cast(), 16 * 1024, &mut read).map_err(offline)?;
            body.truncate(start + read as usize);
            if read == 0 {
                return Ok(body);
            }
            if body.len() > MAX_BYTES {
                return Err("the answer is too big".into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn refuses_odd_addresses() {
        for url in ["http://example.com", "https://", "https://user@example.com/", "https://a b.com/", "file:///c:/x"] {
            assert!(super::get(url).is_err(), "{url}");
        }
    }
}
