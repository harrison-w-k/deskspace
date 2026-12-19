//! Draws widgets with made-up contents, the way the app draws them, so a style can be seen before it is used.

use deskspace_core::{
    WidgetKind,
    config::{Card, Face, Ink, Style, Vital, Weight},
};
use eframe::egui::{Color32, ColorImage};
use windows::{
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        Imaging::*,
    },
    core::{HSTRING, Interface, PCWSTR, Result, w},
};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    /// Each widget and its box: left, top, width, height.
    pub parts: Vec<(WidgetKind, [f32; 4])>,
    /// Pixels for each of those units.
    pub scale: f32,
    pub style: Style,
    pub tone: [u8; 3],
    pub accent: [u8; 3],
    pub face: Face,
    pub seconds: bool,
    pub h24: bool,
    pub fahrenheit: bool,
    pub forecast: bool,
    pub city: String,
    pub vitals: Vec<Vital>,
    pub note: String,
    pub countdown: Option<(String, i64)>,
    pub world: Vec<String>,
}

const CHARGED: [u8; 3] = [86, 204, 164];
const ICON: PCWSTR = w!("Segoe Fluent Icons");

#[derive(Clone, Copy, PartialEq)]
enum Text {
    Normal,
    Bold,
    /// For large numbers.
    Light,
    Icon,
}

struct Pen<'a> {
    to: ID2D1RenderTarget,
    write: IDWriteFactory,
    style: &'a Style,
    ink: [u8; 3],
    tone: [u8; 3],
}

type Box4 = [f32; 4];

pub fn draw(wic: &IWICImagingFactory, s: &Sample, [w, h]: [u32; 2]) -> Result<ColorImage> {
    // Blocky widgets are drawn small, then every pixel becomes a square.
    let block = if s.style.blocky { (s.scale.round() as u32).max(2) } else { 1 };
    let (sw, sh) = (w.div_ceil(block), h.div_ceil(block));
    let mut pixels = vec![0u8; (sw * sh * 4) as usize];
    unsafe {
        let bitmap = wic.CreateBitmap(sw, sh, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand)?;
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let to = factory.CreateWicBitmapRenderTarget(&bitmap, &D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        })?;
        to.SetTextAntialiasMode(match s.style.blocky {
            true => D2D1_TEXT_ANTIALIAS_MODE_ALIASED,
            false => D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
        });
        if s.style.blocky {
            to.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        }
        let ink = match s.style.ink {
            // White on a white card can't be read.
            Ink::White if s.style.card == Card::Light && s.style.card_alpha > 0.5 => [24, 27, 34],
            Ink::White => [255; 3],
            Ink::Accent => s.accent,
            Ink::Own(c) => c,
        };
        let pen = Pen { to, write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?, style: &s.style, ink, tone: s.tone };
        pen.to.BeginDraw();
        pen.to.Clear(Some(&D2D1_COLOR_F::default()));
        let k = s.scale / block as f32;
        let mut drawn = Ok(());
        for &(kind, [x, y, w, h]) in &s.parts {
            pen.to.SetTransform(&Matrix3x2 { m11: k, m12: 0.0, m21: 0.0, m22: k, m31: x * k, m32: y * k });
            drawn = drawn.and_then(|_| pen.widget(kind, (w, h), s));
        }
        pen.to.EndDraw(None, None).and(drawn)?;
        bitmap.cast::<IWICBitmapSource>()?.CopyPixels(std::ptr::null(), sw * 4, &mut pixels)?;
    }
    let fade = s.style.opacity.clamp(0.0, 1.0);
    let at = |i: u32| {
        let from = ((i / w / block * sw + i % w / block) * 4) as usize;
        let [b, g, r, a] = [0, 1, 2, 3].map(|c| (pixels[from + c] as f32 * fade) as u8);
        Color32::from_rgba_premultiplied(r, g, b, a)
    };
    Ok(ColorImage::new([w as usize, h as usize], (0..w * h).map(at).collect()))
}

