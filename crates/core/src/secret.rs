//! Encrypts the calendar address so only this Windows user can read it.

use windows::Win32::{
    Foundation::{HLOCAL, LocalFree},
    Security::Cryptography::*,
};

fn run(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if protect {
            CryptProtectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        } else {
            CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        Some(bytes)
    }
}

pub fn protect(text: &str) -> Option<String> {
    Some(run(text.as_bytes(), true)?.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn unprotect(hex: &str) -> Option<String> {
    let bytes: Option<Vec<u8>> = hex
        .as_bytes()
        .chunks(2)
        .map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
        .collect();
    String::from_utf8(run(&bytes?, false)?).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn round_trip() {
        let hidden = super::protect("https://example.com/secret").unwrap();
        assert!(!hidden.contains("secret"));
        assert_eq!(super::unprotect(&hidden).as_deref(), Some("https://example.com/secret"));
        assert_eq!(super::unprotect("zz"), None);
    }
}
