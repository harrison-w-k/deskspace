//! Sends colours to the keyboard and the mouse. How both take them was found out by the OpenRGB project.
//!
//! The keyboard shows what it is sent only while that goes on, and otherwise its own lights. The mouse keeps its lights
//! in a memory that wears out when written to, together with its speeds and buttons.

use deskspace_core::{
    config,
    light::{Glow, KEYBOARD, Light, MOUSE, find},
};
use std::{
    fs,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Devices::HumanInterfaceDevice::{HidD_GetFeature, HidD_SetFeature},
        Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE},
        Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
    },
    core::HSTRING,
};

struct Device(HANDLE);

impl Device {
    fn open(part: &str) -> Option<Self> {
        let (path, both) = (HSTRING::from(find(part)?), FILE_SHARE_READ | FILE_SHARE_WRITE);
        let access = (GENERIC_READ | GENERIC_WRITE).0;
        unsafe { CreateFileW(&path, access, both, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok().map(Self) }
    }

    fn send(&self, report: &[u8]) -> bool {
        unsafe { HidD_SetFeature(self.0, report.as_ptr().cast(), report.len() as u32) != 0 }
    }

    fn read(&self, report: &mut [u8]) -> bool {
        unsafe { HidD_GetFeature(self.0, report.as_mut_ptr().cast(), report.len() as u32) != 0 }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// What a device is to show: how, in which colour, and whether it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Show {
    pub light: Light,
    pub rgb: [u8; 3],
    pub moves: bool,
}

/// Lights the keyboard until dropped.
pub struct Keyboard(Arc<Mutex<Show>>);

impl Keyboard {
    pub fn start(show: Show) -> Self {
        let shared = Arc::new(Mutex::new(show));
        let weak = Arc::downgrade(&shared);
        let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || keep_lit(weak));
        Self(shared)
    }

    pub fn set(&self, show: Show) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = show;
    }
}

fn keep_lit(shared: Weak<Mutex<Show>>) {
    let start = Instant::now();
    let mut device = None;
    // Where in an effect it is. Stands still on battery.
    let (mut time, mut last) = (0.0, start);
    while let Some(show) = shared.upgrade().map(|s| *s.lock().unwrap_or_else(|e| e.into_inner())) {
        let Some(keyboard) = &device else {
            device = Device::open(KEYBOARD);
            if device.is_none() {
                sleep(Duration::from_secs(3)); // not connected
            }
            continue;
        };
        if show.moves {
            time += last.elapsed().as_secs_f64();
        }
        last = Instant::now();
        // One that breathes would otherwise stop at any brightness, also none.
        let show = if show.moves || show.light.glow != Glow::Breathe { show } else {
            Show { light: Light { glow: Glow::Still, ..show.light }, ..show }
        };
        if !packets(&show, time).iter().all(|p| keyboard.send(p)) {
            device = None;
            sleep(Duration::from_secs(1));
        }
        sleep(Duration::from_millis(50));
    }
}

/// One picture: an announcement, then 16 lights in each packet. They are counted down each column of keys, then on to
/// the right.
fn packets(show: &Show, time: f64) -> [[u8; 65]; 10] {
    let mut all = [[0; 65]; 10];
    (all[0][1], all[0][2], all[0][9]) = (0x04, 0xF2, 9);
    for i in 0..126 {
        let [r, g, b] = show.light.at(show.rgb, (i / 6) as f32 / 21.0, time);
        let at = 1 + i % 16 * 4;
        all[1 + i / 16][at..at + 4].copy_from_slice(&[0x81, r, g, b]);
    }
    all
}

/// The mouse could not be reached the last time.
pub static MISSED: AtomicBool = AtomicBool::new(false);

/// Has the mouse show this from now on, also without us.
pub fn set_mouse(show: Show) {
    static WANTED: Mutex<Option<Show>> = Mutex::new(None);
    static ONE: Mutex<()> = Mutex::new(());
    *WANTED.lock().unwrap_or_else(|e| e.into_inner()) = Some(show);
    // It takes a moment, and two in a row must not end with the first.
    let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(|| {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let wanted = WANTED.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(show) = wanted {
            MISSED.store(write_mouse(&show).is_none(), Relaxed);
        }
    });
}

fn write_mouse(show: &Show) -> Option<()> {
    let [data, command] = [Device::open(MOUSE[0])?, Device::open(MOUSE[1])?];
    let mut now = [0; 520];
    now[0] = 4;
    if !(command.send(&[5, 0x11, 0, 0, 0, 0]) && data.read(&mut now)) {
        return None;
    }
    let new = changed(&now, show)?;
    if new[0x35..] == now[0x35..] {
        return Some(());
    }
    // Its settings from before we first touched them, in case they are ever needed.
    let kept = config::dir().join("mouse-before.bin");
    if !kept.exists() {
        fs::write(kept, now).ok()?;
    }
    let sent = data.send(&new);
    sleep(Duration::from_millis(100)); // it reads back as zeros until it is done
    sent.then_some(())
}

