//! Draws the widgets. Each is a small see-through window, painted only when its content changes.

use crate::{
    calendar::Event,
    claude::{Limit, Limits},
    media::{Command, Media},
    spectrum::{BARS, Bars},
    weather::Weather,
};
use chrono::{DateTime, Local};
use deskspace_core::{Config, Monitor, WidgetKind, config::Phone, place::full_size};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::*,
        },
        UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
    },
    core::{PCWSTR, Result, w},
};
use windows_numerics::Vector2;

#[derive(Default)]
pub struct Data {
    pub weather: Option<std::result::Result<Weather, String>>,
    pub calendar: Option<std::result::Result<Vec<Event>, String>>,
    pub claude: Option<std::result::Result<Limits, String>>,
    pub bars: Bars,
    pub media: Option<Media>,
    pub phone: Option<Phone>,
    /// False when another program has the port.
    pub phone_listening: bool,
}

pub const COVER: f32 = 64.0;
const WHITE: u32 = 0xFFFFFF;
const CLAUDE: u32 = 0xD97757;
const NEARLY_OUT: u32 = 0xF04B4B;
const SOUND: u32 = 0x56CCA4;
const PLAIN_EVENT: u32 = 0x4B99D2;
const PORT_TAKEN: &str = "Another app uses its port";

type Box4 = (f32, f32, f32, f32);

/// Width and height at 100% scaling, for what it shows now.
pub fn size(kind: WidgetKind, data: &Data, m: &Monitor) -> (f32, f32) {
    let (w, h) = full_size(kind, m);
    let h = match kind {
        WidgetKind::Claude if !matches!(data.claude, Some(Ok(_))) => 52.0,
        WidgetKind::Phone if data.phone.is_none() => 52.0,
        WidgetKind::Calendar => match &data.calendar {
            Some(Ok(events)) if !events.is_empty() => 20.0 + 44.0 * events.len().min(5) as f32,
            _ => 52.0,
        },
        _ => h,
    };
    (w, h)
}

/// How far the visualizer's line is from the middle, -1 to 1, at `x` from -1 to 1 along it. `far` is the same
/// distance from the centre at 100% scaling. Bass is in the centre and treble at both ends, and the waves run
/// outwards.
fn wave(bars: &Bars, x: f32, far: f32, seconds: f64) -> f32 {
    let at = x.abs() * (BARS - 1) as f32;
    // A soft average of nearby bars, mirrored at the centre so there is no kink there.
    let (mut sum, mut all) = (0.0, 0.0);
    for (i, bar) in bars.iter().enumerate() {
        let near = |d: f32| (-d * d / 4.0).exp();
        let weight = near(i as f32 - at) + near(i as f32 + at);
        sum += bar * weight;
        all += weight;
    }
    let loud = (sum / all).powf(1.5);
    // Distance from the centre, rounded off where its sign changes.
    let out = (far * far + 900.0).sqrt() as f64;
    let ripple = (out / 24.0 - seconds * 5.0).sin() * 0.7 + (out / 41.0 - seconds * 3.1).sin() * 0.3;
    loud * (1.0 - x * x) * ripple as f32
}

/// The media button at a point of the widget.
pub fn media_button(x: f32, y: f32) -> Option<Command> {
    if y < 48.0 {
        return None;
    }
    match x {
        88.0..122.0 => Some(Command::Previous),
        122.0..156.0 => Some(Command::Toggle),
        156.0..190.0 => Some(Command::Next),
        _ => None,
    }
}

pub struct Painter {
    target: ID2D1DCRenderTarget,
    write: IDWriteFactory,
}

pub struct Scene<'a> {
    pub config: &'a Config,
    pub data: &'a Data,
    pub now: DateTime<Local>,
    pub goodnight: bool,
}

