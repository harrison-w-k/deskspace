//! `deskspace --still`: draws each monitor's part of the wallpaper once and gives it to Windows as
//! the normal desktop wallpaper, then exits. Nothing stays in memory for it.

use crate::{
    gpu::{EFFECT_START, Gpu, Part, Source, made},
    view,
};
use deskspace_core::{Config, Monitor, State, Wallpaper, config, placed_monitors};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use windows::{
    Win32::{
        Foundation::{GENERIC_READ, GENERIC_WRITE},
        Graphics::{Direct3D11::*, Dxgi::Common::*, Imaging::*},
        System::Com::*,
        UI::Shell::*,
    },
    core::{HSTRING, PWSTR, Result},
};

/// Windows' own wallpaper from before DeskSpace replaced it.
#[derive(Default, Serialize, Deserialize)]
struct Original {
    position: i32,
    paths: BTreeMap<String, String>,
}

fn take(s: PWSTR) -> String {
    unsafe {
        let text = s.to_string().unwrap_or_default();
        CoTaskMemFree(Some(s.0.cast()));
        text
    }
}

/// The wallpaper's path, or a copy of what Windows cached if the file has since been deleted.
fn keep(path: String) -> String {
    if path.is_empty() || Path::new(&path).exists() {
        return path;
    }
    let cached = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    let copy = config::dir().join("original-wallpaper.jpg");
    let saved = fs::create_dir_all(config::dir()).and_then(|_| fs::copy(cached, &copy));
    saved.map(|_| copy.to_string_lossy().into_owned()).unwrap_or(path)
}

pub fn run() -> Result<()> {
    let mut config = Config::load();
    config.wallpaper = config.showing(&State::load()).clone();
    let mons = placed_monitors(&config);
    let folder = config::dir().join("stills");
    let backup = config::dir().join("original.json");
    let desktop: IDesktopWallpaper = unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)? };
    let mut original: Original =
        fs::read(&backup).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();

    if config.wallpaper == Wallpaper::Windows {
        for (monitor, path) in &original.paths {
            unsafe {
                // A monitor that isn't connected now can't be set; nothing else to do for it.
                let _ = desktop.SetWallpaper(&HSTRING::from(monitor), &HSTRING::from(path));
            }
        }
        if !original.paths.is_empty() {
            unsafe { desktop.SetPosition(DESKTOP_WALLPAPER_POSITION(original.position))? };
        }
        let _ = fs::remove_file(backup);
        let _ = fs::remove_dir_all(folder);
        return Ok(());
    }

    let first_time = original.paths.is_empty();
    for m in &mons {
        let now = unsafe { desktop.GetWallpaper(&HSTRING::from(&m.path)) }.map(take).unwrap_or_default();
        if !Path::new(&now).starts_with(&folder) && !original.paths.contains_key(&m.path) {
            original.paths.insert(m.path.clone(), keep(now));
        }
    }
    if first_time {
        original.position = unsafe { desktop.GetPosition() }?.0;
    }
    fs::create_dir_all(&folder)?;
    fs::write(&backup, serde_json::to_vec_pretty(&original).unwrap_or_default())?;

    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let files = render(&config, &mons, &folder, &stamp.to_string(), EFFECT_START)?;
    unsafe {
        desktop.SetPosition(DWPOS_FILL)?;
        for (m, file) in mons.iter().zip(&files) {
            desktop.SetWallpaper(&HSTRING::from(&m.path), &HSTRING::from(file.as_path()))?;
        }
    }
    // Old ones go last, so Windows always has a file to show.
    for old in fs::read_dir(&folder)?.flatten().map(|e| e.path()) {
        if !files.contains(&old) {
            let _ = fs::remove_file(old);
        }
    }
    Ok(())
}

/// Draws every monitor's part into `folder`, one PNG each, in the order of `mons`. `at` is the second of an effect.
pub fn render(config: &Config, mons: &[Monitor], folder: &Path, name: &str, at: f32) -> Result<Vec<PathBuf>> {
    let gpu = Gpu::new()?;
    let mut source = gpu.open(config, mons)?;
    match &mut source {
        Source::Video(v) => drop(v.next(|_| true)?),
        Source::Effect { time, .. } => *time = at,
        _ => {}
    }
    mons.iter()
        .enumerate()
        .map(|(i, m)| {
            let part = Part::of(m, mons, &source, config, false);
            let file = folder.join(format!("{name}-{i}.png"));
            save(&gpu, &source, &part, view::home(mons), &file)?;
            Ok(file)
        })
        .collect()
}

