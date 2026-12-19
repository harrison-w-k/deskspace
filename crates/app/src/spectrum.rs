//! Listens to what the PC is playing and turns it into bars, on its own thread.

use crate::desktop;
use deskspace_core::Monitor;
use std::{
    f32::consts::PI,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Media::Audio::{Endpoints::IAudioMeterInformation, *},
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
    core::Result,
};

pub const BARS: usize = 32;
pub type Bars = [f32; BARS];

const RATE: u32 = 48_000;
/// The weakest sound that counts. Apps turned down to 1% still play around 0.001, and true silence is exactly 0.
const QUIET: f32 = 0.00002;
/// 43 ms of sound: enough to tell bass notes apart, short enough to keep up with the beat.
const WINDOW: usize = 2048;

struct Shared {
    stop: AtomicBool,
    /// Updates since the bars were last drawn. Only the first is announced, so a busy window isn't flooded,
    /// and then one a second in case that message was missed.
    waiting: AtomicU32,
    bars: Mutex<Bars>,
}

/// Runs until dropped.
pub struct Listener(Arc<Shared>);

impl Drop for Listener {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

impl Listener {
    /// `changed` is called whenever there are new bars to draw. With little `jitter` they ease up and down.
    pub fn start(monitor: Monitor, jitter: f32, changed: impl Fn() + Send + 'static) -> Self {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            waiting: AtomicU32::new(0),
            bars: Mutex::new([0.0; BARS]),
        });
        let s = shared.clone();
        let show = move |bars: &Bars| {
            *s.bars.lock().unwrap() = *bars;
            if s.waiting.fetch_add(1, Relaxed) % 30 == 0 {
                changed();
            }
        };
        let s = shared.clone();
        let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || {
            while !s.stop.load(Relaxed) {
                // Only the volume meter is read while it's quiet: an open recording could keep the PC awake.
                if !desktop::covered(std::slice::from_ref(&monitor))[0] && playing().unwrap_or(false) {
                    if let Err(e) = listen(&s, &monitor, jitter, &show) {
                        eprintln!("listening: {e}");
                    }
                    show(&[0.0; BARS]);
                }
                sleep(Duration::from_millis(500));
            }
        });
        Self(shared)
    }

    pub fn bars(&self) -> Bars {
        self.0.waiting.store(0, Relaxed);
        *self.0.bars.lock().unwrap()
    }
}

fn speakers() -> Result<IMMDevice> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        all.GetDefaultAudioEndpoint(eRender, eConsole)
    }
}

fn playing() -> Result<bool> {
    unsafe { Ok(speakers()?.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)?.GetPeakValue()? > QUIET) }
}

/// Draws until told to stop, the screen is covered, or it has been quiet for three seconds.
fn listen(s: &Shared, monitor: &Monitor, jitter: f32, show: &impl Fn(&Bars)) -> Result<()> {
    unsafe {
        let client: IAudioClient = speakers()?.Activate(CLSCTX_ALL, None)?;
        // One channel of floats at a known rate; Windows converts whatever the speakers use.
        let format = WAVEFORMATEX {
            wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 4,
            nBlockAlign: 4,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let flags =
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &format, None)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;

        let mut analyser = Analyser::new(jitter);
        let mut sound = [0.0f32; WINDOW];
        let (mut heard, mut looked) = (Instant::now(), Instant::now());
        while !s.stop.load(Relaxed) && heard.elapsed() < Duration::from_secs(3) {
            if looked.elapsed() > Duration::from_secs(1) {
                looked = Instant::now();
                if desktop::covered(std::slice::from_ref(monitor))[0] {
                    break;
                }
            }
            let mut fresh = false;
            while capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                let new = if silent { &[][..] } else { std::slice::from_raw_parts(data.cast::<f32>(), frames as usize) };
                let n = (frames as usize).min(WINDOW);
                sound.copy_within(n.., 0);
                let tail = &mut sound[WINDOW - n..];
                if silent { tail.fill(0.0) } else { tail.copy_from_slice(&new[new.len() - n..]) }
                if new.iter().any(|x| x.abs() > QUIET) {
                    heard = Instant::now();
                }
                fresh = true;
                capture.ReleaseBuffer(frames)?;
            }
            if !fresh {
                sound.fill(0.0); // nothing is playing at all
            }
            show(analyser.bars(&sound));
            sleep(Duration::from_millis(33));
        }
        client.Stop()
    }
}

struct Analyser {
    bars: Bars,
    /// The loudest recent bar. Others are drawn relative to it, so quiet music fills the widget too.
    loudest: f32,
    /// How much of the way up a bar goes at once, and how far down.
    rise: f32,
    fall: f32,
}

