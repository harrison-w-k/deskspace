//! Draws the widgets. Each is a small see-through window, painted only when its content changes.

pub mod data;
mod example;
mod extras;
mod figure;

use data::{Bars, Command, Event, Limit, Limits, Media, Vitals, Weather};
use figure::Pixel;
use chrono::{DateTime, Local, NaiveDate, Timelike};
use deskspace_core::{
    Config, Monitor, WidgetKind,
    config::{Ai, Align, Card, Done, Edge, Face, Finish, Health, Ink, Phone, Style as Look, Weight},
    place::{self, full_size},
};
pub use example::preview;
pub use extras::{Tap, habit_tap};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    f32::consts::PI,
    path::Path,
};
use windows::{
    Win32::{
        Foundation::{COLORREF, E_FAIL, GENERIC_WRITE, HWND, POINT, RECT, SIZE},
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::*,
            Imaging::*,
        },
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        },
        UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
    },
    core::{HSTRING, Interface, PCWSTR, Result, w},
};
use windows_numerics::Vector2;

#[derive(Default)]
pub struct Data {
    pub weather: Option<std::result::Result<Weather, String>>,
    pub calendar: Option<std::result::Result<Vec<Event>, String>>,
    /// Days of this month with events.
    pub busy: std::collections::BTreeSet<NaiveDate>,
    /// From `Painter::note_height`.
    pub note_height: f32,
    pub claude: Option<std::result::Result<Limits, String>>,
    pub gemini: Option<std::result::Result<Limits, String>>,
    pub chatgpt: Option<std::result::Result<Limits, String>>,
    pub bars: Bars,
    pub media: Option<Media>,
    pub phone: Option<Phone>,
    pub health: Option<Health>,
    /// False when another program has the port.
    pub phone_listening: bool,
    pub vitals: Option<Vitals>,
    pub done: Done,
    /// The day of the habit tracker that was clicked, if not today.
    pub habit_day: Option<NaiveDate>,
}

impl Data {
    pub fn limits(&self, plan: Ai) -> &Option<std::result::Result<Limits, String>> {
        match plan {
            Ai::Claude => &self.claude,
            Ai::Gemini => &self.gemini,
            Ai::Chatgpt => &self.chatgpt,
        }
    }
}

pub const COVER: f32 = 64.0;
const BUTTON: f32 = 34.0;
/// Stands for the chosen colour of text wherever something is drawn.
const WHITE: u32 = 0xFFFFFF;
const DARK: u32 = 0x16181D;
const NEARLY_OUT: u32 = 0xF04B4B;
const CHARGED: u32 = 0x56CCA4;
const PLAIN_EVENT: u32 = 0x4B99D2;
const PORT_TAKEN: &str = "Another app uses its port";

type Box4 = (f32, f32, f32, f32);

/// Width and height at 100% scaling, for what it shows now.
pub fn size(config: &Config, kind: WidgetKind, data: &Data, m: &Monitor) -> (f32, f32) {
    let (w, h) = full_size(config, kind, m);
    let h = match kind {
        kind if extras::unset(config, kind) => 52.0,
        WidgetKind::Note => data.note_height,
        // A line for a plan still loading or in trouble, two bars for one that answered.
        WidgetKind::Ai => {
            let plans = config.ai.iter().map(|&plan| matches!(data.limits(plan), Some(Ok(_))));
            let tail = if plans.clone().next_back() == Some(true) { 16.0 } else { 0.0 };
            plans.map(|ok| if ok { 108.0 } else { 52.0 }).sum::<f32>().max(52.0) + tail
        }
        WidgetKind::Weather if !matches!(data.weather, Some(Ok(_))) => 52.0,
        WidgetKind::Vitals if data.vitals.is_none() => 52.0,
        WidgetKind::Phone if data.phone.is_none() => 52.0,
        WidgetKind::Health if data.health.is_none() => 52.0,
        WidgetKind::Calendar => match &data.calendar {
            Some(Ok(events)) if !events.is_empty() => 20.0 + 44.0 * events.len().min(5) as f32,
            _ => 52.0,
        },
        _ => h,
    };
    (w, h)
}

/// Has nothing to show until something is chosen in the settings, which a click opens.
pub fn unset(config: &Config, kind: WidgetKind) -> bool {
    match kind {
        WidgetKind::Weather => config.city.is_none(),
        WidgetKind::Calendar => config.calendar.is_none(),
        WidgetKind::Phone | WidgetKind::Health => no_phone(config),
        _ => extras::unset(config, kind),
    }
}

/// Neither the address for this network nor an account is there for a phone to report to.
fn no_phone(config: &Config) -> bool {
    config.phone.is_none() && !deskspace_core::account::signed_in()
}

/// The colour chosen in Windows' settings, light enough to see on a dark wallpaper.
pub fn accent() -> u32 {
    let (mut color, mut size) = (0u32, 4);
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\DWM"),
            w!("AccentColor"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut color).cast()),
            Some(&mut size),
        )
    };
    // Stored as alpha, blue, green, red.
    if read.is_ok() { visible(color.swap_bytes() >> 8) } else { CHARGED }
}

/// How bright a colour looks, 0 to 255.
fn bright(color: u32) -> f32 {
    let [_, r, g, b] = color.to_be_bytes().map(|c| c as f32);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Mixes in white until the colour is about as bright as mid grey, which keeps its hue.
pub fn visible(color: u32) -> u32 {
    let white = ((128.0 - bright(color)) / (255.0 - bright(color)).max(1.0)).max(0.0);
    let [_, r, g, b] = color.to_be_bytes().map(|c| (c as f32 + (255.0 - c as f32) * white).round() as u32);
    r << 16 | g << 8 | b
}

fn own([r, g, b]: [u8; 3]) -> u32 {
    u32::from_be_bytes([0, r, g, b])
}

/// The same colour, no brighter than `most`.
fn darker(color: u32, most: f32) -> u32 {
    let part = (most / bright(color).max(1.0)).min(1.0);
    let [_, r, g, b] = color.to_be_bytes().map(|c| (c as f32 * part) as u32);
    r << 16 | g << 8 | b
}

/// Where the first of the three media buttons starts.
fn buttons(align: Align) -> f32 {
    match align {
        Align::Left => 88.0,
        Align::Center => 137.0,
        Align::Right => 188.0,
    }
}

/// The media button at a point of the widget.
pub fn media_button(align: Align, x: f32, y: f32) -> Option<Command> {
    let x = x - buttons(align);
    if y < 48.0 || x < 0.0 {
        return None;
    }
    [Command::Previous, Command::Toggle, Command::Next].get((x / BUTTON) as usize).copied()
}

pub struct Painter {
    target: ID2D1DCRenderTarget,
    write: IDWriteFactory,
    /// For text, and for the large numbers.
    fonts: [HSTRING; 2],
    /// Of text without a card behind it, and with one.
    inks: [u32; 2],
    /// The one for the widget being drawn.
    ink: Cell<u32>,
    /// The same.
    align: Cell<Align>,
    /// Goodnight is on, so nothing is made brighter.
    night: Cell<bool>,
    tone: u32,
    look: Look,
    round_ends: ID2D1StrokeStyle,
    /// The visualizer's bitmap, kept while it moves.
    canvas: RefCell<Option<Canvas>>,
}

/// One for each widget that looks different, and one for all others.
pub struct Painters {
    usual: Painter,
    own: BTreeMap<WidgetKind, Painter>,
}

impl Painters {
    /// `tone` tells the highlight colour of a look.
    pub fn new(config: &Config, tone: impl Fn(&Look) -> u32) -> Result<Self> {
        let usual = Painter::new(&config.style, tone(&config.style))?;
        let shown = config.looks.keys().filter(|k| config.widgets.contains_key(k));
        let dress = |&kind| {
            let look = config.look(kind);
            (kind, usual.dressed(&look, tone(&look)))
        };
        Ok(Self { own: shown.map(dress).collect(), usual })
    }

    pub fn of(&self, kind: WidgetKind) -> &Painter {
        self.own.get(&kind).unwrap_or(&self.usual)
    }
}

/// How solid a light card and an outline are. Below half they would be neither one thing nor the other, so the lower
/// part of the scale does more.
fn solid(alpha: f32) -> f32 {
    1.0 - (1.0 - alpha) * (1.0 - alpha)
}

/// A bitmap to draw on.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut Pixel,
    w: i32,
    h: i32,
}

impl Canvas {
    fn new(w: i32, h: i32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            SelectObject(dc, bitmap.into());
            Ok(Self { dc, bitmap, bits: bits.cast(), w, h })
        }
    }

    fn pixels(&mut self) -> &mut [Pixel] {
        // As large as it was made, and no one else has it.
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc); // lets go of the bitmap
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

pub struct Scene<'a> {
    pub config: &'a Config,
    pub data: &'a Data,
    pub now: DateTime<Local>,
    pub goodnight: bool,
    /// The clock shows them, and is painted every second.
    pub seconds: bool,
    /// Which way the widget's text goes.
    pub align: Align,
    /// It can be dragged now, and shows how large it is.
    pub loose: bool,
    /// Picked to be dragged together with others: a heavier frame.
    pub picked: bool,
}