fn save(gpu: &Gpu, source: &Source, part: &Part, eye: view::Eye, file: &Path) -> Result<()> {
    let (w, h) = part.pixels;
    let mut desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
        ..Default::default()
    };
    unsafe {
        let (mut drawn, mut readable) = (None, None);
        gpu.device.CreateTexture2D(&desc, None, Some(&mut drawn))?;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        gpu.device.CreateTexture2D(&desc, None, Some(&mut readable))?;
        let (drawn, readable): (ID3D11Texture2D, ID3D11Texture2D) = (made(drawn)?, made(readable)?);
        gpu.draw(source, part, eye, &gpu.target(&drawn)?)?;
        gpu.ctx.CopyResource(&readable, &drawn);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        gpu.ctx.Map(&readable, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let pixels = std::slice::from_raw_parts(map.pData.cast(), (map.RowPitch * h) as usize);
        let wrote = write_png(file, w, h, map.RowPitch, pixels);
        gpu.ctx.Unmap(&readable, 0);
        wrote
    }
}

/// The file Windows shows on a monitor.
pub fn shown(monitor: &str) -> Result<String> {
    unsafe {
        let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        desktop.GetWallpaper(&HSTRING::from(monitor)).map(take)
    }
}

/// The most striking colour of a picture, worked out from a copy of 64 by 64 pixels. None if it is all greys.
pub fn tone(file: &str) -> Option<u32> {
    const SIDE: u32 = 64;
    let mut pixels = vec![0u8; (SIDE * SIDE * 4) as usize];
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let open = wic.CreateDecoderFromFilename(&HSTRING::from(file), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand);
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&open.ok()?.GetFrame(0).ok()?, SIDE, SIDE, WICBitmapInterpolationModeFant).ok()?;
        let rgb = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGR, &scaler).ok()?;
        rgb.CopyPixels(std::ptr::null(), SIDE * 4, &mut pixels).ok()?;
    }
    striking(&pixels)
}

fn striking(pixels: &[u8]) -> Option<u32> {
    // Strong colours count for more. Each hue's share, and its red, green and blue.
    let mut hues = [[0f32; 4]; 24];
    for p in pixels.chunks_exact(4) {
        let [b, g, r] = [p[0], p[1], p[2]].map(|c| c as f32);
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        let strong = most - least;
        if strong < 20.0 {
            continue;
        }
        let hue = match most {
            m if m == r => (g - b) / strong + 6.0,
            m if m == g => (b - r) / strong + 2.0,
            _ => (r - g) / strong + 4.0,
        };
        let weight = (strong / 255.0).powi(2);
        for (sum, part) in hues[(hue * 4.0) as usize % 24].iter_mut().zip([1.0, r, g, b]) {
            *sum += weight * part;
        }
    }
    // A hue together with the two beside it, as a colour rarely stops where one of these does.
    let near = |i: usize, part: usize| [23, 0, 1].map(|by| hues[(i + by) % 24][part]).iter().sum::<f32>();
    let best = (0..24).max_by(|&a, &b| near(a, 0).total_cmp(&near(b, 0)))?;
    let all = near(best, 0);
    let [r, g, b] = [1, 2, 3].map(|part| (near(best, part) / all.max(1e-6)) as u32);
    (all > 0.001 * pixels.len() as f32 / 4.0).then_some(r << 16 | g << 8 | b)
}