impl Pen<'_> {
    fn widget(&self, kind: WidgetKind, (w, h): (f32, f32), s: &Sample) -> Result<()> {
        let left = |text: &str, y: f32, size: f32, alpha: f32, how: Text| {
            self.text(text, [18.0, y, w - 36.0, size * 1.5], size, self.ink, alpha, how, DWRITE_TEXT_ALIGNMENT_LEADING)
        };
        let right = |text: &str, y: f32, size: f32, alpha: f32, how: Text| {
            self.text(text, [18.0, y, w - 36.0, size * 1.5], size, self.ink, alpha, how, DWRITE_TEXT_ALIGNMENT_TRAILING)
        };
        let middle = |text: &str, at: Box4, size: f32, alpha: f32, how: Text| {
            self.text(text, at, size, self.ink, alpha, how, DWRITE_TEXT_ALIGNMENT_CENTER)
        };
        if !matches!(kind, WidgetKind::Goodnight | WidgetKind::Visualizer) {
            self.card([0.0, 0.0, w, h])?;
        }
        match kind {
            WidgetKind::Clock => match s.face {
                Face::Digital => {
                    let (size, half) = if s.seconds { (48.0, 13.0) } else { (60.0, 15.0) };
                    left(if s.seconds { "10:24:36" } else { "10:24" }, (h - size * 1.5) / 2.0, size, 0.96, Text::Light)?;
                    if !s.h24 { right("AM", 50.0, half, 0.6, Text::Normal)? }
                }
                Face::Stacked => {
                    middle("10", [0.0, 2.0, w, h / 2.0], 98.0, 0.96, Text::Bold)?;
                    self.text("24", [0.0, h / 2.0 - 6.0, w, h / 2.0], 98.0, self.tone, 1.0, Text::Light, DWRITE_TEXT_ALIGNMENT_CENTER)?;
                }
                Face::Analog => self.hands((w, h), s.seconds)?,
                Face::Words => {
                    left("Twenty-four", 18.0, 30.0, 0.96, Text::Bold)?;
                    left("past ten", 58.0, 30.0, 0.8, Text::Light)?;
                }
            },
            WidgetKind::Date => {
                left("Saturday", 14.0, 16.0, 0.95, Text::Bold)?;
                right("December 19", 14.0, 16.0, 0.7, Text::Normal)?;
            }
            WidgetKind::Media => {
                self.fill([12.0, 12.0, 64.0, 64.0], 10.0, self.tone, 0.85)?;
                middle("\u{E8D6}", [12.0, 12.0, 64.0, 64.0], 24.0, 0.9, Text::Icon)?;
                let beside = |text, y, size, alpha, how| {
                    self.text(text, [90.0, y, w - 106.0, 20.0], size, self.ink, alpha, how, DWRITE_TEXT_ALIGNMENT_LEADING)
                };
                beside("Song title", 9.0, 14.0, 0.95, Text::Bold)?;
                beside("Artist", 28.0, 12.0, 0.65, Text::Normal)?;
                for (i, glyph) in ["\u{E892}", "\u{E769}", "\u{E893}"].into_iter().enumerate() {
                    middle(glyph, [88.0 + 34.0 * i as f32, 48.0, 34.0, 34.0], 15.0, 0.9, Text::Icon)?;
                }
            }
            WidgetKind::Weather => {
                let t = |f: i32, c: i32| if s.fahrenheit { f } else { c };
                left(&format!("{}°", t(64, 18)), 6.0, 44.0, 0.96, Text::Light)?;
                right("Partly cloudy", 12.0, 14.0, 0.95, Text::Bold)?;
                right(&format!("{}° / {}°", t(68, 20), t(52, 11)), 32.0, 13.0, 0.7, Text::Normal)?;
                right(&s.city, 51.0, 12.0, 0.55, Text::Normal)?;
                if s.forecast {
                    let wide = (w - 20.0) / 5.0;
                    for (i, day) in ["Sun", "Mon", "Tue", "Wed", "Thu"].into_iter().enumerate() {
                        let x = 10.0 + wide * i as f32;
                        middle(day, [x, 94.0, wide, 18.0], 12.0, 0.65, Text::Normal)?;
                        middle(["\u{E706}", "\u{E753}"][i % 2], [x, 114.0, wide, 26.0], 18.0, 0.9, Text::Icon)?;
                        middle(&format!("{}°", t(66, 19) - i as i32), [x, 144.0, wide, 20.0], 14.0, 0.95, Text::Bold)?;
                    }
                }
            }
            WidgetKind::Claude => {
                for (i, (name, used, resets)) in
                    [("Claude, 5 hours", 32, "Resets in 2h 10m"), ("Claude, week", 61, "Resets in 3d 4h")].into_iter().enumerate()
                {
                    let y = 10.0 + 54.0 * i as f32;
                    left(name, y, 14.0, 0.95, Text::Bold)?;
                    right(&format!("{used}% used"), y, 14.0, 0.95, Text::Normal)?;
                    self.bar(y + 24.0, w, used, self.tone)?;
                    left(resets, y + 32.0, 12.0, 0.65, Text::Normal)?;
                }
            }
            WidgetKind::Vitals => {
                for (i, vital) in s.vitals.iter().enumerate() {
                    let (name, value, full) = match vital {
                        Vital::Processor => ("Processor", "18%  ·  54°C", 18),
                        Vital::Graphics => ("Graphics", "42%  ·  61°C", 42),
                        Vital::Memory => ("Memory", "9.8 of 16 GB", 61),
                        Vital::Disk => ("Disk", "592 of 927 GB", 64),
                        Vital::Network => ("Network", "2.4 MB/s", 12),
                        Vital::Battery => ("Battery", "87%", 87),
                    };
                    let y = 8.0 + 37.0 * i as f32;
                    left(name, y, 14.0, 0.95, Text::Bold)?;
                    right(value, y, 14.0, 0.95, Text::Normal)?;
                    self.bar(y + 23.0, w, full, self.tone)?;
                }
            }
            WidgetKind::Phone => {
                left("iPhone", 10.0, 14.0, 0.95, Text::Bold)?;
                right("76%", 10.0, 14.0, 0.95, Text::Normal)?;
                self.bar(34.0, w, 76, CHARGED)?;
                left("Updated 12m ago", 42.0, 12.0, 0.65, Text::Normal)?;
            }
            WidgetKind::Calendar => {
                for (i, (title, when)) in
                    [("Coffee with Sam", "Today 2:00 PM"), ("Dentist", "Mon 9:30 AM"), ("Dinner", "Tue 7:00 PM")].into_iter().enumerate()
                {
                    let y = 10.0 + 44.0 * i as f32;
                    self.fill([16.0, y + 6.0, 3.0, 32.0], 1.5, self.tone, 1.0)?;
                    let line = |text, y, size, alpha, how| {
                        self.text(text, [28.0, y, w - 44.0, 20.0], size, self.ink, alpha, how, DWRITE_TEXT_ALIGNMENT_LEADING)
                    };
                    line(title, y + 2.0, 14.0, 0.95, Text::Bold)?;
                    line(when, y + 21.0, 12.0, 0.65, Text::Normal)?;
                }
            }
            WidgetKind::Month => {
                left("December", 10.0, 15.0, 0.95, Text::Bold)?;
                let wide = (w - 24.0) / 7.0;
                for (i, day) in ["M", "T", "W", "T", "F", "S", "S"].into_iter().enumerate() {
                    middle(day, [12.0 + wide * i as f32, 40.0, wide, 20.0], 11.0, 0.5, Text::Normal)?;
                }
                for day in 1..=31 {
                    let at = day; // the 1st of December 2026 is a Tuesday
                    let place = [12.0 + wide * (at % 7) as f32, 62.0 + 33.0 * (at / 7) as f32, wide, 28.0];
                    if day == 19 {
                        let [x, y, w, h] = place;
                        self.fill([x + w / 2.0 - 13.0, y + h / 2.0 - 13.0, 26.0, 26.0], 13.0, self.tone, 1.0)?;
                    }
                    middle(&day.to_string(), place, 13.0, if day < 19 { 0.5 } else { 0.95 }, Text::Normal)?;
                }
            }
            WidgetKind::Note => {
                let text = if s.note.trim().is_empty() { "A note to yourself" } else { &s.note };
                self.text(text, [18.0, 14.0, w - 36.0, h - 28.0], 15.0, self.ink, 0.92, Text::Normal, DWRITE_TEXT_ALIGNMENT_JUSTIFIED)?;
            }
            WidgetKind::Countdown => {
                let (name, days) = s.countdown.clone().unwrap_or(("Something nice".into(), 12));
                left(&days.to_string(), 8.0, 48.0, 0.96, Text::Light)?;
                right(&name, 20.0, 15.0, 0.95, Text::Bold)?;
                right(if days == 1 { "day to go" } else { "days to go" }, 44.0, 13.0, 0.65, Text::Normal)?;
            }
            WidgetKind::World => {
                let own = ["Seoul".to_string(), "London".into()];
                let names = if s.world.is_empty() { &own[..] } else { &s.world[..] };
                for (i, name) in names.iter().take(6).enumerate() {
                    let y = 8.0 + 40.0 * i as f32;
                    left(name, y + 6.0, 14.0, 0.95, Text::Bold)?;
                    let hour = (10 + 5 * i) % 24;
                    right(&format!("{}:24", if s.h24 { hour } else { (hour + 11) % 12 + 1 }), y, 22.0, 0.95, Text::Light)?;
                }
            }
            WidgetKind::Goodnight => middle("\u{E708}", [0.0, 0.0, w, h], 20.0, 0.92, Text::Icon)?,
            WidgetKind::Visualizer => {
                let wave = |i: usize| {
                    let x = i as f32 / 120.0 * 2.0 - 1.0;
                    let up = (1.0 - x * x).powi(2) * ((x * 34.0).sin() * 0.6 + (x * 71.0).sin() * 0.4);
                    Vector2 { x: (x + 1.0) * w / 2.0, y: h / 2.0 - up * h * 0.42 }
                };
                let points: Vec<_> = (0..=120).map(wave).collect();
                for two in points.windows(2) {
                    self.stroke(two[0], two[1], 3.0, self.tone, 0.95)?;
                }
            }
        }
        Ok(())
    }

    fn hands(&self, (w, h): (f32, f32), seconds: bool) -> Result<()> {
        let (cx, cy, r) = (w / 2.0, h / 2.0, w.min(h) / 2.0 - 10.0);
        let at = |turn: f32, far: f32| {
            let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
            Vector2 { x: cx + sin * far * r, y: cy - cos * far * r }
        };
        for i in 0..12 {
            let turn = i as f32 / 12.0;
            let (from, alpha) = if i % 3 == 0 { (0.84, 0.95) } else { (0.92, 0.5) };
            self.stroke(at(turn, from), at(turn, 0.99), 3.0, self.ink, alpha)?;
        }
        self.stroke(at(0.0, 0.0), at((10.0 + 24.0 / 60.0) / 12.0, 0.52), 6.0, self.ink, 0.96)?;
        self.stroke(at(0.0, 0.0), at(24.0 / 60.0, 0.78), 4.0, self.ink, 0.96)?;
        if seconds {
            self.stroke(at(0.6, -0.15), at(0.6, 0.84), 2.0, self.tone, 1.0)?;
        }
        self.fill([cx - 5.0, cy - 5.0, 10.0, 10.0], 5.0, self.tone, 1.0)
    }

    fn card(&self, at: Box4) -> Result<()> {
        let (radius, alpha) = (self.style.corners, self.style.card_alpha);
        unsafe {
            let color = match self.style.card {
                Card::None => return Ok(()),
                Card::Outline => {
                    let brush = self.to.CreateSolidColorBrush(&rgb(self.ink, alpha.max(0.25)), None)?;
                    let inside = [at[0] + 1.0, at[1] + 1.0, at[2] - 2.0, at[3] - 2.0];
                    self.to.DrawRoundedRectangle(&rounded(inside, radius), &brush, 1.5, None);
                    return Ok(());
                }
                Card::Dark => [10, 12, 18],
                Card::Light => [250; 3],
                Card::Tinted => self.tone,
            };
            let brush = self.to.CreateSolidColorBrush(&rgb(color, alpha), None)?;
            self.to.FillRoundedRectangle(&rounded(at, radius), &brush);
        }
        Ok(())
    }

    fn bar(&self, y: f32, w: f32, percent: u32, color: [u8; 3]) -> Result<()> {
        let wide = w - 36.0;
        self.fill([18.0, y, wide, 6.0], 3.0, self.ink, 0.25)?;
        self.fill([18.0, y, wide * percent as f32 / 100.0, 6.0], 3.0, color, 1.0)
    }

    fn fill(&self, at: Box4, radius: f32, color: [u8; 3], alpha: f32) -> Result<()> {
        unsafe {
            let brush = self.to.CreateSolidColorBrush(&rgb(color, alpha), None)?;
            self.to.FillRoundedRectangle(&rounded(at, radius), &brush);
        }
        Ok(())
    }

    fn stroke(&self, from: Vector2, to: Vector2, thick: f32, color: [u8; 3], alpha: f32) -> Result<()> {
        unsafe {
            let brush = self.to.CreateSolidColorBrush(&rgb(color, alpha), None)?;
            self.to.DrawLine(from, to, &brush, thick, None);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn text(
        &self,
        text: &str,
        at: Box4,
        size: f32,
        color: [u8; 3],
        alpha: f32,
        how: Text,
        align: DWRITE_TEXT_ALIGNMENT,
    ) -> Result<()> {
        let family = match (&self.style.font, how) {
            (_, Text::Icon) => HSTRING::from_wide(unsafe { ICON.as_wide() }),
            (Some(own), _) => HSTRING::from(own),
            (None, Text::Light) => HSTRING::from("Segoe UI Variable Display"),
            (None, _) => HSTRING::from("Segoe UI Variable Text"),
        };
        let weight = match (self.style.weight, how) {
            (_, Text::Icon) => DWRITE_FONT_WEIGHT_NORMAL,
            (Weight::Light, _) => DWRITE_FONT_WEIGHT_LIGHT,
            (Weight::Bold, _) => DWRITE_FONT_WEIGHT_BOLD,
            (Weight::Mixed, Text::Bold) => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            (Weight::Mixed, Text::Light) => DWRITE_FONT_WEIGHT_LIGHT,
            (Weight::Mixed, Text::Normal) => DWRITE_FONT_WEIGHT_NORMAL,
        };
        // Only the note has several lines.
        let lines = align == DWRITE_TEXT_ALIGNMENT_JUSTIFIED;
        unsafe {
            let (slope, width) = (DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL);
            let format = self.write.CreateTextFormat(&family, None, weight, slope, width, size, w!("en-us"))?;
            format.SetTextAlignment(if lines { DWRITE_TEXT_ALIGNMENT_LEADING } else { align })?;
            if !lines {
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            }
            let text = if self.style.capitals && how != Text::Icon { text.to_uppercase() } else { text.into() };
            let wide: Vec<u16> = text.encode_utf16().collect();
            let layout = self.write.CreateTextLayout(&wide, &format, at[2], at[3])?;
            let shadow = self.to.CreateSolidColorBrush(&rgb([0; 3], 0.64 * self.style.shadow), None)?;
            let brush = self.to.CreateSolidColorBrush(&rgb(color, alpha), None)?;
            let dark = self.ink.iter().all(|c| *c < 90);
            let around = [(0.0, -0.8), (-1.0, 0.0), (1.0, 0.0), (0.0, 1.0), (0.0, 2.0)].map(|by| (by, &shadow));
            let around = around.into_iter().filter(|_| !dark && self.style.shadow > 0.0);
            for ((x, y), brush) in around.chain([((0.0, 0.0), &brush)]) {
                self.to.DrawTextLayout(Vector2 { x: at[0] + x, y: at[1] + y }, &layout, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
        }
        Ok(())
    }
}

fn rounded([x, y, w, h]: Box4, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(w / 2.0).min(h / 2.0);
    D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }, radiusX: radius, radiusY: radius }
}

fn rgb(c: [u8; 3], a: f32) -> D2D1_COLOR_F {
    let [r, g, b] = c.map(|c| c as f32 / 255.0);
    D2D1_COLOR_F { r, g, b, a }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every widget in every built-in style draws something inside its box.
    #[test]
    fn every_widget_has_a_sample() {
        crate::pictures::start_com();
        let wic = crate::pictures::factory().unwrap();
        for (i, kind) in WidgetKind::ALL.into_iter().enumerate() {
            let (_, style) = crate::looks::styles().swap_remove(i % crate::looks::styles().len());
            let sample = Sample {
                parts: vec![(kind, [0.0, 0.0, 300.0, 200.0])],
                scale: 1.0,
                style,
                tone: [90, 160, 250],
                accent: [90, 160, 250],
                face: Face::Analog,
                seconds: true,
                h24: false,
                fahrenheit: true,
                forecast: true,
                city: "Springfield".into(),
                vitals: Vital::ALL.into(),
                note: "Water the plants".into(),
                countdown: None,
                world: vec![],
            };
            let image = draw(&wic, &sample, [300, 200]).unwrap();
            assert!(image.pixels().iter().filter(|p| p.a() > 60).count() > 60, "{kind:?}");
        }
    }
}
