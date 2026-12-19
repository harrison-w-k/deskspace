//! Draws the widgets. Each is a small see-through window, painted only when its content changes.

use crate::{
    calendar::Event,
    claude::{Limit, Limits},
    media::{Command, Media},
    spectrum::Bars,
    weather::Weather,
};
use chrono::{DateTime, Local};
use deskspace_core::{Config, WidgetKind, config::Phone};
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

/// Width and height at 100% scaling.
pub fn size(kind: WidgetKind, data: &Data) -> (f32, f32) {
    match kind {
        WidgetKind::Clock => (300.0, 92.0),
        WidgetKind::Date => (300.0, 52.0),
        WidgetKind::Weather => (300.0, 84.0),
        WidgetKind::Media => (300.0, 88.0),
        WidgetKind::Visualizer => (300.0, 72.0),
        WidgetKind::Claude => match &data.claude {
            Some(Ok(_)) => (300.0, 124.0),
            _ => (300.0, 52.0),
        },
        WidgetKind::Phone => (300.0, if data.phone.is_some() { 70.0 } else { 52.0 }),
        WidgetKind::Calendar => match &data.calendar {
            Some(Ok(events)) if !events.is_empty() => (300.0, 20.0 + 44.0 * events.len().min(5) as f32),
            _ => (300.0, 52.0),
        },
        WidgetKind::Goodnight => (52.0, 52.0),
    }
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

    /// Paints a widget into its window and returns its size in pixels.
    pub fn paint(&self, hwnd: HWND, kind: WidgetKind, scale: f32, scene: &Scene) -> Result<(i32, i32)> {
        let (w, h) = size(kind, scene.data);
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
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                    ..Default::default()
                };
                let _ = UpdateLayeredWindow(
                    hwnd,
                    None,
                    None,
                    Some(&SIZE { cx: pw, cy: ph }),
                    Some(dc),
                    Some(&POINT::default()),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            drawn?;
        }
        Ok((pw, ph))
    }

    fn content(&self, kind: WidgetKind, (w, h): (f32, f32), s: &Scene) -> Result<()> {
        if kind == WidgetKind::Goodnight {
            // Nearly black while the screens are, so it can be found again without lighting up the room.
            // Clicks fall through pixels that are fully see-through, so a trace of black stays behind it.
            let (back, cover) = if s.goodnight { (0, 0.02) } else { (0x10131A, 0.80) };
            self.round((0.0, 0.0, w, h), w / 2.0, back, cover)?;
            let (color, alpha) = if s.goodnight { (0x3A3F4A, 0.6) } else { (WHITE, 0.92) };
            return self.icon("\u{E708}", (0.0, 0.0, w, h), 20.0, color, alpha);
        }
        self.round((0.0, 0.0, w, h), 16.0, 0x10131A, 0.80)?;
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
                    self.round((12.0, 12.0, COVER, COVER), 10.0, WHITE, 0.07)?;
                    self.icon("\u{E8D6}", (12.0, 12.0, COVER, COVER), 22.0, WHITE, 0.35)?;
                    self.text("Nothing playing", (90.0, 33.0, w - 108.0, 22.0), 14.0, WHITE, 0.6, Style::Normal)?;
                }
            },
            WidgetKind::Visualizer => {
                // Bars grow both ways from the middle, resting as a row of dots.
                for (i, &level) in s.data.bars.iter().enumerate() {
                    let tall = 4.0 + (h - 24.0) * level;
                    let at = (23.5 + 8.0 * i as f32, (h - tall) / 2.0, 5.0, tall);
                    self.round(at, 2.5, SOUND, 0.35 + 0.65 * level)?;
                }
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
                self.round(cover, 10.0, WHITE, 0.07)?;
                self.icon("\u{E8D6}", cover, 22.0, WHITE, 0.35)?;
            }
        }
        self.text(&m.title, (90.0, 9.0, w - 106.0, 20.0), 14.0, WHITE, 0.95, Style::Bold)?;
        self.text(&m.artist, (90.0, 28.0, w - 106.0, 18.0), 12.0, WHITE, 0.65, Style::Normal)?;
        let play = if m.playing { "\u{E769}" } else { "\u{E768}" };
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
        self.round((18.0, y, wide, 6.0), 3.0, WHITE, 0.12)?;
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

    fn round(&self, at: Box4, radius: f32, color: u32, alpha: f32) -> Result<()> {
        unsafe {
            let brush = self.target.CreateSolidColorBrush(&rgb(color, alpha), None)?;
            self.target.FillRoundedRectangle(&rounded(at, radius), &brush);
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
            let brush = self.target.CreateSolidColorBrush(&rgb(color, alpha), None)?;
            let origin = Vector2 { x: at.0, y: at.1 };
            self.target.DrawTextLayout(origin, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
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
}
