//! Reads the placement Little Big Mouse saved, so nothing has to be measured again.

use crate::{Monitor, layout::Rect};
use std::collections::BTreeMap;
use windows::{
    Win32::{Foundation::ERROR_SUCCESS, System::Registry::*},
    core::{HSTRING, PWSTR},
};

const LAYOUTS: &str = r"SOFTWARE\Mgth\LittleBigMouse\Layouts";

fn subkeys(path: &str) -> Vec<String> {
    let mut key = HKEY::default();
    let mut out = vec![];
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return out;
        }
        let mut buf = [0u16; 256];
        loop {
            let mut len = buf.len() as u32;
            let name = Some(PWSTR(buf.as_mut_ptr()));
            if RegEnumKeyExW(key, out.len() as u32, name, &mut len, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        let _ = RegCloseKey(key);
    }
    out
}

fn number(path: &str, name: &str) -> Option<f64> {
    let mut buf = [0u16; 64];
    let mut len = size_of_val(&buf) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            &HSTRING::from(name),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
    }
    .ok()
    .ok()?;
    let text = String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]);
    text.trim().replace(',', ".").parse().ok()
}

/// Little Big Mouse's placement for exactly these monitors, if it has one.
pub fn layout_for(mons: &[Monitor]) -> Option<BTreeMap<String, Rect>> {
    let mut wanted: Vec<_> = mons.iter().map(|m| m.key.as_str()).collect();
    wanted.sort();
    subkeys(LAYOUTS).into_iter().find_map(|layout| {
        let base = format!(r"{LAYOUTS}\{layout}\PhysicalMonitors");
        let mut found = subkeys(&base);
        found.sort();
        if found != wanted {
            return None;
        }
        mons.iter()
            .map(|m| {
                let at = format!(r"{base}\{}", m.key);
                // A layout saved while the monitor was turned the other way would not fit.
                let px = format!(r"{at}\{}", m.key);
                if let (Some(w), Some(h)) = (number(&px, "PixelWidth"), number(&px, "PixelHeight"))
                    && (w < h) != (m.px.w < m.px.h)
                {
                    return None;
                }
                let (x, y) = (number(&at, "XLocationInMm")?, number(&at, "YLocationInMm")?);
                Some((m.key.clone(), Rect { x, y, ..m.mm }))
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Px;

    /// Runs only where Little Big Mouse has this desk saved.
    #[test]
    fn reads_the_saved_desk() {
        let mon = |key: &str, w, h| Monitor {
            key: key.into(),
            name: String::new(),
            path: String::new(),
            px: Px { x: 0, y: 0, w, h },
            mm: Rect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 },
            primary: false,
            scale: 1.0,
            angle: Default::default(),
        };
        let mons = [
            mon("SDC41A3_00_07E7_08", 2560, 1600),
            mon("HPN392F3CM34917K6_31_07E7_A0", 1920, 1080),
            mon("BNQ7F4FEBHCJ02934SL0_32_07E2_5D", 1080, 1920),
        ];
        let Some(found) = layout_for(&mons) else { return eprintln!("no saved layout here, skipped") };
        println!("{found:?}");
        assert_eq!(found["HPN392F3CM34917K6_31_07E7_A0"].y, -336.0);
        // Turned to landscape, the ZOWIE no longer matches what was saved.
        let mut turned = mons.clone();
        turned[2].px = Px { x: 0, y: 0, w: 1920, h: 1080 };
        assert!(layout_for(&turned).is_none());
    }
}
