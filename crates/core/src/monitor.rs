use crate::layout::{Angle, Px, Rect};
use windows::{
    Win32::{
        Foundation::{LPARAM, RECT},
        Graphics::Gdi::*,
        System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY, RegGetValueW},
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::{EDD_GET_DEVICE_INTERFACE_NAME, MONITORINFOF_PRIMARY},
        },
    },
    core::{BOOL, HSTRING, PCWSTR, w},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    /// Stable identity from the EDID, in Little Big Mouse's format.
    pub key: String,
    pub name: String,
    /// Windows' device interface path, which the wallpaper API uses as its monitor id.
    pub path: String,
    pub px: Px,
    /// Place and size in the room, in millimetres.
    pub mm: Rect,
    pub angle: Angle,
    pub primary: bool,
    pub scale: f32,
}

/// Identifies a set of connected monitors, whatever order Windows lists them in.
pub fn set_key(mons: &[Monitor]) -> String {
    let mut keys: Vec<_> = mons
        .iter()
        .map(|m| if m.px.h > m.px.w { format!("{}_portrait", m.key) } else { m.key.clone() })
        .collect();
    keys.sort();
    keys.join("+")
}

struct Edid {
    key: String,
    name: Option<String>,
    size_mm: Option<(f64, f64)>,
    /// The size came in whole centimetres, so its shape is off by a few percent.
    rough: bool,
}

fn parse_edid(e: &[u8]) -> Option<Edid> {
    if e.len() < 128 || e[..8] != [0, 255, 255, 255, 255, 255, 255, 0] {
        return None;
    }
    let id = u16::from_be_bytes([e[8], e[9]]);
    let letter = |shift: u16| (b'@' + ((id >> shift) & 31) as u8) as char;
    let text = |tag: u8| {
        e[54..126].chunks(18).find(|d| d[..3] == [0, 0, 0] && d[3] == tag).map(|d| {
            let s: String = d[5..].iter().take_while(|&&b| b != b'\n').map(|&b| b as char).collect();
            s.trim().to_string()
        })
    };
    let key = format!(
        "{}{}{}{:04X}{}_{:02X}_{:04X}_{:02X}",
        letter(10),
        letter(5),
        letter(0),
        u16::from_le_bytes([e[10], e[11]]),
        text(0xFF).unwrap_or_default(),
        e[16],
        1990 + e[17] as u16,
        e[127]
    );
    // The preferred timing gives millimetres; the header only whole centimetres.
    let (w, h) = (e[66] as u16 | (e[68] as u16 >> 4) << 8, e[67] as u16 | (e[68] as u16 & 15) << 8);
    let rough = e[54..56] == [0, 0] || w == 0 || h == 0;
    let size_mm = if !rough {
        Some((w as f64, h as f64))
    } else if e[21] > 0 && e[22] > 0 {
        Some((e[21] as f64 * 10.0, e[22] as f64 * 10.0))
    } else {
        None
    };
    Some(Edid { key, name: text(0xFC), size_mm, rough })
}

fn read_edid(path: &str) -> Option<Edid> {
    // \\?\DISPLAY#SDC41A3#4&36409b60&0&UID8388688#{guid}
    let mut parts = path.split('#').skip(1);
    let key = format!(
        r"SYSTEM\CurrentControlSet\Enum\DISPLAY\{}\{}\Device Parameters",
        parts.next()?,
        parts.next()?
    );
    let mut buf = [0u8; 1024];
    let mut len = buf.len() as u32;
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(key),
            w!("EDID"),
            RRF_RT_REG_BINARY,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
    }
    .ok()
    .ok()?;
    parse_edid(&buf[..len as usize])
}

fn wide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())])
}

/// Connected monitors at their real size; `mm` positions are still to be set.
pub fn connected() -> Vec<Monitor> {
    unsafe extern "system" fn each(h: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        unsafe { (*(out.0 as *mut Vec<HMONITOR>)).push(h) };
        true.into()
    }
    let mut handles: Vec<HMONITOR> = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut handles as isize));
    }
    let mut mons: Vec<Monitor> = handles.into_iter().filter_map(describe).collect();
    // Two identical monitors without serial numbers would share a key.
    for i in 1..mons.len() {
        let twins = mons[..i].iter().filter(|m| m.key.split('#').next() == Some(&mons[i].key)).count();
        if twins > 0 {
            mons[i].key += &format!("#{}", twins + 1);
        }
    }
    mons
}

fn describe(h: HMONITOR) -> Option<Monitor> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut dev = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    let (mut dpi, mut dpi_y) = (96, 96);
    unsafe {
        GetMonitorInfoW(h, (&raw mut info).cast()).ok().ok()?;
        let _ = EnumDisplayDevicesW(PCWSTR(info.szDevice.as_ptr()), 0, &mut dev, EDD_GET_DEVICE_INTERFACE_NAME);
        let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
    }
    let r = info.monitorInfo.rcMonitor;
    let px = Px { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
    let path = wide(&dev.DeviceID);
    let edid = read_edid(&path);
    // Without an EDID (virtual displays), assume about 96 pixels per inch at the current scaling.
    let mm_per_px = 25.4 / dpi as f64;
    let (w, h) = match edid.as_ref().and_then(|e| e.size_mm) {
        Some((w, h)) if (w < h) != (px.w < px.h) => (h, w),
        Some(size) => size,
        None => (px.w as f64 * mm_per_px, px.h as f64 * mm_per_px),
    };
    let (w, h) = if edid.as_ref().is_some_and(|e| e.rough) {
        // Keep the diagonal, take the shape from the (square) pixels.
        let mm = w.hypot(h) / (px.w as f64).hypot(px.h as f64);
        (px.w as f64 * mm, px.h as f64 * mm)
    } else {
        (w, h)
    };
    let model = path.split('#').nth(1).unwrap_or("display").to_string();
    let (key, name) = match edid {
        Some(e) => (e.key, e.name),
        None => (model.clone(), None),
    };
    Some(Monitor {
        key,
        name: name.filter(|n| !n.is_empty()).unwrap_or(model),
        path,
        px,
        mm: Rect { x: 0.0, y: 0.0, w, h },
        angle: Angle::default(),
        primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        scale: dpi as f32 / 96.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_edid() {
        let mut e = [0u8; 128];
        e[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
        // HPN, product 392F, week 0x31, 2023
        let id = (8u16 << 10) | (16 << 5) | 14;
        e[8..10].copy_from_slice(&id.to_be_bytes());
        e[10..12].copy_from_slice(&0x392Fu16.to_le_bytes());
        (e[16], e[17], e[127]) = (0x31, 33, 0xA0);
        // 527 x 296 mm
        (e[54], e[66], e[67], e[68]) = (1, 0x0F, 0x28, 0x21);
        e[72..90].copy_from_slice(b"\0\0\0\xFF\x003CM34917K6\n  ");
        e[90..108].copy_from_slice(b"\0\0\0\xFC\0HP M24h\n     ");
        let got = parse_edid(&e).unwrap();
        assert_eq!(got.key, "HPN392F3CM34917K6_31_07E7_A0");
        assert_eq!(got.name.as_deref(), Some("HP M24h"));
        assert_eq!(got.size_mm, Some((527.0, 296.0)));
        assert!(parse_edid(&e[..100]).is_none());
    }

    #[test]
    fn finds_this_pcs_monitors() {
        for m in connected() {
            println!("{m:?}");
            assert!(m.px.w > 0 && m.mm.w > 0.0);
        }
    }
}