impl Analyser {
    fn new(jitter: f32) -> Self {
        // As made, at 0.6: up at once, and down nearly as fast, so it twitches with every beat.
        Self { bars: [0.0; BARS], loudest: 0.0, rise: (0.3 + 1.2 * jitter).min(1.0), fall: 0.03 + 0.25 * jitter }
    }

    fn bars(&mut self, sound: &[f32; WINDOW]) -> &Bars {
        let mut re: Vec<f32> = sound
            .iter()
            .enumerate()
            .map(|(i, x)| x * (0.5 - 0.5 * (2.0 * PI * i as f32 / WINDOW as f32).cos()))
            .collect();
        let mut im = vec![0.0; WINDOW];
        fft(&mut re, &mut im);
        // Each bar covers the same musical distance, from 40 Hz to 14 kHz.
        let edge = |i: usize| 40.0 * 350f32.powf(i as f32 / BARS as f32) * WINDOW as f32 / RATE as f32;
        let mut now = [0.0f32; BARS];
        for (i, bar) in now.iter_mut().enumerate() {
            let from = edge(i) as usize;
            let to = (edge(i + 1) as usize).max(from + 1);
            let peak = (from..to).map(|k| re[k].hypot(im[k])).fold(0.0, f32::max) / (WINDOW as f32 / 4.0);
            // Music gets weaker towards the treble; lift it so the right side moves too.
            *bar = peak * (1.0 + i as f32 / 4.0);
        }
        self.loudest = now.iter().copied().fold(self.loudest * 0.995, f32::max).max(0.0001);
        for (bar, n) in self.bars.iter_mut().zip(now) {
            // 45 dB from bottom to top.
            let level = (1.0 + 20.0 * (n / self.loudest).max(1e-6).log10() / 45.0).clamp(0.0, 1.0);
            *bar = if level > *bar { *bar + (level - *bar) * self.rise } else { level.max(*bar - self.fall) };
        }
        &self.bars
    }
}

/// In-place radix-2 FFT. The length must be a power of two.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    for i in 1..n {
        let j = i.reverse_bits() >> (usize::BITS - n.trailing_zeros());
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut half = 1;
    while half < n {
        for k in 0..half {
            let (sin, cos) = (-PI * k as f32 / half as f32).sin_cos();
            for a in (k..n).step_by(half * 2) {
                let b = a + half;
                let (x, y) = (re[b] * cos - im[b] * sin, re[b] * sin + im[b] * cos);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        half *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, loud: f32) -> [f32; WINDOW] {
        std::array::from_fn(|i| loud * (2.0 * PI * hz * i as f32 / RATE as f32).sin())
    }

    #[test]
    fn a_tone_lights_its_own_bar_then_fades() {
        // Bar i starts at 40 * 350^(i/32) Hz.
        for (hz, loud) in [(100.0f32, 0.5), (1000.0, 0.0005), (8000.0, 0.5)] {
            let want = ((hz / 40.0).ln() / 350f32.ln() * BARS as f32) as i32;
            let mut a = Analyser::new(0.6);
            let bars = *a.bars(&tone(hz, loud));
            let top = (0..BARS).max_by(|&x, &y| bars[x].total_cmp(&bars[y])).unwrap() as i32;
            assert!((top - want).abs() <= 1, "{hz} Hz lit bar {top}, not {want}");
            assert!(bars[top as usize] > 0.99 && bars[(top as usize + 15) % BARS] < 0.3, "{bars:?}");
            for _ in 0..20 {
                a.bars(&[0.0; WINDOW]);
            }
            assert_eq!(a.bars, [0.0; BARS]);
        }
    }

    /// What the visualizer gets from whatever is playing now:
    /// `cargo test --release -p deskspace hears -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn hears() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mons = deskspace_core::placed_monitors(&deskspace_core::Config::load());
        for (m, covered) in mons.iter().zip(desktop::covered(&mons)) {
            println!("{}: covered {covered}", m.name);
        }
        let nowhere = Monitor {
            px: deskspace_core::Px {
                x: 90_000,
                y: 0,
                w: 10,
                h: 10,
            },
            ..mons[0].clone()
        };
        let mut listener = Listener::start(nowhere.clone(), 0.6, || {});
        for i in 0..24 {
            if i == 8 {
                // As after a settings change.
                drop(listener);
                listener = Listener::start(nowhere.clone(), 0.6, || {});
                println!("started over");
            }
            sleep(Duration::from_millis(500));
            let meter = unsafe {
                speakers()
                    .unwrap()
                    .Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)
            };
            let level = unsafe { meter.unwrap().GetPeakValue() }.unwrap();
            let bars = listener.bars().map(|b| char::from(b'0' + (b * 9.0) as u8));
            println!("meter {level:.5}  bars {}", bars.iter().collect::<String>());
        }
    }
}