impl Painter {
    /// `tone` is the highlight colour.
    pub fn new(look: &Look, tone: u32) -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                // Drawn by the CPU: a GPU device would cost tens of megabytes for a few repaints a minute.
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                ..Default::default()
            })?;
            let ends = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 1.0,
                ..Default::default()
            };
            let write = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self::with(target, write, factory.CreateStrokeStyle(&ends, None)?, look, tone))
        }
    }

    /// The same for another look. Both draw on the same target, so it costs next to nothing.
    pub fn dressed(&self, look: &Look, tone: u32) -> Self {
        Self::with(self.target.clone(), self.write.clone(), self.round_ends.clone(), look, tone)
    }

    fn with(target: ID2D1DCRenderTarget, write: IDWriteFactory, round_ends: ID2D1StrokeStyle, look: &Look, tone: u32) -> Self {
        let mut look = look.clone();
        for part in [&mut look.card_alpha, &mut look.shadow, &mut look.border_alpha] {
            *part = part.clamp(0.0, 1.0);
        }
        (look.opacity, look.corners) = (look.opacity.clamp(0.2, 1.0), look.corners.max(0.0));
        (look.border, look.spacing) = (look.border.clamp(0.0, 8.0), look.spacing.clamp(-0.05, 0.3));
        (look.clear, look.outline) = (look.clear.clamp(0.0, 1.0), look.outline.clamp(1.0, 5.0));
        let name = |own: Option<&String>, usual: &str| HSTRING::from(own.map_or(usual, |f| f));
        let fonts = [
            name(look.font.as_ref(), "Segoe UI Variable Text"),
            name(look.digits.as_ref().or(look.font.as_ref()), "Segoe UI Variable Display"),
        ];
        let ink = match look.ink {
            Ink::White => WHITE,
            Ink::Accent => tone,
            Ink::Own(c) => own(c),
        };
        // A faint light card over a dark wallpaper is still dark, so white stays the better colour there.
        let light = match look.card {
            Card::Light => solid(look.card_alpha) > 0.4,
            Card::Own(c) => bright(own(c)) > 150.0 && look.card_alpha > 0.4,
            _ => false,
        };
        let on_card = match look.ink {
            Ink::White if light => DARK,
            Ink::Accent if light => darker(tone, 80.0),
            _ => ink,
        };
        let (inks, ink) = ([ink, on_card], Cell::new(ink));
        Self { target, write, fonts, inks, ink, tone, look, round_ends, align: Cell::default(), night: Cell::default(), canvas: RefCell::new(None) }
    }

    /// Paints a widget into its window.
    pub fn paint(&self, hwnd: HWND, kind: WidgetKind, m: &Monitor, scene: &Scene) -> Result<()> {
        self.draw(kind, m, scene, |dc, (cx, cy), _| unsafe {
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: (self.look.opacity * 255.0) as u8,
                AlphaFormat: AC_SRC_ALPHA as u8,
                ..Default::default()
            };
            let (size, from) = (SIZE { cx, cy }, POINT::default());
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                None,
                Some(&size),
                Some(dc),
                Some(&from),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        })
    }

    fn draw(
        &self,
        kind: WidgetKind,
        m: &Monitor,
        scene: &Scene,
        show: impl FnOnce(HDC, (i32, i32), *const [u8; 4]),
    ) -> Result<()> {
        self.draw_at(kind, size(scene.config, kind, scene.data, m), place::scale(scene.config, kind, m), scene, show)
    }

    /// Draws a widget and hands it to `show`, with its size in pixels and the pixels themselves.
    fn draw_at(
        &self,
        kind: WidgetKind,
        (w, h): (f32, f32),
        scale: f32,
        scene: &Scene,
        show: impl FnOnce(HDC, (i32, i32), *const [u8; 4]),
    ) -> Result<()> {
        self.align.set(scene.align);
        self.night.set(scene.goodnight);
        let (pw, ph) = ((w * scale).round() as i32, (h * scale).round() as i32);
        // Blocky widgets are drawn small, then every pixel becomes a square.
        let block = if self.look.blocky { (scale.round() as i32).max(1) } else { 1 };
        let (w_small, h_small) = ((pw + block - 1) / block, (ph + block - 1) / block);
        let scale = scale / block as f32;
        let own = kind == WidgetKind::Visualizer;
        let kept = if own { self.canvas.take().filter(|c| (c.w, c.h) == (w_small, h_small)) } else { None };
        let mut drawn = match kept {
            Some(mut c) => {
                c.pixels().fill([0; 4]);
                c
            }
            None => Canvas::new(w_small, h_small)?,
        };
        if own {
            let look = figure::Look { color: self.tone, scale, shadow: self.look.shadow, hard: self.look.blocky };
            let seconds = scene.now.timestamp_millis() as f64 / 1000.0;
            let size = (w_small as usize, h_small as usize);
            figure::draw(drawn.pixels(), size, &scene.config.sound, &look, &scene.data.bars, seconds);
        } else {
            // The goodnight button has one only if that was chosen for it, and never in the dark.
            let bare = kind == WidgetKind::Goodnight && (scene.goodnight || !scene.config.looks.contains_key(&kind));
            let (card, border) = if bare { (Card::None, 0.0) } else { (self.look.card, self.look.border) };
            self.ink.set(self.inks[(card != Card::None) as usize]);
            unsafe {
                self.target.BindDC(drawn.dc, &RECT { left: 0, top: 0, right: drawn.w, bottom: drawn.h })?;
                self.target.SetDpi(96.0 * scale, 96.0 * scale);
                let (text, shapes) = if self.look.blocky {
                    (D2D1_TEXT_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_ALIASED)
                } else {
                    (D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE)
                };
                self.target.SetTextAntialiasMode(text);
                self.target.SetAntialiasMode(shapes);
                self.target.BeginDraw();
                self.target.Clear(Some(&D2D1_COLOR_F::default()));
                let content = self.content(kind, (w, h), scene);
                self.target.EndDraw(None, None).and(content)?;
            }
            // Nothing may shine in the dark.
            let shade = match bright(self.ink.get()) {
                _ if scene.goodnight => 0,
                _ if self.look.glow => self.tone,
                ..90.0 => WHITE,
                _ => 0,
            };
            // A card already does most of the work.
            let strength = match card {
                _ if scene.goodnight => 0.0,
                Card::None | Card::Outline => self.look.shadow,
                _ if self.look.glow => self.look.shadow,
                _ => self.look.shadow * 0.4,
            };
            let size = (w_small as usize, h_small as usize);
            let mask: Vec<u8> = drawn.pixels().iter().map(|p| p[3]).collect();
            let lit = !scene.goodnight && !self.look.blocky;
            let glassy = lit && self.look.finish == Finish::Glass;
            if glassy {
                // The album cover stays a picture.
                let cover = (kind == WidgetKind::Media).then_some((12.0, 12.0, COVER, COVER));
                self.glass(drawn.pixels(), size, scale, &mask, cover);
            }
            let outline = if !scene.goodnight && self.look.finish == Finish::Contrast { self.look.outline * scale } else { 0.0 };
            self.underlay(drawn.pixels(), size, scale, (card, border), shade, strength, (&mask, glassy, outline));
        }
        if scene.loose {
            let (thick, dim) = if scene.picked { (6.0, 140) } else { (2.0, 80) };
            let (w, h, line) = (drawn.w, drawn.h, (thick * scale).round().max(1.0) as i32);
            for (i, p) in drawn.pixels().iter_mut().enumerate() {
                let (x, y) = (i as i32 % w, i as i32 / w);
                if x.min(y).min(w - 1 - x).min(h - 1 - y) < line {
                    *p = [230; 4];
                } else {
                    // Where nothing is drawn, the mouse would go through.
                    p[3] += ((255 - p[3] as u16) * dim / 255) as u8;
                }
            }
        }
        if block == 1 {
            show(drawn.dc, (pw, ph), drawn.bits);
        } else {
            let mut large = Canvas::new(pw, ph)?;
            let small = drawn.pixels();
            for (i, to) in large.pixels().iter_mut().enumerate() {
                let i = i as i32;
                *to = small[(i / pw / block * w_small + i % pw / block) as usize];
            }
            show(large.dc, (pw, ph), large.bits);
        }
        if own && scene.data.bars.iter().any(|&b| b > 0.0) {
            self.canvas.replace(Some(drawn));
        }
        Ok(())
    }

    /// Each chosen plan's 5-hour and weekly limits, one plan below the other.
    fn usage(&self, s: &Scene, w: f32) -> Result<()> {
        if s.config.ai.is_empty() {
            return self.note("AI usage", "Choose one in DeskSpace", w);
        }
        let mut y = 0.0;
        for &plan in &s.config.ai {
            let name = plan.label();
            let trouble = match s.data.limits(plan) {
                Some(Ok(l)) => {
                    for (i, (span, limit)) in [("5 hours", &l.five_hours), ("week", &l.week)].into_iter().enumerate() {
                        self.limit(&format!("{name}, {span}"), limit.as_ref(), y + 10.0 + 54.0 * i as f32, s, w)?;
                    }
                    y += 108.0;
                    continue;
                }
                Some(Err(e)) => e,
                None => "Loading",
            };
            self.pair((name, 14.0, 0.9), (trouble, 13.0, 0.76), y + 15.0, 22.0, w)?;
            y += 52.0;
        }
        Ok(())
    }

    /// Puts a soft shadow behind what is drawn, so it can be read on any wallpaper, and the card behind that.
    fn underlay(
        &self,
        bits: &mut [Pixel],
        (w, h): (usize, usize),
        k: f32,
        (card, border): (Card, f32),
        shade: u32,
        strength: f32,
        (mask, glassy, outline): (&[u8], bool, f32),
    ) {
        // Two rounds of averaging nearby pixels, sideways and down, are close to a real blur.
        let there = |i: usize| mask.get(i).map_or(0, |&a| a as u16 * 64);
        let mut soft: Vec<u16> = (0..mask.len()).map(there).collect();
        if self.look.blocky {
            // One square all around, and one more down to the right.
            for (i, to) in soft.iter_mut().enumerate() {
                let near = [i + 1, i + w, i.wrapping_sub(1), i.wrapping_sub(w), i.wrapping_sub(w + 1)];
                *to = near.into_iter().map(there).max().unwrap_or(0).max(*to);
            }
        } else {
            let reach = (if self.look.glow { 4.0 } else { 2.3 } * k).round().max(1.0) as usize;
            soften(&mut soft, (w, h), reach);
        }
        let far = if outline > 0.0 { distances(mask, (w, h)) } else { vec![] };
        let around = if bright(self.ink.get()) >= 110.0 { 0x000000 } else { 0xFFFFFF };
        // Too faint to see counts as nothing, so that clicks there reach the desktop.
        let most = if shade == WHITE { 0.5 } else { 0.75 };
        let shadow: [f32; 256] = std::array::from_fn(|i| {
            let there = (i as f32 - 5.0).max(0.0) / 250.0;
            most * (1.0 - (1.0 - there).powf(7.0 * strength))
        });
        let down = if self.look.blocky { 0 } else { (0.8 * k).round() as usize };

        let alpha = match card {
            Card::None => 0.0,
            Card::Light | Card::Outline => solid(self.look.card_alpha),
            _ => self.look.card_alpha,
        };
        let (ink, fill) = (self.ink.get(), match card {
            Card::Light => 0xF7F8FA,
            Card::Tinted => darker(self.tone, 80.0),
            Card::Own(c) => own(c),
            _ => 0x0E1014,
        });
        let inside = if card == Card::Outline { 0.0 } else { alpha };
        // A hairline around it, which is all there is of an outline.
        let (thin, edge) = match card {
            _ if border > 0.0 => ((border * k).max(1.0), self.look.border_alpha),
            Card::Outline => (1.5 * k, alpha),
            _ => (k, 0.1 * alpha),
        };
        let line = match self.look.border_ink {
            Edge::Accent if border > 0.0 => self.tone,
            Edge::Own(c) if border > 0.0 => own(c),
            _ => ink,
        };
        let radius = (self.look.corners * k).min(w.min(h) as f32 / 2.0);
        for y in 0..h {
            for x in 0..w {
                let p = &mut bits[y * w + x];
                let mut out = p.map(|c| c as f32);
                let mut under = |color: u32, alpha: f32| {
                    let left = alpha * (1.0 - out[3] / 255.0);
                    for (c, shift) in [(0, 0), (1, 8), (2, 16)] {
                        out[c] += (color >> shift & 255) as f32 * left;
                    }
                    out[3] += 255.0 * left;
                };
                if outline > 0.0 {
                    under(around, (outline + 0.5 - far[y * w + x]).clamp(0.0, 1.0));
                }
                if strength > 0.0 && y >= down {
                    // Not inside glass, which would look dirty.
                    let outside = if glassy { 1.0 - mask[y * w + x] as f32 / 255.0 } else { 1.0 };
                    under(shade, outside * shadow[(soft[(y - down) * w + x] / 64) as usize]);
                }
                if alpha > 0.0 || border > 0.0 {
                    // How deep inside the rounded box this pixel is.
                    let deep = |at: usize, size: usize| (at as f32 + 0.5).min(size as f32 - at as f32 - 0.5);
                    let (dx, dy) = (deep(x, w), deep(y, h));
                    let depth = if dx < radius && dy < radius {
                        radius - (radius - dx).hypot(radius - dy)
                    } else {
                        dx.min(dy)
                    };
                    let cover = |d: f32| if self.look.blocky { (d > 0.0) as u8 as f32 } else { (d + 0.5).clamp(0.0, 1.0) };
                    under(line, edge * (cover(depth) - cover(depth - thin)));
                    under(fill, inside * cover(depth));
                }
                *p = out.map(|c| (c + 0.5) as u8);
            }
        }
    }

    /// Turns what is drawn into glass: clear inside, solid at the edges, lit from the top left. Thin text is all edge,
    /// so it stays readable.
    fn glass(&self, bits: &mut [Pixel], (w, h): (usize, usize), k: f32, mask: &[u8], skip: Option<Box4>) {
        let reach = (1.6 * k).round().max(1.0) as usize;
        let mut soft: Vec<u16> = mask.iter().map(|&a| a as u16 * 64).collect();
        soften(&mut soft, (w, h), reach);
        let (full, steep) = (255.0 * 64.0, (2 * reach + 1) as f32 / 2.0);
        let skip = skip.map(|(x, y, sw, sh)| [x, y, x + sw, y + sh].map(|v| (v * k) as usize));
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if mask[i] == 0 || skip.is_some_and(|[l, t, r, b]| (l..r).contains(&x) && (t..b).contains(&y)) {
                    continue;
                }
                let at = |x: usize, y: usize| soft[y.min(h - 1) * w + x.min(w - 1)] as f32;
                let gx = (at(x + 1, y) - at(x.saturating_sub(1), y)) / full * steep;
                let gy = (at(x, y + 1) - at(x, y.saturating_sub(1))) / full * steep;
                let lit = (gx + gy) * std::f32::consts::FRAC_1_SQRT_2;
                let spec = if lit > 0.0 { lit.min(1.0).powf(1.5) } else { 0.5 * (-lit).min(1.0).powi(3) };
                let height = soft[i] as f32 / full;
                let t = ((height - 0.6) / 0.35).clamp(0.0, 1.0);
                let deep = t * t * (3.0 - 2.0 * t);
                let body = 0.95 * (1.0 - deep) + deep * (1.0 - 0.85 * self.look.clear);
                let cover = mask[i] as f32 / 255.0;
                let alpha = (body + 0.5 * spec).min(1.0) * cover;
                let p = &mut bits[i];
                for c in 0..3 {
                    let own = (p[c] as f32 / cover).min(255.0);
                    let tinted = own * (0.8 + 0.2 * deep);
                    p[c] = ((tinted + (255.0 - tinted) * spec.min(1.0)) * alpha + 0.5) as u8;
                }
                p[3] = (255.0 * alpha + 0.5) as u8;
            }
        }
    }

    fn content(&self, kind: WidgetKind, (w, h): (f32, f32), s: &Scene) -> Result<()> {
        if kind == WidgetKind::Goodnight {
            // Nearly black while the screens are, so it can be found again without lighting up the room.
            self.clickable((0.0, 0.0, w, h))?;
            let (color, alpha) = if s.goodnight { (0x3A3F4A, 0.6) } else { (WHITE, 0.92) };
            return self.icon("\u{E708}", (0.0, 0.0, w, h), 20.0, color, alpha);
        }
        if unset(s.config, kind) {
            self.clickable((0.0, 0.0, w, h))?; // opens the settings
        }
        let line = |y: f32, h: f32| (18.0, y, w - 36.0, h);
        match kind {
            WidgetKind::Clock => {
                self.clock(s, (w, h))?;
            }
            WidgetKind::Date => {
                let [day, date] = ["%A", "%B %-d"].map(|f| s.now.format(f).to_string());
                self.pair((&day, 17.0, 0.96), (&date, 15.0, 0.8), 14.0, 24.0, w)?;
            }
            WidgetKind::Weather => match (&s.config.city, &s.data.weather) {
                (None, _) => self.note("Weather", "Choose a city in DeskSpace", w)?,
                (Some(c), Some(Ok(now))) => {
                    let known = !now.sky.is_empty();
                    let (x, degrees) = (if known { 74.0 } else { 18.0 }, format!("{}°", now.now));
                    let large = self.fit(&degrees, 42.0, Style::Light, 84.0)?;
                    let after = x + self.width(&degrees, large, Style::Light)? + 8.0;
                    let small = self.fit(now.sky, 14.0, Style::Bold, w - 18.0 - after)?;
                    let range = format!("{}° / {}°", now.high, now.low);
                    let lines = [
                        (now.sky, 10.0, small, 0.96, Style::Bold),
                        (&range, 31.0, 13.0, 0.84, Style::Normal),
                        (&c.name, 51.0, 12.0, 0.72, Style::Normal),
                    ];
                    let by = self.beside(&lines, after, w)?;
                    if known {
                        self.sky(now.sky, (16.0 + by, 18.0), 46.0, !now.day)?;
                    }
                    self.on_line(&degrees, x + by, 56.0, large, 0.96, Style::Light)?;
                    if s.config.forecast {
                        self.forecast(&now.next, w)?;
                    }
                }
                (Some(_), Some(Err(e))) => self.note("Weather", e, w)?,
                (Some(_), None) => self.note("Weather", "Loading", w)?,
            },
            WidgetKind::Media => match &s.data.media {
                Some(m) => self.media(m, w)?,
                None => {
                    self.no_cover()?;
                    self.text("Nothing playing", (92.0, 33.0, w - 108.0, 22.0), 14.0, WHITE, 0.74, self.way(false))?;
                }
            },
            WidgetKind::Ai => self.usage(s, w)?,
            WidgetKind::Vitals => match s.data.vitals {
                _ if s.config.vitals.is_empty() => self.note("System", "Choose rows in DeskSpace", w)?,
                None => self.note("System", "Loading", w)?,
                Some(v) => self.vitals(&v, s, w)?,
            },
            WidgetKind::Phone => match s.data.phone {
                Some(p) => {
                    self.pair(("iPhone", 14.0, 0.95), (&format!("{}%", p.level), 14.0, 0.95), 10.0, 20.0, w)?;
                    self.bar(34.0, w, p.level as u32, if p.level <= 20 { NEARLY_OUT } else { CHARGED })?;
                    let told = if no_phone(s.config) {
                        "Set it up again in DeskSpace".into()
                    } else if !s.data.phone_listening {
                        PORT_TAKEN.into()
                    } else {
                        ago(s.now.timestamp() - p.at)
                    };
                    self.text(&told, line(42.0, 18.0), 12.0, WHITE, 0.76, self.way(false))?;
                }
                None if no_phone(s.config) => self.note("iPhone", "Set it up in DeskSpace", w)?,
                None if !s.data.phone_listening => self.note("iPhone", PORT_TAKEN, w)?,
                None => self.note("iPhone", "Waiting for its Shortcut", w)?,
            },
            WidgetKind::Health => match s.data.health {
                Some(h) => {
                    let told = if no_phone(s.config) {
                        "Set it up again in DeskSpace".into()
                    } else if !s.data.phone_listening {
                        PORT_TAKEN.into()
                    } else {
                        ago(s.now.timestamp() - h.at)
                    };
                    self.pair(("Health", 14.0, 0.95), (&told, 12.0, 0.76), 10.0, 20.0, w)?;
                    self.health(&h, w)?;
                }
                None if no_phone(s.config) => self.note("Health", "Set it up in DeskSpace", w)?,
                None if !s.data.phone_listening => self.note("Health", PORT_TAKEN, w)?,
                None => self.note("Health", "Waiting for its Shortcut", w)?,
            },
            WidgetKind::Calendar => match (&s.config.calendar, &s.data.calendar) {
                (None, _) => self.note("Calendar", "Add it in DeskSpace", w)?,
                (_, None) => self.note("Calendar", "Loading", w)?,
                (_, Some(Err(e))) => self.note("Calendar", e, w)?,
                (_, Some(Ok(events))) if events.is_empty() => self.note("Calendar", "Nothing this week", w)?,
                (_, Some(Ok(events))) => {
                    for (i, e) in events.iter().take(5).enumerate() {
                        let y = 10.0 + 44.0 * i as f32;
                        let mut detail = when(e, s.now, s.config.clock_24h);
                        if !e.location.is_empty() {
                            detail += " · ";
                            detail += &e.location;
                        }
                        let room = w - 44.0;
                        let long = self.width(&e.title, 14.0, Style::Bold)?.max(self.width(&detail, 12.0, Style::Normal)?);
                        // The stripe stays beside the text.
                        let (x, stripe) = match self.align.get() {
                            Align::Left => (28.0, 16.0),
                            Align::Center => (28.0, w / 2.0 - 6.0 - long.min(room) / 2.0),
                            Align::Right => (16.0, w - 19.0),
                        };
                        self.round((stripe, y + 6.0, 3.0, 32.0), 1.5, e.color.unwrap_or(PLAIN_EVENT), 1.0)?;
                        self.text(&e.title, (x, y + 2.0, room, 20.0), 14.0, WHITE, 0.95, self.way(true))?;
                        self.text(&detail, (x, y + 21.0, room, 18.0), 12.0, WHITE, 0.76, self.way(false))?;
                    }
                }
            },
            WidgetKind::Month => self.month(s, w, h)?,
            WidgetKind::Note => self.jotting(s, w)?,
            WidgetKind::Countdown => self.countdown(s, w)?,
            WidgetKind::World => self.world(s, w)?,
            WidgetKind::Progress => self.progress(s, w)?,
            WidgetKind::Habits => self.habits(s, w)?,
            WidgetKind::Visualizer | WidgetKind::Goodnight => {}
        }
        Ok(())
    }

    fn media(&self, m: &Media, w: f32) -> Result<()> {
        let cover = (12.0, 12.0, COVER, COVER);
        match &m.art {
            Some((size, pixels)) => unsafe {
                let format = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                let dims = D2D_SIZE_U { width: *size, height: *size };
                let bitmap = self.target.CreateBitmap(dims, Some(pixels.as_ptr().cast()), size * 4, &format)?;
                let brush = self.target.CreateBitmapBrush(&bitmap, None, None)?;
                let k = COVER / *size as f32;
                brush.SetTransform(&windows_numerics::Matrix3x2 {
                    m11: k,
                    m12: 0.0,
                    m21: 0.0,
                    m22: k,
                    m31: cover.0,
                    m32: cover.1,
                });
                self.target.FillRoundedRectangle(&rounded(cover, 10.0), &brush);
                // A hairline, so that a dark cover has an edge on a dark wallpaper.
                let edge = self.brush(WHITE, 0.16)?;
                let inner = (cover.0 + 0.5, cover.1 + 0.5, COVER - 1.0, COVER - 1.0);
                self.target.DrawRoundedRectangle(&rounded(inner, 9.5), &edge, 1.0, None);
            },
            None => self.no_cover()?,
        }
        // Without an artist the title sits in the middle of the two lines.
        let lower = if m.artist.is_empty() { 8.0 } else { 0.0 };
        self.text(&m.title, (92.0, 8.0 + lower, w - 108.0, 21.0), 14.5, WHITE, 0.96, self.way(true))?;
        self.text(&m.artist, (92.0, 28.0, w - 108.0, 18.0), 12.5, WHITE, 0.78, self.way(false))?;
        let play = if m.playing { "\u{F8AE}" } else { "\u{F5B0}" };
        let x = buttons(self.align.get());
        self.clickable((x, 48.0, 3.0 * BUTTON, 34.0))?;
        let glyphs = [("\u{F8AC}", 13.0, 0.78), (play, 18.0, 0.96), ("\u{F8AD}", 13.0, 0.78)];
        for (i, (glyph, size, alpha)) in glyphs.into_iter().enumerate() {
            self.icon(glyph, (x + BUTTON * i as f32, 48.0, BUTTON, 34.0), size, WHITE, alpha)?;
        }
        Ok(())
    }

    fn no_cover(&self) -> Result<()> {
        let at = (12.0, 12.0, COVER, COVER);
        self.round(at, 10.0, WHITE, 0.1)?;
        self.icon("\u{EC4F}", at, 22.0, WHITE, 0.6)
    }

    /// The whole clock, whichever face it has.
    fn clock(&self, s: &Scene, (w, h): (f32, f32)) -> Result<()> {
        let h24 = s.config.clock_24h;
        let (hour, minute) = (s.now.format(if h24 { "%H" } else { "%-I" }).to_string(), s.now.format("%M").to_string());
        let half = if h24 { String::new() } else { s.now.format("%p").to_string() };
        let second = if s.seconds { s.now.format("%S").to_string() } else { String::new() };
        match s.config.face {
            Face::Digital => {
                let big = s.config.big_seconds && !second.is_empty();
                let (time, second) = if big { (format!("{hour}:{minute}:{second}"), String::new()) } else { (format!("{hour}:{minute}"), second) };
                let small = if half.is_empty() && second.is_empty() { 0.0 } else { 46.0 };
                // As large as the widest time allows, so it stays the same size all day.
                let widest = match (h24, big) {
                    (true, false) => "00:00",
                    (false, false) => "10:00",
                    (true, true) => "00:00:00",
                    (false, true) => "10:00:00",
                };
                let size = self.fit(widest, 66.0, Style::Light, w - 34.0 - small)?;
                let line = h / 2.0 + 23.0;
                let wide = self.width(&time, size, Style::Light)?;
                let (half_wide, second_wide) = (self.width(&half, 15.0, Style::Normal)?, self.width(&second, 19.0, Style::Normal)?);
                let beside = half_wide.max(second_wide);
                let gap = if beside > 0.0 { 9.0 + beside } else { 0.0 };
                let x = self.start(wide + gap, 17.0, w);
                // On the right the time keeps to the edge, so what is beside it goes before it, lined up against it.
                let (digits, end) = if self.align.get() == Align::Right { (x + gap, Some(x + beside)) } else { (x, None) };
                let at = |own: f32| end.map_or(digits + wide + 9.0, |e| e - own);
                self.on_line(&time, digits, line, size, 0.97, Style::Light)?;
                self.on_line(&half, at(half_wide), line, 15.0, 0.78, Style::Normal)?;
                let above = if h24 { line } else { line - 24.0 };
                self.on_line(&second, at(second_wide), above, 19.0, 0.86, Style::Normal)?;
            }
            Face::Stacked => {
                let size = self.fit("00", 112.0, Style::Light, w - 72.0)?;
                let lines = [h / 2.0 - 12.0, h / 2.0 + 80.0];
                let hour = s.now.format(if h24 { "%H" } else { "%I" }).to_string();
                let each = [self.width(&hour, size, Style::Large)?, self.width(&minute, size, Style::Light)?];
                let wide = each[0].max(each[1]);
                // In the middle are the large numbers alone; what is beside them is too small to count.
                let (x, part) = match self.align.get() {
                    Align::Left => (18.0, 0.0),
                    Align::Center => ((w - wide) / 2.0, 0.5),
                    Align::Right => (w - 18.0 - wide, 1.0),
                };
                self.on_line(&hour, x + (wide - each[0]) * part, lines[0], size, 0.97, Style::Large)?;
                self.on_line(&minute, x + (wide - each[1]) * part, lines[1], size, 0.86, Style::Light)?;
                // Beside the numbers on the side away from the edge they keep to.
                let at = |text: &str, size| -> Result<f32> {
                    Ok(if part == 1.0 { x - 9.0 - self.width(text, size, Style::Normal)? } else { x + wide + 9.0 })
                };
                self.on_line(&half, at(&half, 14.0)?, lines[0], 14.0, 0.78, Style::Normal)?;
                self.on_line(&second, at(&second, 19.0)?, lines[1], 19.0, 0.86, Style::Normal)?;
            }
            Face::Analog => {
                let (middle, long) = (Vector2 { x: w / 2.0, y: h / 2.0 }, w.min(h) / 2.0 - 12.0);
                // `turn` is a part of the whole circle, `from` and `to` parts of its radius.
                let hand = |turn: f32, from: f32, to: f32, color, alpha, thick| {
                    let (x, y) = (turn * 2.0 * PI).sin_cos();
                    let at = |far: f32| Vector2 { x: middle.x + x * far * long, y: middle.y - y * far * long };
                    self.stroke(&[at(from), at(to)], color, alpha, thick)
                };
                for i in 0..60 {
                    match i {
                        _ if i % 15 == 0 => hand(i as f32 / 60.0, 0.86, 0.98, WHITE, 0.95, 3.0)?,
                        _ if i % 5 == 0 => hand(i as f32 / 60.0, 0.92, 0.98, WHITE, 0.75, 2.0)?,
                        _ => hand(i as f32 / 60.0, 0.97, 0.98, WHITE, 0.4, 1.2)?,
                    }
                }
                let minutes = s.now.minute() as f32;
                let hours = (s.now.hour() % 12) as f32 + minutes / 60.0;
                hand(hours / 12.0, 0.0, 0.52, WHITE, 1.0, 6.0)?;
                hand(minutes / 60.0, 0.0, 0.8, WHITE, 1.0, 4.0)?;
                if s.seconds {
                    hand(s.now.second() as f32 / 60.0, -0.16, 0.88, self.tone, 1.0, 1.8)?;
                }
                let dot = |radius: f32| (middle.x - radius, middle.y - radius, 2.0 * radius, 2.0 * radius);
                self.round(dot(5.0), 5.0, self.tone, 1.0)?;
            }
            Face::Words => {
                let (first, second) = words(s.now.hour(), s.now.minute(), h24);
                let wide = w - 36.0;
                // The widest there is, so it stays the same size all day.
                let size = self.fit("Twenty-seven past", 31.0, Style::Light, wide)?;
                let write = |text: &str, y: f32, size: f32, alpha: f32, style: Style| {
                    let size = self.fit(text, size, style, wide)?;
                    self.on_line(text, self.start(self.width(text, size, style)?, 18.0, w), y, size, alpha, style)
                };
                if second.is_empty() {
                    write(&first, h / 2.0 + 12.0, size * 1.18, 0.97, Style::Large)?;
                } else {
                    write(&first, h / 2.0 - 8.0, size, 0.9, Style::Light)?;
                    write(&second, h / 2.0 + 33.0, size * 1.18, 0.97, Style::Large)?;
                }
            }
        }
        Ok(())
    }

    /// A small picture of the sky, `size` wide and high.
    fn sky(&self, sky: &str, (x, y): (f32, f32), size: f32, night: bool) -> Result<()> {
        let k = size / 44.0;
        let at = |px: f32, py: f32| Vector2 { x: x + px * k, y: y + py * k };
        let ball = |px: f32, py: f32, radius: f32, color: u32| -> Result<()> {
            let shape = D2D1_ELLIPSE { point: at(px, py), radiusX: radius * k, radiusY: radius * k };
            unsafe { self.target.FillEllipse(&shape, &self.brush(color, 1.0)?) };
            Ok(())
        };
        let (sunny, moonlit, water) = (0xFFC94D, 0xF3E3B3, 0x6DBBF7);
        let (near, behind) = if bright(self.ink.get()) < 90.0 { (0x74849A, 0xA9B5C4) } else { (WHITE, 0x9FABBA) };
        let sun = |px: f32, py: f32, radius: f32| -> Result<()> {
            if night {
                return self.moon(at(px, py), radius * 1.35 * k, moonlit);
            }
            ball(px, py, radius, sunny)?;
            for i in 0..8 {
                let (dx, dy) = (i as f32 * PI / 4.0).sin_cos();
                let ray = [radius * 1.5, radius * 1.95].map(|far| at(px + dx * far, py + dy * far));
                self.stroke(&ray, sunny, 1.0, radius * 0.27 * k)?;
            }
            Ok(())
        };
        // Its base is at `py`.
        let cloud = |px: f32, py: f32, large: f32, color: u32| -> Result<()> {
            ball(px - 9.0 * large, py - 6.5 * large, 6.5 * large, color)?;
            ball(px, py - 11.0 * large, 9.5 * large, color)?;
            ball(px + 9.5 * large, py - 7.0 * large, 7.0 * large, color)?;
            let base = (at(px - 9.0 * large, py - 8.0 * large), 18.5 * large * k, 8.0 * large * k);
            let base = rounded((base.0.x, base.0.y, base.1, base.2), 0.0);
            unsafe { self.target.FillRoundedRectangle(&base, &self.brush(color, 1.0)?) };
            Ok(())
        };
        match sky {
            "Clear" => sun(22.0, 22.0, 9.5)?,
            "Mostly clear" => {
                sun(20.0, 19.0, 8.5)?;
                cloud(29.0, 37.0, 0.75, near)?;
            }
            "Partly cloudy" => {
                sun(29.0, 16.0, 7.0)?;
                cloud(20.0, 37.0, 1.1, near)?;
            }
            "Cloudy" => {
                cloud(30.0, 28.0, 0.8, behind)?;
                cloud(20.0, 37.0, 1.1, near)?;
            }
            "Fog" => {
                cloud(22.0, 25.0, 1.05, near)?;
                for (py, from, to) in [(31.0, 6.0, 38.0), (37.5, 11.0, 33.0)] {
                    self.stroke(&[at(from, py), at(to, py)], near, 0.7, 2.2 * k)?;
                }
            }
            "Drizzle" | "Rain" => {
                cloud(22.0, 28.0, 1.1, near)?;
                let long = if sky == "Rain" { 7.5 } else { 2.5 };
                for px in [14.0, 22.0, 30.0] {
                    self.line(&[at(px + 1.0, 33.0), at(px + 1.0 - long * 0.35, 33.0 + long)], water)?;
                }
            }
            "Snow" => {
                cloud(22.0, 27.0, 1.1, near)?;
                for (px, py) in [(13.0, 33.0), (22.0, 35.0), (31.0, 33.0), (17.5, 40.0), (26.5, 40.0)] {
                    ball(px, py, 1.7, near)?;
                }
            }
            "Thunderstorm" => {
                cloud(22.0, 27.0, 1.1, near)?;
                self.line(&[at(24.0, 29.0), at(19.0, 36.0), at(24.5, 36.0), at(20.5, 43.0)], sunny)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn moon(&self, middle: Vector2, radius: f32, color: u32) -> Result<()> {
        unsafe {
            let path = self.target.GetFactory()?.CreatePathGeometry()?;
            let sink = path.Open()?;
            let at = |x: f32, y: f32| Vector2 { x: middle.x + x * radius, y: middle.y + y * radius };
            let arc = |point, radius, way, long| D2D1_ARC_SEGMENT {
                point,
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: way,
                arcSize: long,
            };
            // The long way round the outside, and back along the inside.
            let (from, to) = (at(-0.1, -0.95), at(0.95, 0.1));
            sink.BeginFigure(from, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddArc(&arc(to, radius * 0.955, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, D2D1_ARC_SIZE_LARGE));
            sink.AddArc(&arc(from, radius * 0.8, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            self.target.FillGeometry(&path, &self.brush(color, 1.0)?, None);
        }
        Ok(())
    }

    fn limit(&self, name: &str, limit: Option<&Limit>, y: f32, s: &Scene, w: f32) -> Result<()> {
        // Once a limit has reset, the old number means nothing.
        let limit = limit.filter(|l| l.resets.is_none_or(|t| t > s.now));
        let used = limit.map_or(0, |l| l.used);
        let wide = w - 36.0;
        self.pair((name, 14.0, 0.96), (&format!("{used}% used"), 14.0, 0.95), y, 20.0, w)?;
        self.bar(y + 24.0, w, used, if used >= 90 { NEARLY_OUT } else { self.tone })?;
        let resets = limit.and_then(|l| l.resets).map_or("Starts with your next message".into(), |t| {
            resets(t, s.now, s.config.clock_24h)
        });
        self.text(&resets, (18.0, y + 32.0, wide, 18.0), 12.0, WHITE, 0.76, self.way(false))
    }

    fn bar(&self, y: f32, w: f32, percent: u32, color: u32) -> Result<()> {
        let (wide, high) = (w - 36.0, 5.0);
        self.round((18.0, y, wide, high), high / 2.0, WHITE, 0.2)?;
        if percent > 0 {
            let filled = (wide * percent.min(100) as f32 / 100.0).max(high);
            self.round((18.0, y, filled, high), high / 2.0, color, 1.0)?;
        }
        Ok(())
    }

    /// A one-line widget with nothing to show yet.
    fn note(&self, title: &str, text: &str, w: f32) -> Result<()> {
        self.pair((title, 14.0, 0.9), (text, 13.0, 0.76), 15.0, 22.0, w)
    }

    /// Where something `wide` starts, `margin` from the side it is aligned to.
    fn start(&self, wide: f32, margin: f32, w: f32) -> f32 {
        match self.align.get() {
            Align::Left => margin,
            Align::Center => ((w - wide) / 2.0).max(0.0),
            Align::Right => w - margin - wide,
        }
    }

    /// For a line of text by itself.
    fn way(&self, bold: bool) -> Style {
        match (self.align.get(), bold) {
            (Align::Left, false) => Style::Normal,
            (Align::Left, true) => Style::Bold,
            (Align::Center, false) => Style::Center,
            (Align::Center, true) => Style::CenterBold,
            (Align::Right, false) => Style::Right,
            (Align::Right, true) => Style::RightBold,
        }
    }

    /// A name and what belongs to it, each with its size and alpha: at both ends of the line, or side by side.
    fn pair(&self, name: (&str, f32, f32), value: (&str, f32, f32), y: f32, high: f32, w: f32) -> Result<()> {
        let (gap, room) = (10.0, w - 36.0);
        let first = self.width(name.0, name.1, Style::Bold)?.min(room * 0.6);
        let long = self.width(value.0, value.1, Style::Normal)?.min(room - gap - first);
        let x = self.start(first + gap + long, 18.0, w);
        let end = if self.align.get() == Align::Left { w - 18.0 } else { x + first + gap + long };
        // A little wider than measured, or rounding could cut off the last letter.
        self.text(name.0, (x, y, first + 1.0, high), name.1, WHITE, name.2, Style::Bold)?;
        self.text(value.0, (end - long - 1.0, y, long + 1.0, high), value.1, WHITE, value.2, Style::Right)
    }

    /// Lines at the right of something large that ends at `x`: text, top, size, alpha and style. Returns how far the
    /// large thing moves to the right, to stay next to them.
    fn beside(&self, lines: &[(&str, f32, f32, f32, Style)], x: f32, w: f32) -> Result<f32> {
        let room = w - 18.0 - x;
        let mut wide = 0f32;
        for &(text, _, size, _, style) in lines {
            wide = wide.max(self.width(text, size, style)?);
        }
        let left = (room - wide - 6.0).max(0.0);
        let by = match self.align.get() {
            Align::Left => 0.0,
            Align::Center => left / 2.0,
            Align::Right => left,
        };
        for &(text, y, size, alpha, style) in lines {
            let (at, style) = match (self.align.get(), style) {
                (Align::Center, _) => ((x + by + 6.0, y, room - by - 6.0, 20.0), style),
                (_, Style::Bold) => ((x, y, room, 20.0), Style::RightBold),
                _ => ((x, y, room, 20.0), Style::Right),
            };
            self.text(text, at, size, WHITE, alpha, style)?;
        }
        Ok(by)
    }

    /// Clicks fall through pixels that are fully see-through, so this leaves a trace nobody can see.
    fn clickable(&self, at: Box4) -> Result<()> {
        unsafe {
            // Still there once the whole widget is made fainter.
            let brush = self.target.CreateSolidColorBrush(&rgb(0, 0.004 / self.look.opacity), None)?;
            self.target.FillRoundedRectangle(&rounded(at, 0.0), &brush);
        }
        Ok(())
    }

    /// White stands for the colour of text. `underlay` adds the shadow.
    fn brush(&self, color: u32, alpha: f32) -> Result<ID2D1SolidColorBrush> {
        let color = if color == WHITE { self.ink.get() } else { color };
        // Solid, except what is meant to be faint, which is only made easier to see.
        let alpha = match self.look.finish {
            Finish::Contrast if !self.night.get() => if alpha >= 0.5 { 1.0 } else { alpha.max(0.35) },
            _ => alpha,
        };
        unsafe { self.target.CreateSolidColorBrush(&rgb(color, alpha), None) }
    }

    fn round(&self, at: Box4, radius: f32, color: u32, alpha: f32) -> Result<()> {
        unsafe { self.target.FillRoundedRectangle(&rounded(at, radius), &self.brush(color, alpha)?) };
        Ok(())
    }

    fn line(&self, points: &[Vector2], color: u32) -> Result<()> {
        self.stroke(points, color, 0.95, 2.5)
    }

    fn stroke(&self, points: &[Vector2], color: u32, alpha: f32, thick: f32) -> Result<()> {
        unsafe {
            let path = self.target.GetFactory()?.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLines(&points[1..]);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            self.target.DrawGeometry(&path, &self.brush(color, alpha)?, thick, &self.round_ends);
        }
        Ok(())
    }

    fn icon(&self, glyph: &str, at: Box4, size: f32, color: u32, alpha: f32) -> Result<()> {
        self.text(glyph, at, size, color, alpha, Style::Icon)
    }

    fn text(&self, text: &str, at: Box4, size: f32, color: u32, alpha: f32, style: Style) -> Result<()> {
        let layout = self.layout(text, (at.2, at.3), size, style)?;
        let origin = Vector2 { x: at.0, y: at.1 };
        unsafe { self.target.DrawTextLayout(origin, &layout, &self.brush(color, alpha)?, D2D1_DRAW_TEXT_OPTIONS_CLIP) };
        Ok(())
    }

    /// Writes from `x` with the letters standing on `y`, so different sizes line up. Returns how wide it became.
    fn on_line(&self, text: &str, x: f32, y: f32, size: f32, alpha: f32, style: Style) -> Result<f32> {
        if text.is_empty() {
            return Ok(0.0);
        }
        let layout = self.layout(text, (1000.0, 300.0), size, style)?;
        unsafe {
            layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            let (mut line, mut lines, mut all) = ([DWRITE_LINE_METRICS::default()], 0, DWRITE_TEXT_METRICS::default());
            layout.GetLineMetrics(Some(&mut line), &mut lines)?;
            layout.GetMetrics(&mut all)?;
            let origin = Vector2 { x, y: y - line[0].baseline };
            self.target.DrawTextLayout(origin, &layout, &self.brush(WHITE, alpha)?, D2D1_DRAW_TEXT_OPTIONS_NONE);
            Ok(all.width)
        }
    }

    /// The size at which the text is at most `wide`, if not `size` itself.
    fn fit(&self, text: &str, size: f32, style: Style, wide: f32) -> Result<f32> {
        Ok(size * (wide / self.width(text, size, style)?.max(1.0)).min(1.0))
    }

    fn width(&self, text: &str, size: f32, style: Style) -> Result<f32> {
        if text.is_empty() {
            return Ok(0.0);
        }
        let mut all = DWRITE_TEXT_METRICS::default();
        unsafe { self.layout(text, (1000.0, 300.0), size, style)?.GetMetrics(&mut all)? };
        Ok(all.width)
    }

    fn layout(&self, text: &str, (w, h): (f32, f32), size: f32, style: Style) -> Result<IDWriteTextLayout> {
        let [own, large] = self.fonts.each_ref().map(|f| PCWSTR(f.as_ptr()));
        let (font, weight, align) = match style {
            Style::Normal => (own, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING),
            Style::Bold => (own, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING),
            Style::Right => (own, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING),
            Style::RightBold => (own, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING),
            Style::Center => (own, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER),
            Style::CenterBold => (own, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER),
            Style::Large => (large, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING),
            Style::Light => (large, DWRITE_FONT_WEIGHT_SEMI_LIGHT, DWRITE_TEXT_ALIGNMENT_LEADING),
            Style::Icon => (w!("Segoe Fluent Icons"), DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER),
        };
        let icon = matches!(style, Style::Icon);
        let weight = match self.look.weight {
            Weight::Light if !icon => DWRITE_FONT_WEIGHT_LIGHT,
            Weight::Bold if !icon => DWRITE_FONT_WEIGHT_BOLD,
            _ => weight,
        };
        let wide: Vec<u16> = if self.look.capitals && !icon {
            text.to_uppercase().encode_utf16().collect()
        } else {
            text.encode_utf16().collect()
        };
        unsafe {
            let format = self.write.CreateTextFormat(
                font,
                None,
                weight,
                if self.look.italic && !icon { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL },
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            format.SetTextAlignment(align)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let cut = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            format.SetTrimming(&cut, &self.write.CreateEllipsisTrimmingSign(&format)?)?;
            let layout = self.write.CreateTextLayout(&wide, &format, w, h)?;
            if self.look.spacing != 0.0 && !icon {
                let all = DWRITE_TEXT_RANGE { startPosition: 0, length: wide.len() as u32 };
                layout.cast::<IDWriteTextLayout1>()?.SetCharacterSpacing(0.0, self.look.spacing * size, 0.0, all)?;
            }
            Ok(layout)
        }
    }
}

/// Takes rows of blue, green, red and one unused byte, `stride` bytes apart.
pub fn write_png(file: &Path, w: u32, h: u32, stride: u32, pixels: &[u8]) -> Result<()> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(file), GENERIC_WRITE.0)?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options)?;
        let frame = frame.ok_or(E_FAIL)?;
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

/// Two rounds of averaging nearby values, sideways and down, which is close to a real blur.
fn soften(values: &mut [u16], (w, h): (usize, usize), reach: usize) {
    let mut line = vec![0; w.max(h)];
    for _ in 0..2 {
        for y in 0..h {
            blur(&mut values[y * w..], w, 1, reach, &mut line);
        }
        for x in 0..w {
            blur(&mut values[x..], h, w, reach, &mut line);
        }
    }
}

/// How far each pixel is from what is drawn, in pixels, counting partly covered ones as nearer.
fn distances(mask: &[u8], (w, h): (usize, usize)) -> Vec<f32> {
    let mut d: Vec<f32> = mask.iter().map(|&a| if a > 40 { 1.0 - a as f32 / 255.0 } else { 1e6 }).collect();
    let (straight, slant) = (1.0, std::f32::consts::SQRT_2);
    // Down and to the right, then back up, each pixel taking the best of the neighbours already passed.
    for y in 0..h {
        for x in 0..w {
            let mut best = d[y * w + x];
            if x > 0 { best = best.min(d[y * w + x - 1] + straight) }
            if y > 0 {
                best = best.min(d[(y - 1) * w + x] + straight);
                if x > 0 { best = best.min(d[(y - 1) * w + x - 1] + slant) }
                if x + 1 < w { best = best.min(d[(y - 1) * w + x + 1] + slant) }
            }
            d[y * w + x] = best;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let mut best = d[y * w + x];
            if x + 1 < w { best = best.min(d[y * w + x + 1] + straight) }
            if y + 1 < h {
                best = best.min(d[(y + 1) * w + x] + straight);
                if x + 1 < w { best = best.min(d[(y + 1) * w + x + 1] + slant) }
                if x > 0 { best = best.min(d[(y + 1) * w + x - 1] + slant) }
            }
            d[y * w + x] = best;
        }
    }
    d
}

/// Replaces `n` values, `step` apart, with the average of those up to `reach` away. `line` is room to work in.
fn blur(values: &mut [u16], n: usize, step: usize, reach: usize, line: &mut [u16]) {
    for (i, to) in line[..n].iter_mut().enumerate() {
        *to = values[i * step];
    }
    let part = 65536 / (2 * reach as u32 + 1);
    let mut sum: u32 = line[..reach.min(n)].iter().map(|&v| v as u32).sum();
    for i in 0..n {
        if i + reach < n {
            sum += line[i + reach] as u32;
        }
        if i > reach {
            sum -= line[i - reach - 1] as u32;
        }
        values[i * step] = (sum * part >> 16) as u16;
    }
}

/// "Twenty past" and "four", "Half past" and "noon", "Four" and "o'clock".
fn words(hour: u32, minute: u32, h24: bool) -> (String, String) {
    const ONES: [&str; 20] = [
        "", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen",
        "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
    ];
    let number = |n: u32| match n {
        20 => "twenty".to_string(),
        21.. => format!("twenty-{}", ONES[n as usize - 20]),
        _ => ONES[n as usize].to_string(),
    };
    let first = |s: String| s[..1].to_uppercase() + &s[1..];
    let hour = (hour + (minute > 30) as u32) % 24;
    let name = match hour {
        0 => "midnight".to_string(),
        12 => "noon".to_string(),
        _ => number(if h24 { hour } else { hour % 12 }),
    };
    let part = match minute {
        0 if hour % 12 == 0 => return (first(name), String::new()),
        0 => return (first(name), "o'clock".to_string()),
        15 => "quarter past".to_string(),
        30 => "half past".to_string(),
        45 => "quarter to".to_string(),
        ..30 => number(minute) + " past",
        _ => number(60 - minute) + " to",
    };
    (first(part), name)
}

#[derive(Clone, Copy)]
enum Style {
    Normal,
    Bold,
    /// For large numbers, thin and thick.
    Light,
    Large,
    Right,
    RightBold,
    Center,
    CenterBold,
    Icon,
}

fn rounded((x, y, w, h): Box4, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h },
        radiusX: radius,
        radiusY: radius,
    }
}

fn rgb(color: u32, a: f32) -> D2D1_COLOR_F {
    let part = |shift: u32| (color >> shift & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: part(16), g: part(8), b: part(0), a }
}

/// "Now, until 3:00 PM", "Tomorrow", "Tue 10:00 AM"
fn when(e: &Event, now: DateTime<Local>, h24: bool) -> String {
    let clock = |t: DateTime<Local>| t.format(if h24 { "%H:%M" } else { "%-I:%M %p" }).to_string();
    let day = match (e.start.date_naive() - now.date_naive()).num_days() {
        ..=0 => "Today".to_string(),
        1 => "Tomorrow".to_string(),
        _ => e.start.format("%a").to_string(),
    };
    if e.all_day {
        day
    } else if e.start <= now {
        format!("Now, until {}", clock(e.end))
    } else {
        format!("{day} {}", clock(e.start))
    }
}

/// How old the phone's number is, so an old one isn't mistaken for the level now.
fn ago(seconds: i64) -> String {
    match seconds / 60 {
        ..1 => "Updated just now".into(),
        m @ 1..60 => format!("Updated {m}m ago"),
        m @ 60..1440 => format!("Updated {}h ago", m / 60),
        m => format!("Updated {}d ago", m / 1440),
    }
}

/// "Resets in 4h 5m, at 3:20 AM", "Resets in 4d 9h, Wed 9:00 AM"
fn resets(t: DateTime<Local>, now: DateTime<Local>, h24: bool) -> String {
    // Rounded up, so it never says 0m while there is time left.
    let minutes = ((t - now).num_seconds() + 59) / 60;
    let left = match minutes {
        ..60 => format!("{minutes}m"),
        60..1440 => format!("{}h {}m", minutes / 60, minutes % 60),
        _ => format!("{}d {}h", minutes / 1440, minutes % 1440 / 60),
    };
    let clock = t.format(if h24 { "%H:%M" } else { "%-I:%M %p" });
    if minutes < 1440 { format!("Resets in {left}, at {clock}") } else { format!("Resets in {left}, {} {clock}", t.format("%a")) }
}

#[cfg(test)]
mod tests {
    use super::{*, example::{music, sample}};
    use chrono::TimeZone;
    use deskspace_core::Px;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    #[test]
    fn event_times_read_naturally() {
        let at = |d, h| Local.with_ymd_and_hms(2026, 12, d, h, 0, 0).unwrap();
        let e = |start, end, all_day| Event {
            title: String::new(),
            location: String::new(),
            start,
            end,
            all_day,
            color: None,
        };
        let now = at(18, 14);
        assert_eq!(when(&e(at(18, 13), at(18, 15), false), now, false), "Now, until 3:00 PM");
        assert_eq!(when(&e(at(18, 20), at(18, 21), false), now, true), "Today 20:00");
        assert_eq!(when(&e(at(19, 9), at(19, 10), false), now, false), "Tomorrow 9:00 AM");
        assert_eq!(when(&e(at(22, 0), at(23, 0), true), now, false), "Tue");
        assert_eq!(when(&e(at(17, 0), at(20, 0), true), now, false), "Today");
    }

    #[test]
    fn the_time_reads_as_one_would_say_it() {
        let say = |h, m, h24| {
            let (a, b) = words(h, m, h24);
            format!("{a} {b}").trim().to_string()
        };
        let said = [(16, 20), (16, 0), (16, 31), (23, 45), (0, 0), (12, 30), (9, 1)].map(|(h, m)| say(h, m, false));
        let want =
            ["Twenty past four", "Four o'clock", "Twenty-nine to five", "Quarter to midnight", "Midnight", "Half past noon", "One past nine"];
        assert_eq!(said, want);
        assert_eq!(say(20, 22, true), "Twenty-two past twenty");
    }

    #[test]
    fn a_blur_spreads_evenly_and_keeps_the_amount() {
        let (mut values, mut line) = ([0u16; 18], [0u16; 9]);
        values[8] = 900; // the middle of nine, two apart
        blur(&mut values, 9, 2, 1, &mut line);
        assert_eq!(values[4..13], [0, 0, 299, 0, 299, 0, 299, 0, 0]);
    }

    #[test]
    fn outlines_keep_their_distance() {
        let mut mask = [0u8; 7 * 5];
        mask[2 * 7 + 3] = 255;
        let d = distances(&mask, (7, 5));
        assert_eq!((d[2 * 7 + 3], d[2 * 7 + 5], d[0 * 7 + 3]), (0.0, 2.0, 2.0));
        assert!((d[3 * 7 + 4] - std::f32::consts::SQRT_2).abs() < 1e-5);
    }

    #[test]
    fn glass_is_clear_inside_and_solid_at_the_edges() {
        let look = Look { finish: Finish::Glass, ..Default::default() };
        let p = Painter::new(&look, 0x60CDFF).unwrap();
        let (w, h) = (40, 40);
        let mask: Vec<u8> = (0..w * h).map(|i| if (5..35).contains(&(i % w)) && (5..35).contains(&(i / w)) { 255 } else { 0 }).collect();
        let mut bits: Vec<Pixel> = mask.iter().map(|&a| [a; 4]).collect();
        p.glass(&mut bits, (w, h), 1.0, &mask, None);
        let (middle, edge, lit, away) = (bits[20 * w + 20], bits[20 * w + 35 - 1], bits[6 * w + 6], bits[33 * w + 33]);
        assert!(middle[3] < 140 && edge[3] > 200, "{middle:?} {edge:?}");
        assert!(lit[0] >= away[0] && bits[0] == [0; 4], "{lit:?} {away:?}");
    }

    #[test]
    fn white_text_turns_dark_on_a_light_card() {
        let inks = |look: &str| Painter::new(&serde_json::from_str(look).unwrap(), 0x60CDFF).unwrap().inks;
        assert_eq!(inks(r#"{}"#), [WHITE, WHITE]);
        assert_eq!(inks(r#"{"card": "light"}"#), [WHITE, DARK]);
        assert_eq!(inks(r#"{"card": "light", "card_alpha": 0.1}"#), [WHITE, WHITE]);
        assert_eq!(inks(r#"{"card": "light", "ink": {"own": [1, 2, 3]}}"#), [0x010203, 0x010203]);
        assert!(bright(inks(r#"{"card": "light", "ink": "accent"}"#)[1]) < 81.0);
    }

    #[test]
    fn ages_read_naturally() {
        let read = [-30, 59, 60, 3599, 3600, 86_399, 172_800].map(ago);
        let ages = ["just now", "just now", "1m ago", "59m ago", "1h ago", "23h ago", "2d ago"];
        assert_eq!(read, ages.map(|a| format!("Updated {a}")));
    }

    #[test]
    fn resets_read_naturally() {
        let at = |d, h, m| Local.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap();
        let now = at(18, 23, 15);
        assert_eq!(resets(at(19, 3, 20), now, false), "Resets in 4h 5m, at 3:20 AM");
        assert_eq!(resets(at(18, 23, 16), now, true), "Resets in 1m, at 23:16");
        assert_eq!(resets(at(23, 9, 0), now, false), "Resets in 4d 9h, Wed 9:00 AM");
    }

    #[test]
    fn an_accent_colour_stays_itself_unless_too_dark() {
        assert_eq!(visible(0x60CDFF), 0x60CDFF);
        assert_eq!(visible(0x030303), 0x808080);
        let [_, r, g, b] = visible(0x0000A0).to_be_bytes();
        assert!(b > r && r == g && r > 80, "still blue, but lighter: {r} {g} {b}");
    }

    /// A picture to put widgets on.
    struct Sheet {
        w: usize,
        h: usize,
        bits: Vec<Pixel>,
    }

    impl Sheet {
        /// `ground` is given how far across and down, 0 to 1.
        fn new(w: usize, h: usize, ground: impl Fn(f32, f32) -> [u8; 3]) -> Self {
            let at = |i: usize| ground((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
            Self { w, h, bits: (0..w * h).map(|i| { let [r, g, b] = at(i); [b, g, r, 255] }).collect() }
        }

        /// Returns the size of the widget, in pixels.
        fn put(&mut self, p: &Painter, kind: WidgetKind, m: &Monitor, scene: &Scene, (x, y): (usize, usize)) -> (usize, usize) {
            let (mut size, opacity) = ((0, 0), (p.look.opacity * 255.0) as u32);
            p.draw(kind, m, scene, |_, (pw, ph), pixels| {
                size = (pw as usize, ph as usize);
                for i in 0..size.0 * size.1 {
                    let (from, (tx, ty)) = (unsafe { *pixels.add(i) }, (x + i % size.0, y + i / size.0));
                    if tx < self.w && ty < self.h {
                        let to = &mut self.bits[ty * self.w + tx];
                        for c in 0..3 {
                            to[c] = ((from[c] as u32 * opacity + to[c] as u32 * (255 - from[3] as u32 * opacity / 255)) / 255) as u8;
                        }
                    }
                }
            })
            .unwrap();
            size
        }

        /// `DESKSPACE_OUT=folder`
        fn save(&self, name: &str) {
            let file = std::path::PathBuf::from(std::env::var("DESKSPACE_OUT").expect("set DESKSPACE_OUT")).join(name);
            write_png(&file, self.w as u32, self.h as u32, self.w as u32 * 4, self.bits.as_flattened()).unwrap();
        }
    }

    fn laptop(scale: f32) -> Monitor {
        Monitor {
            key: String::new(),
            name: String::new(),
            path: String::new(),
            px: Px { x: 0, y: 0, w: 2560, h: 1600 },
            mm: Default::default(),
            angle: Default::default(),
            primary: true,
            scale,
        }
    }

    /// Every widget over a bright and a dark picture, then every shape, face and card, to look at:
    /// `DESKSPACE_OUT=folder cargo test -p deskspace sheet -- --ignored --nocapture`
    /// `DESKSPACE_CONFIG` is settings to use: {"style": {"card": "dark"}, "face": "analog"}. `DESKSPACE_SCALE` is 1.75.
    /// `DESKSPACE_NAME` goes before the files' names.
    #[test]
    #[ignore]
    fn sheet() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let name = std::env::var("DESKSPACE_NAME").unwrap_or_default();
        let scale = std::env::var("DESKSPACE_SCALE").map_or(1.75, |s| s.parse().unwrap());
        let m = laptop(scale);
        let config: Config = serde_json::from_str(&std::env::var("DESKSPACE_CONFIG").unwrap_or("{}".into())).unwrap();
        let city = deskspace_core::config::City { name: "Springfield".into(), lat: 0.0, lon: 0.0 };
        let config = Config { city: Some(city), calendar: Some(String::new()), phone: Some(String::new()), ..config };
        let now = Local.with_ymd_and_hms(2026, 12, 18, 10, 8, 42).unwrap();
        let accent = match config.style.tone {
            deskspace_core::config::Tone::Own([r, g, b]) => u32::from_be_bytes([0, r, g, b]),
            _ => 0x4CC2FF,
        };
        let (data, none) = (sample(now), Data::default());
        let painter = Painter::new(&config.style, accent).unwrap();
        fn scene<'a>(config: &'a Config, data: &'a Data, now: DateTime<Local>) -> Scene<'a> {
            Scene { config, data, now, goodnight: false, seconds: false, align: Align::Left, loose: false, picked: false }
        }
        let bright = |_: f32, y: f32| [236 - (y * 40.0) as u8, 222, 190 + (y * 50.0) as u8];
        let dark = |x: f32, y: f32| [12 + (x * 20.0) as u8, 18 + (y * 20.0) as u8, 30 + (y * 24.0) as u8];
        let halves = |x: f32, y: f32| if x < 0.5 { bright(x, y) } else { dark(x, y) };
        let px = |v: f32| (v * scale) as usize;

        // Every widget, with and without something to show.
        let mut all = Sheet::new(px(1296.0), px(830.0), halves);
        for side in 0..2 {
            let mut y = [px(10.0); 2];
            for (column, data) in [&data, &none].into_iter().enumerate() {
                for kind in WidgetKind::ALL {
                    if kind != WidgetKind::Visualizer {
                        let at = (px(648.0 * side as f32 + 12.0 + 316.0 * column as f32), y[column]);
                        y[column] += all.put(&painter, kind, &m, &scene(&config, data, now), at).1 + px(6.0);
                    }
                }
            }
        }
        all.save(&format!("{name}widgets.png"));

        // Four frames of each shape, 33 ms apart.
        use deskspace_core::config::{Shape, Sound};
        let shapes = [Shape::Line, Shape::Ribbons, Shape::Bars, Shape::Dots, Shape::Wave];
        let mut all = Sheet::new(px(1800.0), px(1060.0), |x, y| if y < 0.2 { bright(x, y) } else { dark(x, y) });
        for (column, shape) in shapes.into_iter().enumerate() {
            for row in 0..7 {
                let sound = Sound { shape, width: 340.0 * scale / 2560.0, glow: config.sound.glow || row == 5, ..config.sound };
                let config = Config { sound, ..config.clone() };
                let data = Data { bars: if row == 6 { Default::default() } else { music(row) }, ..Default::default() };
                let now = now + chrono::Duration::milliseconds(33 * row as i64);
                let at = (px(10.0 + 358.0 * column as f32), px(10.0 + 150.0 * row as f32));
                all.put(&painter, WidgetKind::Visualizer, &m, &scene(&config, &data, now), at);
            }
        }
        all.save(&format!("{name}shapes.png"));
        let mut all = Sheet::new(px(2.0 * 878.0), px(750.0), dark);
        for (row, shape) in shapes.into_iter().enumerate() {
            for (column, jitter) in [config.sound.jitter, if row % 2 == 0 { 0.0 } else { 1.0 }].into_iter().enumerate() {
                let config = Config { sound: Sound { shape, jitter, ..config.sound }, ..config.clone() };
                let at = (px(878.0 * column as f32), px(150.0 * row as f32));
                all.put(&painter, WidgetKind::Visualizer, &m, &scene(&config, &data, now), at);
            }
        }
        all.save(&format!("{name}wide.png"));

        // Faces with and without seconds, 12 and 24 hours, then cards.
        let mut all = Sheet::new(px(1296.0), px(1060.0), halves);
        for side in [0.0, 648.0] {
            let mut y = px(8.0);
            for face in [Face::Digital, Face::Stacked, Face::Analog, Face::Words] {
                let mut high = 0;
                for column in 0..2 {
                    let config = Config { face, clock_24h: column == 1, big_seconds: side > 0.0, ..config.clone() };
                    let now = now + chrono::Duration::minutes(column * 739);
                    let align = if column == 1 { Align::Right } else { Align::Left };
                    let shown = Scene { seconds: true, align, ..scene(&config, &data, now) };
                    high = all.put(&painter, WidgetKind::Clock, &m, &shown, (px(side + 10.0 + 318.0 * column as f32), y)).1;
                }
                y += high + px(4.0);
            }
            for (i, card) in [Card::Dark, Card::Light, Card::Tinted, Card::Outline].into_iter().enumerate() {
                let painter = Painter::new(&Look { card, ..config.style.clone() }, accent).unwrap();
                for (column, kind) in [WidgetKind::Weather, WidgetKind::Media].into_iter().enumerate() {
                    let at = (px(side + 10.0 + 318.0 * column as f32), y + i * px(96.0));
                    all.put(&painter, kind, &m, &scene(&config, &data, now), at);
                }
            }
        }
        all.save(&format!("{name}looks.png"));

        // Every sky, by day and by night.
        let mut all = Sheet::new(px(9.0 * 60.0), px(120.0), dark);
        let skies = ["Clear", "Mostly clear", "Partly cloudy", "Cloudy", "Fog", "Drizzle", "Rain", "Snow", "Thunderstorm"];
        for (i, sky) in skies.into_iter().enumerate() {
            for (row, hours) in [0, 12].into_iter().enumerate() {
                let data = Data { weather: Some(Ok(Weather { now: 62, high: 66, low: 50, sky, day: true, next: vec![] })), ..Default::default() };
                let now = now + chrono::Duration::hours(hours);
                // Only the left part stays visible, as the next one is drawn over it.
                let mut one = Sheet::new(px(300.0), px(60.0), dark);
                one.put(&painter, WidgetKind::Weather, &m, &scene(&config, &data, now), (0, 0));
                for y in 0..px(60.0) {
                    let to = (row * px(60.0) + y) * all.w + i * px(60.0);
                    all.bits[to..to + px(60.0)].copy_from_slice(&one.bits[y * one.w + px(10.0)..][..px(60.0)]);
                }
            }
        }
        all.save(&format!("{name}skies.png"));
    }

    /// What one frame of each shape costs, 1536 by 245 pixels:
    /// `cargo test --release -p deskspace frame_costs -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn frame_costs() {
        use deskspace_core::config::{Shape, Sound};
        let (m, data) = (laptop(1.75), Data { bars: music(0), ..Default::default() });
        let painter = Painter::new(&Look::default(), 0x4CC2FF).unwrap();
        let time = |kind, config: &Config| {
            let started = std::time::Instant::now();
            for i in 0..200 {
                let now = Local::now() + chrono::Duration::milliseconds(33 * i);
                let scene = Scene { config, data: &data, now, goodnight: false, seconds: false, align: Align::Left, loose: false, picked: false };
                painter.draw(kind, &m, &scene, |_, _, _| {}).unwrap();
            }
            started.elapsed() / 200
        };
        for shape in [Shape::Line, Shape::Ribbons, Shape::Bars, Shape::Dots, Shape::Wave] {
            let [plain, glow] = [false, true].map(|glow| {
                let sound = Sound { shape, glow, ..Default::default() };
                time(WidgetKind::Visualizer, &Config { sound, ..Default::default() })
            });
            println!("{shape:?}: {plain:?}, with glow {glow:?}");
        }
        println!("Clock: {:?}", time(WidgetKind::Clock, &Config::default()));
    }
}