impl Painter {
    pub fn new() -> Result<Self> {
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
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(Self { target, write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? })
        }
    }

    /// Paints a widget into its window.
    pub fn paint(&self, hwnd: HWND, kind: WidgetKind, m: &Monitor, scene: &Scene) -> Result<()> {
        self.draw(kind, m, scene, |dc, (cx, cy), _| unsafe {
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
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

    /// Draws a widget and hands it to `show`, with its size in pixels and the pixels themselves.
    fn draw(
        &self,
        kind: WidgetKind,
        m: &Monitor,
        scene: &Scene,
        show: impl FnOnce(HDC, (i32, i32), *const [u8; 4]),
    ) -> Result<()> {
        let ((w, h), scale) = (size(kind, scene.data, m), m.scale);
        let (pw, ph) = ((w * scale).round() as i32, (h * scale).round() as i32);
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: pw,
                    biHeight: -ph,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let old = SelectObject(dc, bitmap.into());
            let drawn = (|| {
                self.target.BindDC(dc, &RECT { left: 0, top: 0, right: pw, bottom: ph })?;
                self.target.SetDpi(96.0 * scale, 96.0 * scale);
                self.target.BeginDraw();
                self.target.Clear(Some(&D2D1_COLOR_F::default()));
                let content = self.content(kind, (w, h), scene);
                self.target.EndDraw(None, None).and(content)
            })();
            if drawn.is_ok() {
                show(dc, (pw, ph), bits.cast());
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            drawn?;
        }
        Ok(())
    }

    fn content(&self, kind: WidgetKind, (w, h): (f32, f32), s: &Scene) -> Result<()> {
        if kind == WidgetKind::Goodnight {
            // Nearly black while the screens are, so it can be found again without lighting up the room.
            self.clickable((0.0, 0.0, w, h))?;
            let (color, alpha) = if s.goodnight { (0x3A3F4A, 0.6) } else { (WHITE, 0.92) };
            return self.icon("\u{E708}", (0.0, 0.0, w, h), 20.0, color, alpha);
        }
        let unset = match kind {
            WidgetKind::Weather => s.config.city.is_none(),
            WidgetKind::Calendar => s.config.calendar.is_none(),
            WidgetKind::Phone => s.config.phone.is_none(),
            _ => false,
        };
        if unset {
            self.clickable((0.0, 0.0, w, h))?; // opens the settings
        }
        let line = |y: f32, h: f32| (18.0, y, w - 36.0, h);
        match kind {
            WidgetKind::Clock => {
                let time = if s.config.clock_24h { s.now.format("%H:%M") } else { s.now.format("%-I:%M") };
                self.text(&time.to_string(), (18.0, 6.0, 230.0, 78.0), 60.0, WHITE, 0.96, Style::Light)?;
                if !s.config.clock_24h {
                    let half = s.now.format("%p").to_string();
                    self.text(&half, (w - 60.0, 50.0, 42.0, 24.0), 15.0, WHITE, 0.6, Style::Right)?;
                }
            }
            WidgetKind::Date => {
                self.text(&s.now.format("%A").to_string(), line(14.0, 24.0), 16.0, WHITE, 0.95, Style::Bold)?;
                self.text(&s.now.format("%B %-d").to_string(), line(14.0, 24.0), 16.0, WHITE, 0.7, Style::Right)?;
            }
            WidgetKind::Weather => match (&s.config.city, &s.data.weather) {
                (None, _) => self.note("Weather", "Choose a city in DeskSpace", w)?,
                (Some(c), Some(Ok(now))) => {
                    self.text(&format!("{}°", now.now), (18.0, 8.0, 110.0, 64.0), 44.0, WHITE, 0.96, Style::Light)?;
                    let right = |y: f32| (120.0, y, w - 138.0, 20.0);
                    self.text(now.sky, right(12.0), 14.0, WHITE, 0.95, Style::RightBold)?;
                    let range = format!("{}° / {}°", now.high, now.low);
                    self.text(&range, right(32.0), 13.0, WHITE, 0.7, Style::Right)?;
                    self.text(&c.name, right(51.0), 12.0, WHITE, 0.55, Style::Right)?;
                }
                (Some(_), Some(Err(e))) => self.note("Weather", e, w)?,
                (Some(_), None) => self.note("Weather", "Loading", w)?,
            },
            WidgetKind::Media => match &s.data.media {
                Some(m) => self.media(m, w)?,
                None => {
                    self.icon("\u{E8D6}", (12.0, 12.0, COVER, COVER), 22.0, WHITE, 0.35)?;
                    self.text("Nothing playing", (90.0, 33.0, w - 108.0, 22.0), 14.0, WHITE, 0.6, Style::Normal)?;
                }
            },
            WidgetKind::Visualizer => {
                let seconds = s.now.timestamp_millis() as f64 / 1000.0;
                let steps = (w / 4.0) as usize;
                let line: Vec<_> = (0..=steps)
                    .map(|i| {
                        let x = i as f32 / steps as f32 * 2.0 - 1.0;
                        let up = wave(&s.data.bars, x, x * w / 2.0, seconds);
                        Vector2 { x: (x + 1.0) * w / 2.0, y: h / 2.0 - up * (h / 2.0 - 6.0) }
                    })
                    .collect();
                self.line(&line)?;
            }
            WidgetKind::Claude => match &s.data.claude {
                None => self.note("Claude", "Loading", w)?,
                Some(Err(e)) => self.note("Claude", e, w)?,
                Some(Ok(l)) => {
                    let parts = [("Claude, 5 hours", &l.five_hours), ("Claude, week", &l.week)];
                    for (i, (name, limit)) in parts.into_iter().enumerate() {
                        self.limit(name, limit.as_ref(), 10.0 + 54.0 * i as f32, s, w)?;
                    }
                }
            },
            WidgetKind::Phone => match s.data.phone {
                Some(p) => {
                    self.text("iPhone", (18.0, 10.0, 150.0, 20.0), 14.0, WHITE, 0.95, Style::Bold)?;
                    self.text(&format!("{}%", p.level), (168.0, 10.0, w - 186.0, 20.0), 14.0, WHITE, 0.95, Style::Right)?;
                    self.bar(34.0, w, p.level as u32, if p.level <= 20 { NEARLY_OUT } else { SOUND })?;
                    let told = if s.config.phone.is_none() {
                        "Set it up again in DeskSpace".into()
                    } else if !s.data.phone_listening {
                        PORT_TAKEN.into()
                    } else {
                        ago(s.now.timestamp() - p.at)
                    };
                    self.text(&told, line(42.0, 18.0), 12.0, WHITE, 0.65, Style::Normal)?;
                }
                None if s.config.phone.is_none() => self.note("iPhone", "Set it up in DeskSpace", w)?,
                None if !s.data.phone_listening => self.note("iPhone", PORT_TAKEN, w)?,
                None => self.note("iPhone", "Waiting for its Shortcut", w)?,
            },
            WidgetKind::Calendar => match (&s.config.calendar, &s.data.calendar) {
                (None, _) => self.note("Calendar", "Add it in DeskSpace", w)?,
                (_, None) => self.note("Calendar", "Loading", w)?,
                (_, Some(Err(e))) => self.note("Calendar", e, w)?,
                (_, Some(Ok(events))) if events.is_empty() => self.note("Calendar", "Nothing this week", w)?,
                (_, Some(Ok(events))) => {
                    for (i, e) in events.iter().take(5).enumerate() {
                        let y = 10.0 + 44.0 * i as f32;
                        self.round((16.0, y + 6.0, 3.0, 32.0), 1.5, e.color.unwrap_or(PLAIN_EVENT), 1.0)?;
                        self.text(&e.title, (28.0, y + 2.0, w - 44.0, 20.0), 14.0, WHITE, 0.95, Style::Bold)?;
                        let mut detail = when(e, s.now, s.config.clock_24h);
                        if !e.location.is_empty() {
                            detail += " · ";
                            detail += &e.location;
                        }
                        self.text(&detail, (28.0, y + 21.0, w - 44.0, 18.0), 12.0, WHITE, 0.65, Style::Normal)?;
                    }
                }
            },
            WidgetKind::Goodnight => {}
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
            },
            None => {
                self.icon("\u{E8D6}", cover, 22.0, WHITE, 0.35)?;
            }
        }
        self.text(&m.title, (90.0, 9.0, w - 106.0, 20.0), 14.0, WHITE, 0.95, Style::Bold)?;
        self.text(&m.artist, (90.0, 28.0, w - 106.0, 18.0), 12.0, WHITE, 0.65, Style::Normal)?;
        let play = if m.playing { "\u{E769}" } else { "\u{E768}" };
        self.clickable((88.0, 48.0, 102.0, 34.0))?;
        for (glyph, x) in [("\u{E892}", 88.0), (play, 122.0), ("\u{E893}", 156.0)] {
            self.icon(glyph, (x, 48.0, 34.0, 34.0), 15.0, WHITE, 0.9)?;
        }
        Ok(())
    }

    fn limit(&self, name: &str, limit: Option<&Limit>, y: f32, s: &Scene, w: f32) -> Result<()> {
        // Once a limit has reset, the old number means nothing.
        let limit = limit.filter(|l| l.resets.is_none_or(|t| t > s.now));
        let used = limit.map_or(0, |l| l.used);
        let wide = w - 36.0;
        self.text(name, (18.0, y, 150.0, 20.0), 14.0, WHITE, 0.95, Style::Bold)?;
        self.text(&format!("{used}% used"), (168.0, y, w - 186.0, 20.0), 14.0, WHITE, 0.95, Style::Right)?;
        self.bar(y + 24.0, w, used, if used >= 90 { NEARLY_OUT } else { CLAUDE })?;
        let resets = limit.and_then(|l| l.resets).map_or("Starts with your next message".into(), |t| {
            resets(t, s.now, s.config.clock_24h)
        });
        self.text(&resets, (18.0, y + 32.0, wide, 18.0), 12.0, WHITE, 0.65, Style::Normal)
    }

    fn bar(&self, y: f32, w: f32, percent: u32, color: u32) -> Result<()> {
        let wide = w - 36.0;
        self.round((18.0, y, wide, 6.0), 3.0, WHITE, 0.25)?;
        if percent > 0 {
            let filled = (wide * percent.min(100) as f32 / 100.0).max(6.0);
            self.round((18.0, y, filled, 6.0), 3.0, color, 1.0)?;
        }
        Ok(())
    }

    /// A one-line widget with nothing to show yet.
    fn note(&self, title: &str, text: &str, w: f32) -> Result<()> {
        self.text(title, (18.0, 15.0, 80.0, 22.0), 14.0, WHITE, 0.9, Style::Bold)?;
        self.text(text, (92.0, 15.0, w - 110.0, 22.0), 13.0, WHITE, 0.65, Style::Right)
    }

    /// Clicks fall through pixels that are fully see-through, so this leaves a trace nobody can see.
    fn clickable(&self, at: Box4) -> Result<()> {
        unsafe {
            let brush = self.target.CreateSolidColorBrush(&rgb(0, 0.004), None)?;
            self.target.FillRoundedRectangle(&rounded(at, 0.0), &brush);
        }
        Ok(())
    }

    /// With nothing behind them, widgets need a shadow to be readable on a bright wallpaper.
    fn round(&self, at: Box4, radius: f32, color: u32, alpha: f32) -> Result<()> {
        unsafe {
            let shadow = self.target.CreateSolidColorBrush(&rgb(0, 0.3 * alpha), None)?;
            let around = (at.0 - 1.0, at.1 - 0.5, at.2 + 2.0, at.3 + 2.0);
            self.target.FillRoundedRectangle(&rounded(around, radius + 1.0), &shadow);
            let brush = self.target.CreateSolidColorBrush(&rgb(color, alpha), None)?;
            self.target.FillRoundedRectangle(&rounded(at, radius), &brush);
        }
        Ok(())
    }

    fn line(&self, points: &[Vector2]) -> Result<()> {
        unsafe {
            let path = self.target.GetFactory()?.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(points[0], D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLines(&points[1..]);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            for (color, alpha, thick) in [(0, 0.2, 6.0), (SOUND, 0.95, 2.5)] {
                let brush = self.target.CreateSolidColorBrush(&rgb(color, alpha), None)?;
                self.target.DrawGeometry(&path, &brush, thick, None);
            }
        }
        Ok(())
    }

    fn icon(&self, glyph: &str, at: Box4, size: f32, color: u32, alpha: f32) -> Result<()> {
        self.text(glyph, at, size, color, alpha, Style::Icon)
    }

    fn text(&self, text: &str, at: Box4, size: f32, color: u32, alpha: f32, style: Style) -> Result<()> {
        let (font, weight, align): (PCWSTR, _, _) = match style {
            Style::Normal => (w!("Segoe UI Variable Text"), DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING),
            Style::Bold => (w!("Segoe UI Variable Text"), DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING),
            Style::Right => (w!("Segoe UI Variable Text"), DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING),
            Style::RightBold => {
                (w!("Segoe UI Variable Text"), DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING)
            }
            Style::Light => {
                (w!("Segoe UI Variable Display"), DWRITE_FONT_WEIGHT_LIGHT, DWRITE_TEXT_ALIGNMENT_LEADING)
            }
            Style::Icon => (w!("Segoe Fluent Icons"), DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER),
        };
        unsafe {
            let format = self.write.CreateTextFormat(
                font,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            format.SetTextAlignment(align)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let cut = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            format.SetTrimming(&cut, &self.write.CreateEllipsisTrimmingSign(&format)?)?;
            let wide: Vec<u16> = text.encode_utf16().collect();
            let layout = self.write.CreateTextLayout(&wide, &format, at.2, at.3)?;
            let shadow = self.target.CreateSolidColorBrush(&rgb(0, 0.32), None)?;
            let brush = self.target.CreateSolidColorBrush(&rgb(color, alpha), None)?;
            let around = [(0.0, -0.8), (-1.0, 0.0), (1.0, 0.0), (0.0, 1.0), (0.0, 2.0)].map(|by| (by, &shadow));
            for ((x, y), brush) in around.into_iter().chain([((0.0, 0.0), &brush)]) {
                let origin = Vector2 { x: at.0 + x, y: at.1 + y };
                self.target.DrawTextLayout(origin, &layout, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Style {
    Normal,
    Bold,
    Light,
    Right,
    RightBold,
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
    use super::*;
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
    fn the_sound_line_is_symmetric_and_rests_flat() {
        let loud: Bars = std::array::from_fn(|i| 1.0 - i as f32 / BARS as f32);
        let at = |bars, x: f32, t| wave(bars, x, x * 850.0, t);
        let mut most = 0.0f32;
        for i in 0..=200 {
            let x = i as f32 / 200.0;
            assert_eq!(at(&loud, x, 1.5), at(&loud, -x, 1.5));
            assert_eq!(at(&[0.0; BARS], x, 1.5), 0.0);
            most = most.max(at(&loud, x, 1.5).abs());
        }
        assert!(most > 0.4 && most <= 1.0, "{most}");
        assert_eq!(at(&loud, 1.0, 1.5), 0.0);
        assert_ne!(at(&loud, 0.2, 1.5), at(&loud, 0.2, 1.6));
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

    /// Every widget over a half bright, half dark picture, to look at:
    /// `DESKSPACE_OUT=file.png cargo test --release -p deskspace sheet -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn sheet() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let m = Monitor {
            key: String::new(),
            name: String::new(),
            path: String::new(),
            px: Px { x: 0, y: 0, w: 2560, h: 1600 },
            mm: Default::default(),
            angle: Default::default(),
            primary: true,
            scale: 1.75,
        };
        let bars = std::array::from_fn(|i| (0.95 - i as f32 * 0.02) * (0.75 + 0.25 * (i as f32 * 1.7).sin()));
        let data = Data { bars, phone: Some(Phone { level: 15, at: 0 }), ..Default::default() };
        let config = Config::default();
        let scene = Scene { config: &config, data: &data, now: Local::now(), goodnight: false };
        let painter = Painter::new().unwrap();
        let (w, h) = (2560usize, 1600usize);
        let mut sheet: Vec<[u8; 4]> =
            (0..w * h).map(|i| if i % w < w / 2 { [235, 225, 170, 255] } else { [30, 18, 12, 255] }).collect();
        for side in [0, 1280] {
            let mut y = 0;
            for kind in WidgetKind::ALL {
                let x = if kind == WidgetKind::Visualizer { 0 } else { side };
                let draw = |dc, (pw, ph): (i32, i32), pixels: *const [u8; 4]| {
                    let _: HDC = dc;
                    let clear = (0..pw * ph).filter(|&i| unsafe { (*pixels.add(i as usize))[3] } <= 2).count();
                    println!("{kind:?}: {}% see-through", clear as i32 * 100 / (pw * ph));
                    for i in 0..(pw * ph) as usize {
                        let (px, to) = (unsafe { *pixels.add(i) }, (y + i / pw as usize) * w + x + i % pw as usize);
                        for c in 0..3 {
                            sheet[to][c] = px[c] + (sheet[to][c] as u32 * (255 - px[3] as u32) / 255) as u8;
                        }
                    }
                    y += ph as usize;
                };
                if kind != WidgetKind::Visualizer || side == 0 {
                    painter.draw(kind, &m, &scene, draw).unwrap();
                }
            }
        }
        let started = std::time::Instant::now();
        for _ in 0..100 {
            painter.draw(WidgetKind::Visualizer, &m, &scene, |_, _, _| {}).unwrap();
        }
        println!("the line takes {:?}", started.elapsed() / 100);
        let file = std::env::var("DESKSPACE_OUT").expect("set DESKSPACE_OUT");
        crate::still::write_png(file.as_ref(), w as u32, h as u32, w as u32 * 4, sheet.as_flattened()).unwrap();
    }
}