pub fn write_png(file: &Path, w: u32, h: u32, stride: u32, pixels: &[u8]) -> Result<()> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(file), GENERIC_WRITE.0)?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let frame = made(frame)?;
        frame.Initialize(None)?;
        frame.SetSize(w, h)?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format)?;
        // The encoder takes 24-bit rows; the GPU gives 32-bit ones.
        let source = wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGR, stride, pixels)?;
        frame.WriteSource(&source, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskspace_core::{Px, Rect};

    #[test]
    fn the_striking_colour_is_the_strong_one() {
        // Mostly dull blue-grey, some orange of two kinds, and one green pixel (blue, green, red).
        let dull = [[60u8, 45, 40, 0]; 80].as_flattened().to_vec();
        let bright = [[[20u8, 120, 240, 0]; 8], [[30, 140, 250, 0]; 8]].as_flattened().as_flattened().to_vec();
        let green = vec![0u8, 255, 0, 0];
        let [_, r, g, b] = striking(&[dull.clone(), bright, green].concat()).unwrap().to_be_bytes();
        assert!((238..252).contains(&r) && (118..142).contains(&g) && b < 32, "{r} {g} {b}");
        assert_eq!(striking(&[128; 400]), None);

        // And from a real file: a green band across grey.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let file = std::env::temp_dir().join(format!("deskspace-tone-{}.png", std::process::id()));
        let pixels: Vec<_> = (0..200 * 100).flat_map(|i| if i < 200 * 20 { [40u8, 200, 60, 255] } else { [90; 4] }).collect();
        write_png(&file, 200, 100, 800, &pixels).unwrap();
        let found = tone(&file.to_string_lossy());
        let _ = fs::remove_file(&file);
        let [_, r, g, b] = found.unwrap().to_be_bytes();
        assert!(r.abs_diff(60) < 12 && g.abs_diff(200) < 12 && b.abs_diff(40) < 12, "{r} {g} {b}");
    }

    /// Renders a three-screen desk without needing the screens. Needs a GPU, so it only runs on request:
    /// `DESKSPACE_OUT=folder cargo test -p deskspace desk -- --ignored`
    /// `DESKSPACE_FILE` picks a video, image, effect or scene instead of Aurora; `DESKSPACE_ONE` draws one screen,
    /// and `DESKSPACE_AT` is the second of the effect.
    #[test]
    #[ignore]
    fn desk() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        // `DESKSPACE_CONFIG` is settings to use: {"angles": {"left": {"turn": -30}}, "colors": ...}
        let config = std::env::var("DESKSPACE_CONFIG").unwrap_or("{}".into());
        let config: Config = serde_json::from_str(&config).unwrap();
        let mon = |key: &str, px: (i32, i32, i32, i32), mm: (f64, f64, f64, f64)| Monitor {
            key: key.into(),
            name: String::new(),
            path: String::new(),
            px: Px { x: px.0, y: px.1, w: px.2, h: px.3 },
            mm: Rect { x: mm.0, y: mm.1, w: mm.2, h: mm.3 },
            primary: key == "laptop",
            scale: 1.0,
            angle: config.angles.get(key).copied().unwrap_or_default(),
        };
        let mons = [
            mon("left", (-1080, -320, 1080, 1920), (-434.0, -405.0, 299.0, 531.0)),
            mon("top", (307, -1080, 1920, 1080), (-95.0, -336.0, 527.0, 296.0)),
            mon("laptop", (0, 0, 2560, 1600), (0.0, 0.0, 344.0, 215.0)),
        ];
        let mons = if std::env::var("DESKSPACE_ONE").is_ok() { &mons[2..] } else { &mons[..] };
        let wallpaper = match std::env::var("DESKSPACE_FILE") {
            Ok(f) if f.ends_with(".mp4") => Wallpaper::Video { path: f.into() },
            Ok(f) if f.ends_with(".pkg") => Wallpaper::Scene { path: f.into() },
            Ok(f) if config::EFFECTS.contains(&f.as_str()) => Wallpaper::Effect { name: f },
            Ok(f) => Wallpaper::Image { path: f.into() },
            Err(_) => Wallpaper::Effect { name: "Aurora".into() },
        };
        let at = std::env::var("DESKSPACE_AT").map_or(EFFECT_START, |t| t.parse().unwrap());
        let out = PathBuf::from(std::env::var("DESKSPACE_OUT").expect("set DESKSPACE_OUT"));
        let files = render(&Config { wallpaper, ..config }, mons, &out, "desk", at).unwrap();
        assert!(files.iter().all(|f| f.metadata().unwrap().len() > 1000));
    }

    /// What one frame of each effect costs the GPU, on one 2560x1600 screen:
    /// `cargo test --release -p deskspace cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cost() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mons = [Monitor {
            key: String::new(),
            name: String::new(),
            path: String::new(),
            px: Px { x: 0, y: 0, w: 2560, h: 1600 },
            mm: Rect { x: 0.0, y: 0.0, w: 344.0, h: 215.0 },
            primary: true,
            scale: 1.0,
            angle: Default::default(),
        }];
        let gpu = Gpu::new().unwrap();
        for name in config::EFFECTS {
            let config = Config { wallpaper: Wallpaper::Effect { name: name.into() }, ..Default::default() };
            let source = gpu.open(&config, &mons).unwrap();
            let part = Part::of(&mons[0], &mons, &source, &config, true);
            let mut desc = D3D11_TEXTURE2D_DESC {
                Width: part.pixels.0,
                Height: part.pixels.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                ..Default::default()
            };
            let (mut drawn, mut readable) = (None, None);
            unsafe { gpu.device.CreateTexture2D(&desc, None, Some(&mut drawn)) }.unwrap();
            (desc.Usage, desc.BindFlags, desc.CPUAccessFlags) =
                (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
            unsafe { gpu.device.CreateTexture2D(&desc, None, Some(&mut readable)) }.unwrap();
            let (drawn, readable): (ID3D11Texture2D, ID3D11Texture2D) = (drawn.unwrap(), readable.unwrap());
            let target = gpu.target(&drawn).unwrap();
            let frames = |n: u32| {
                let started = std::time::Instant::now();
                for _ in 0..n {
                    gpu.draw(&source, &part, view::home(&mons), &target).unwrap();
                }
                unsafe {
                    // Reading it back waits for the GPU to finish.
                    gpu.ctx.CopyResource(&readable, &drawn);
                    let mut map = D3D11_MAPPED_SUBRESOURCE::default();
                    gpu.ctx.Map(&readable, 0, D3D11_MAP_READ, 0, Some(&mut map)).unwrap();
                    gpu.ctx.Unmap(&readable, 0);
                }
                started.elapsed() / n
            };
            frames(100); // up to speed first
            println!("{name}: {:?} a frame at {:?}", frames(300), part.pixels);
        }
    }
}