/// The mouse's settings with other lights, and everything else as it was. None if these can't be its settings.
fn changed(now: &[u8; 520], show: &Show) -> Option<[u8; 520]> {
    // Right after a change it answers with zeros. Written back, those would clear it.
    let whole = now[..2] == [4, 0x11] && now[0x0A..0x2C].iter().any(|&b| b != 0) && now[0x38..0x83].iter().any(|&b| b != 0);
    if !whole {
        return None;
    }
    let mut new = *now;
    new[3] = 0x7B; // this is to be written
    new[6] = 0;
    let light = show.light;
    let level = match light.brightness {
        ..0.34 => 1,
        ..0.67 => 2,
        _ => 4,
    };
    let pace = level << 4 | light.speed as u8;
    // Colours are as dark as they should be. It has them as red, blue, green.
    let [r, g, b] = Light { glow: if light.glow == Glow::Off { Glow::Off } else { Glow::Still }, ..light }.at(show.rgb, 0.0, 0.0);
    match light.glow {
        Glow::Off | Glow::Still => {
            new[0x35] = 2;
            new[0x38..0x3C].copy_from_slice(&[4 << 4, r, b, g]);
        }
        Glow::Breathe => {
            new[0x35] = 10;
            new[0x7D..0x81].copy_from_slice(&[4 << 4 | light.speed as u8, r, b, g]);
        }
        Glow::Cycle => (new[0x35], new[0x54]) = (5, pace),
        Glow::Rainbow => (new[0x35], new[0x36]) = (1, pace),
    }
    Some(new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskspace_core::{config::Tone, light::Speed};

    fn show(glow: Glow) -> Show {
        let light = Light { on: true, glow, color: Tone::Windows, brightness: 0.5, speed: Speed::Fast };
        Show { light, rgb: [200, 100, 50], moves: true }
    }

    #[test]
    fn every_key_is_in_the_packets() {
        let all = packets(&show(Glow::Still), 0.0);
        assert_eq!((all[0][1], all[0][2], all[0][9]), (4, 0xF2, 9));
        assert_eq!(all[1][..9], [0, 0x81, 100, 50, 25, 0x81, 100, 50, 25]);
        assert_eq!(all[1..].iter().flat_map(|p| &p[1..]).filter(|&&b| b == 0x81).count(), 126);
        assert_eq!(all[8][1 + 13 * 4], 0x81);
        assert_eq!(all[8][1 + 14 * 4], 0);
    }

    #[test]
    fn only_the_mouses_lights_change() {
        let mut now = [0; 520];
        (now[0], now[1]) = (4, 0x11);
        (0x0A..0x83).for_each(|i| now[i] = i as u8);
        let differ = |new: &[u8; 520]| (0..520).filter(|&i| new[i] != now[i]).collect::<Vec<_>>();
        let still = changed(&now, &show(Glow::Still)).unwrap();
        assert_eq!(differ(&still), [3, 0x35, 0x38, 0x39, 0x3A, 0x3B]);
        assert_eq!(still[0x35..0x3C], [2, 0x36, 0x37, 0x40, 100, 25, 50]);
        assert_eq!(changed(&now, &show(Glow::Off)).unwrap()[0x39..0x3C], [0; 3]);
        assert_eq!(differ(&changed(&now, &show(Glow::Rainbow)).unwrap()), [3, 0x35, 0x36]);
        assert_eq!(changed(&now, &show(Glow::Cycle)).unwrap()[0x54], 0x23);
        // Half zeros, as it answers just after a change, must never be written back.
        now[0x2C..].fill(0);
        assert_eq!(changed(&now, &show(Glow::Still)), None);
        assert_eq!(changed(&[0; 520], &show(Glow::Still)), None);
    }

    /// On the real keyboard, a rainbow for five seconds: `cargo test -p deskspace keyboard_really -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn keyboard_really_takes_colors() {
        let keyboard = Device::open(KEYBOARD).unwrap();
        let (start, mut sent, mut busy) = (Instant::now(), 0, Duration::ZERO);
        while start.elapsed() < Duration::from_secs(5) {
            let now = Instant::now();
            let all = packets(&show(Glow::Rainbow), start.elapsed().as_secs_f64());
            assert!(all.iter().all(|p| keyboard.send(p)));
            (sent, busy) = (sent + 1, busy + now.elapsed());
            sleep(Duration::from_millis(50));
        }
        println!("{sent} pictures, {:?} each", busy / sent);
    }

    /// On the real mouse: `cargo test -p deskspace mouse_really -- --ignored --nocapture`. Puts back what was there.
    #[test]
    #[ignore]
    fn mouse_really_changes() {
        let read = || {
            let [data, command] = MOUSE.map(|m| Device::open(m).unwrap());
            let mut now = [0; 520];
            now[0] = 4;
            assert!(command.send(&[5, 0x11, 0, 0, 0, 0]) && data.read(&mut now));
            now
        };
        let before = read();
        println!("before {:02x?}", &before[0x35..0x3C]);
        write_mouse(&show(Glow::Still)).unwrap();
        let after = read();
        println!("after  {:02x?}", &after[0x35..0x3C]);
        sleep(Duration::from_secs(2));
        let mut back = before;
        back[3] = 0x7B;
        assert!(Device::open(MOUSE[0]).unwrap().send(&back));
        sleep(Duration::from_millis(100));
        assert_eq!(read()[..], before[..]);
        assert_eq!(after[0x35..0x3C], changed(&before, &show(Glow::Still)).unwrap()[0x35..0x3C]);
        assert_eq!(after[8..0x35], before[8..0x35]);
    }
}
