//! Pictures the window shows: thumbnails, stills and samples of widgets. One thread makes them, so the window never
//! waits for a file.

use crate::sample::{self, Sample};
use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, channel},
};
use windows::{
    Win32::{
        Foundation::{GENERIC_READ, GENERIC_WRITE, SIZE},
        Graphics::{Gdi::*, Imaging::*},
        System::Com::*,
        UI::Shell::*,
    },
    core::{HSTRING, Interface, Result},
};

/// What a picture is made from.
pub enum Art {
    /// A picture, or the thumbnail Explorer would show for anything else. Covers the size asked for.
    File(PathBuf),
    Bytes(&'static [u8]),
    /// With colours changed as `Look::matrix` says.
    Tuned(Box<Art>, [[f32; 4]; 3]),
    /// In other colours: dark, middle and bright.
    Painted(Box<Art>, [[u8; 3]; 3]),
    Sample(Box<Sample>),
    /// A font, and the pixels for each point.
    Lettering(String, f32),
}

#[derive(Default)]
struct Slot {
    /// What `texture` was made from, and what has been asked for since.
    key: String,
    asked: Option<String>,
    texture: Option<TextureHandle>,
    /// The part of the picture that stands out most.
    striking: Option<[u8; 3]>,
    used: u64,
}

pub struct Pictures {
    ask: Sender<(String, String, Art, [u32; 2])>,
    made: Receiver<(String, String, Option<ColorImage>)>,
    slots: HashMap<String, Slot>,
}

/// About two windows full. Those in view are kept in any case.
const KEPT: usize = 48;

impl Pictures {
    pub fn new(ctx: &egui::Context) -> Self {
        let (ask, asked) = channel::<(String, String, Art, [u32; 2])>();
        let (done, made) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            start_com();
            let Ok(wic) = factory() else { return };
            while let Ok((slot, key, art, size)) = asked.recv() {
                let image = make(&wic, &art, size).ok();
                if done.send((slot, key, image)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Self { ask, made, slots: HashMap::new() }
    }

    /// The newest picture for a place in the window. Until one made from `key` is ready, that is the one before it.
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        slot: &str,
        key: &str,
        size: [u32; 2],
        art: impl FnOnce() -> Art,
    ) -> Option<TextureHandle> {
        let at = self.slots.entry(slot.to_string()).or_default();
        at.used = ctx.cumulative_pass_nr();
        // One at a time for each place, so dragging a slider doesn't make a queue.
        if at.key != key && at.asked.is_none() {
            at.asked = Some(key.to_string());
            let _ = self.ask.send((slot.to_string(), key.to_string(), art(), size));
        }
        at.texture.clone()
    }

    pub fn striking(&self, slot: &str) -> Option<[u8; 3]> {
        self.slots.get(slot)?.striking
    }

    /// Takes in what is finished, and lets go of what hasn't been shown for a while.
    pub fn tidy(&mut self, ctx: &egui::Context) {
        while let Ok((name, key, image)) = self.made.try_recv() {
            let Some(slot) = self.slots.get_mut(&name) else { continue };
            slot.asked = None;
            slot.key = key;
            slot.striking = image.as_ref().and_then(striking);
            slot.texture = image.map(|i| ctx.load_texture(name, i, TextureOptions::LINEAR));
        }
        if self.slots.len() > KEPT {
            let now = ctx.cumulative_pass_nr();
            self.slots.retain(|_, s| s.asked.is_some() || s.used + 3 > now);
        }
    }

    /// For another page: frees the pictures of the one before.
    pub fn clear(&mut self) {
        self.slots.retain(|name, s| s.asked.is_some() || name == "showing" || name.starts_with("still"));
    }

    pub fn busy(&self) -> bool {
        self.slots.values().any(|s| s.asked.is_some())
    }
}

pub fn start_com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

pub fn factory() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

fn make(wic: &IWICImagingFactory, art: &Art, size: [u32; 2]) -> Result<ColorImage> {
    match art {
        Art::File(path) => cover(wic, &file(wic, path, size)?, size),
        Art::Bytes(bytes) => unsafe {
            let stream = wic.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            cover(wic, &decoder.GetFrame(0)?.cast()?, size)
        },
        Art::Tuned(art, m) => {
            let mut image = make(wic, art, size)?;
            for p in image.pixels_mut() {
                let [r, g, b, _] = p.to_array().map(|c| c as f32 / 255.0);
                let [r, g, b] = m.map(|m| ((m[0] * r + m[1] * g + m[2] * b + m[3]) * 255.0).clamp(0.0, 255.0) as u8);
                *p = Color32::from_rgb(r, g, b);
            }
            Ok(image)
        }
        Art::Painted(art, [dark, middle, bright]) => {
            let mut image = make(wic, art, size)?;
            for p in image.pixels_mut() {
                let light = (p.r() as f32 * 0.2126 + p.g() as f32 * 0.7152 + p.b() as f32 * 0.0722) / 255.0;
                // Effects are mostly dark, so the middle colour comes well before half brightness.
                let (from, to, k) = if light < 0.35 { (dark, middle, light / 0.35) } else { (middle, bright, (light - 0.35) / 0.65) };
                let [r, g, b] = std::array::from_fn(|i| (from[i] as f32 + (to[i] as f32 - from[i] as f32) * k) as u8);
                *p = Color32::from_rgb(r, g, b);
            }
            Ok(image)
        }
        Art::Sample(sample) => sample::draw(sample, size),
        Art::Lettering(font, scale) => sample::lettering(wic, font, *scale, size),
    }
}

fn file(wic: &IWICImagingFactory, path: &Path, [w, h]: [u32; 2]) -> Result<IWICBitmapSource> {
    let name = HSTRING::from(path);
    unsafe {
        if let Ok(decoder) = wic.CreateDecoderFromFilename(&name, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand) {
            return decoder.GetFrame(0)?.cast();
        }
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&name, None)?;
        let large = SIZE { cx: w as i32, cy: h as i32 };
        let bitmap = item.GetImage(large, SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY)?;
        let copy = wic.CreateBitmapFromHBITMAP(bitmap, HPALETTE::default(), WICBitmapIgnoreAlpha);
        let _ = DeleteObject(bitmap.into());
        copy?.cast()
    }
}

/// Scaled and cut to fill the size asked for.
fn cover(wic: &IWICImagingFactory, from: &IWICBitmapSource, [w, h]: [u32; 2]) -> Result<ColorImage> {
    unsafe {
        let (mut fw, mut fh) = (0, 0);
        from.GetSize(&mut fw, &mut fh)?;
        let k = (w as f64 / fw.max(1) as f64).max(h as f64 / fh.max(1) as f64);
        let (sw, sh) = (((fw as f64 * k).ceil() as u32).max(w), ((fh as f64 * k).ceil() as u32).max(h));
        let scaled = wic.CreateBitmapScaler()?;
        scaled.Initialize(from, sw, sh, WICBitmapInterpolationModeFant)?;
        // Last, because the scaler hands out blue before red whatever it is given.
        let colors = wic.CreateFormatConverter()?;
        let (kind, none) = (WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom);
        colors.Initialize(&scaled, &GUID_WICPixelFormat32bppRGBA, kind, None, 0.0, none)?;
        let part = WICRect { X: ((sw - w) / 2) as i32, Y: ((sh - h) / 2) as i32, Width: w as i32, Height: h as i32 };
        let mut pixels = vec![0; (w * h * 4) as usize];
        colors.CopyPixels(&part, w * 4, &mut pixels)?;
        pixels.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        Ok(ColorImage::from_rgba_premultiplied([w as usize, h as usize], &pixels))
    }
}

/// The average of the most colourful tenth of a picture, made bright enough to see.
fn striking(image: &ColorImage) -> Option<[u8; 3]> {
    let mut all: Vec<(u32, [u8; 3])> = image
        .pixels()
        .iter()
        .step_by(7)
        .map(|p| {
            let c = [p.r(), p.g(), p.b()];
            let (most, least) = (*c.iter().max().unwrap() as u32, *c.iter().min().unwrap() as u32);
            ((most - least) * (most + 40), c)
        })
        .collect();
    let part = all.len() / 10;
    if part == 0 {
        return None;
    }
    all.select_nth_unstable_by_key(part, |(how, _)| std::cmp::Reverse(*how));
    let sum = all[..part].iter().fold([0u32; 3], |s, (_, c)| std::array::from_fn(|i| s[i] + c[i] as u32));
    Some(crate::system::visible(sum.map(|s| (s / part as u32) as u8)))
}

pub fn write_png(file: &Path, image: &ColorImage) -> Result<()> {
    let [w, h] = image.resolution().map(|s| s as u32);
    let pixels: Vec<u8> = image.pixels().iter().flat_map(|p| [p.b(), p.g(), p.r()]).collect();
    unsafe {
        let wic = factory()?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(file), GENERIC_WRITE.0)?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame: IWICBitmapFrameEncode = frame.expect("made when there is no error");
        frame.Initialize(None)?;
        frame.SetSize(w, h)?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format)?;
        frame.WritePixels(h, w * 3, &pixels)?;
        frame.Commit()?;
        encoder.Commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_cut_and_tuned_to_order() {
        start_com();
        // Left half red, right half blue.
        let pixels = (0..64 * 16).map(|i| if i % 64 < 32 { Color32::RED } else { Color32::BLUE }).collect();
        let path = std::env::temp_dir().join("deskspace-test-picture.png");
        write_png(&path, &ColorImage::new([64, 16], pixels)).unwrap();
        let wic = factory().unwrap();
        let image = make(&wic, &Art::File(path.clone()), [8, 8]).unwrap();
        assert_eq!((image.resolution(), image.pixels()[0], image.pixels()[7]), ([8, 8], Color32::RED, Color32::BLUE));
        let grey = deskspace_core::config::Look { saturation: -1.0, ..Default::default() }.matrix();
        let image = make(&wic, &Art::Tuned(Box::new(Art::File(path.clone())), grey), [8, 8]).unwrap();
        let p = image.pixels()[0];
        assert!(p.r() == p.g() && p.g() == p.b(), "{p:?}");
        let _ = std::fs::remove_file(path);
        assert!(make(&wic, &Art::File("no such file".into()), [8, 8]).is_err());
    }

    #[test]
    fn the_striking_colour_is_not_the_common_one() {
        let pixels = (0..1000).map(|i| if i % 5 == 0 { Color32::from_rgb(230, 40, 60) } else { Color32::from_gray(90) });
        let [r, g, b] = striking(&ColorImage::new([100, 10], pixels.collect())).unwrap();
        assert!(r > g + 60 && r > b + 60, "{r} {g} {b}");
    }
}
