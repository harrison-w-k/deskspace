//! Widgets with made-up contents, drawn exactly as the app draws them, and the names of fonts in their own letters.

use deskspace_core::{Config, WidgetKind};
use deskspace_widgets::preview;
use eframe::egui::{Color32, ColorImage};
use windows::{
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        Imaging::*,
    },
    core::{HSTRING, Result, w},
};
use windows_numerics::Vector2;

#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    /// Each widget and its box: left, top, width, height.
    pub parts: Vec<(WidgetKind, [f32; 4])>,
    /// Pixels for each of those units.
    pub scale: f32,
    /// Only what matters to how widgets look. All are drawn in its `style`.
    pub config: Config,
    pub tone: [u8; 3],
}

pub fn draw(s: &Sample, [w, h]: [u32; 2]) -> Result<ColorImage> {
    let ([r, g, b], size) = (s.tone, [w as usize, h as usize]);
    let pixels = preview(&s.config, u32::from_be_bytes([0, r, g, b]), &s.parts, s.scale, size.into())?;
    let pixels = pixels.into_iter().map(|[b, g, r, a]| Color32::from_rgba_premultiplied(r, g, b, a));
    Ok(ColorImage::new(size, pixels.collect()))
}

/// A font's name at the left and some digits at the right, both white and in that font.
pub fn lettering(wic: &IWICImagingFactory, font: &str, scale: f32, [w, h]: [u32; 2]) -> Result<ColorImage> {
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let bitmap = wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand)?;
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let to = factory.CreateWicBitmapRenderTarget(&bitmap, &D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0 * scale,
            dpiY: 96.0 * scale,
            ..Default::default()
        })?;
        to.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let brush = to.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None)?;
        let (wide, high, digits) = (w as f32 / scale, h as f32 / scale, 62.0);
        let (weight, slope, width) = (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL);
        to.BeginDraw();
        to.Clear(Some(&D2D1_COLOR_F::default()));
        let parts = [
            (font, 0.0, wide - digits - 8.0, DWRITE_TEXT_ALIGNMENT_LEADING),
            ("10:24", wide - digits, digits, DWRITE_TEXT_ALIGNMENT_TRAILING),
        ];
        for (text, x, room, align) in parts {
            let format = write.CreateTextFormat(&HSTRING::from(font), None, weight, slope, width, 17.0, w!("en-us"))?;
            format.SetTextAlignment(align)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let cut = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            format.SetTrimming(&cut, &write.CreateEllipsisTrimmingSign(&format)?)?;
            let text: Vec<u16> = text.encode_utf16().collect();
            let layout = write.CreateTextLayout(&text, &format, room.max(1.0), high)?;
            to.DrawTextLayout(Vector2 { x, y: 0.0 }, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
        to.EndDraw(None, None)?;
        bitmap.CopyPixels(std::ptr::null(), w * 4, &mut pixels)?;
    }
    // White, so it doesn't matter that blue comes before red.
    Ok(ColorImage::from_rgba_premultiplied([w as usize, h as usize], &pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_are_shown_in_their_own_letters() {
        crate::pictures::start_com();
        let wic = crate::pictures::factory().unwrap();
        // The digits alone, since the names differ anyway.
        let digits = |font: &str| -> Vec<Color32> {
            let image = lettering(&wic, font, 1.0, [300, 36]).unwrap();
            image.pixels().chunks(300).flat_map(|row| row[238..].to_vec()).collect()
        };
        let (georgia, consolas) = (digits("Georgia"), digits("Consolas"));
        assert!(georgia.iter().any(|p| p.a() > 200));
        assert_ne!(georgia, consolas);
    }
}
