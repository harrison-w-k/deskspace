//! Ready-made looks to choose from: text styles, colours for the effects, and whole themes.

use deskspace_core::{
    Wallpaper,
    config::{Card, Edge, EffectLook, Face, Finish, Ink, Shape, Sound, Style, Theme, Tone, Weight},
};

static PICTURES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/effects.rs"));

/// The picture of a built-in effect, if one came with this program.
pub fn picture(effect: &str) -> Option<&'static [u8]> {
    let file = effect.to_lowercase().replace(' ', "-");
    PICTURES.iter().find(|(name, _)| *name == file).map(|(_, bytes)| *bytes)
}

type Colors = [[u8; 3]; 3];

/// About the colours an effect has by itself: dark, middle and bright.
pub fn own_colors(effect: &str) -> Colors {
    match effect {
        "Aurora" => [[6, 12, 34], [24, 110, 112], [104, 232, 170]],
        "Starfield" => [[3, 4, 12], [38, 46, 92], [226, 232, 255]],
        "Rain" => [[10, 16, 26], [44, 70, 96], [166, 198, 222]],
        "Room" => [[14, 16, 24], [64, 72, 100], [196, 208, 236]],
        "Waves" => [[4, 20, 42], [14, 84, 130], [116, 206, 224]],
        "Nebula" => [[12, 6, 30], [112, 44, 136], [244, 150, 190]],
        "Fireflies" => [[6, 16, 14], [26, 60, 42], [246, 214, 110]],
        "Snow" => [[18, 26, 44], [86, 110, 148], [238, 244, 252]],
        "Lava" => [[26, 6, 10], [178, 40, 22], [255, 176, 66]],
        "Sunset grid" => [[22, 8, 48], [206, 48, 134], [255, 186, 92]],
        "Blocks" => [[16, 20, 34], [58, 82, 140], [132, 170, 232]],
        _ => [[20, 14, 34], [104, 66, 140], [222, 178, 226]],
    }
}

pub const PALETTES: [(&str, Colors); 10] = [
    ("Ocean", [[3, 18, 38], [10, 96, 138], [128, 222, 226]]),
    ("Forest", [[6, 20, 16], [30, 98, 66], [186, 226, 132]]),
    ("Ember", [[24, 8, 10], [176, 52, 28], [255, 190, 92]]),
    ("Rose", [[34, 10, 28], [184, 62, 104], [255, 186, 190]]),
    ("Violet", [[16, 8, 40], [96, 60, 186], [204, 170, 255]]),
    ("Ice", [[12, 22, 38], [84, 132, 178], [226, 242, 255]]),
    ("Gold", [[22, 16, 8], [146, 100, 32], [250, 218, 138]]),
    ("Mint", [[6, 24, 28], [28, 132, 120], [176, 246, 214]]),
    ("Candy", [[40, 12, 62], [226, 66, 150], [112, 226, 255]]),
    ("Grey", [[8, 9, 11], [78, 84, 94], [222, 226, 232]]),
];

/// Text styles for different kinds of wallpaper.
pub fn styles() -> Vec<(&'static str, Style)> {
    let style = |font: &str| Style { font: Some(font.into()), ..Default::default() };
    let (light, bold) = (Weight::Light, Weight::Bold);
    vec![
        ("Windows", Style::default()),
        ("Glass", Style { card: Card::Light, card_alpha: 0.16, corners: 20.0, shadow: 0.35, ..Default::default() }),
        ("Liquid glass", Style { finish: Finish::Glass, weight: bold, shadow: 0.45, opacity: 1.0, ..style("Segoe UI Variable Display") }),
        ("High contrast", Style { finish: Finish::Contrast, weight: bold, shadow: 0.0, opacity: 1.0, ..Default::default() }),
        ("Smoke", Style { card: Card::Dark, card_alpha: 0.5, corners: 16.0, shadow: 0.2, ..Default::default() }),
        (
            "Minimal",
            Style { weight: light, tone: Tone::Own([255; 3]), shadow: 0.25, opacity: 0.9, ..style("Segoe UI Variable Display") },
        ),
        (
            "Paper",
            Style {
                ink: Ink::Own([46, 40, 34]),
                tone: Tone::Own([176, 74, 48]),
                card: Card::Light,
                card_alpha: 0.9,
                corners: 4.0,
                shadow: 0.0,
                ..style("Georgia")
            },
        ),
        (
            "Neon",
            Style {
                weight: light,
                capitals: true,
                ink: Ink::Own([255, 122, 219]),
                tone: Tone::Own([64, 236, 255]),
                card: Card::Outline,
                card_alpha: 0.7,
                corners: 8.0,
                shadow: 0.7,
                ..style("Bahnschrift")
            },
        ),
        (
            "Mono",
            Style { tone: Tone::Own([255; 3]), card: Card::Dark, card_alpha: 0.75, corners: 0.0, shadow: 0.0, ..style("Cascadia Mono") },
        ),
        ("Tinted", Style { tone: Tone::Wallpaper, card: Card::Tinted, card_alpha: 0.3, corners: 18.0, ..Default::default() }),
        ("Blocky", Style { weight: bold, blocky: true, ..style("Consolas") }),
        (
            "Terminal",
            Style { ink: Ink::Own([126, 231, 135]), tone: Tone::Own([126, 231, 135]), ..style("Cascadia Mono") },
        ),
        ("Sci-fi", Style { weight: light, capitals: true, ink: Ink::Own([125, 207, 255]), ..style("Bahnschrift") }),
        ("Poster", Style { weight: bold, capitals: true, ..style("Franklin Gothic") }),
        ("Storybook", Style { ink: Ink::Own([255, 236, 200]), tone: Tone::Own([236, 176, 96]), ..style("Georgia") }),
        ("Handwritten", style("Segoe Print")),
        ("Elegant", Style { weight: light, capitals: true, ..style("Century Gothic") }),
        ("Rounded", style("Arial Rounded MT")),
        (
            "Neon sign",
            Style {
                ink: Ink::Own([255, 214, 246]),
                tone: Tone::Own([255, 64, 196]),
                glow: true,
                shadow: 0.8,
                ..style("Segoe Script")
            },
        ),
        (
            "Framed",
            Style {
                ink: Ink::Own([250, 240, 214]),
                tone: Tone::Own([224, 178, 92]),
                card: Card::Own([24, 30, 44]),
                card_alpha: 0.55,
                border: 2.0,
                border_ink: Edge::Accent,
                corners: 6.0,
                ..style("Palatino Linotype")
            },
        ),
        (
            "Airy",
            Style { weight: light, capitals: true, spacing: 0.18, shadow: 0.35, ..style("Segoe UI") },
        ),
        ("Magazine", Style { italic: true, digits: Some("Impact".into()), ..style("Georgia") }),
    ]
}

/// Whole looks: an effect, a text style, the sound line and the clock.
pub fn themes() -> Vec<(&'static str, Theme)> {
    let styles = styles();
    let style = |name: &str| styles.iter().find(|(n, _)| *n == name).map(|(_, s)| s.clone()).unwrap_or_default();
    let theme = |effect: &str, colors: Option<&str>, style: Style, face: Face, sound: Sound| {
        let colors = colors.and_then(|c| PALETTES.iter().find(|(n, _)| *n == c)).map(|(_, c)| *c);
        let look = EffectLook { colors, ..Default::default() };
        Theme {
            style,
            looks: Default::default(),
            sound,
            face,
            wallpaper: Some(Wallpaper::Effect { name: effect.into() }),
            effects: [(effect.to_string(), look)].into(),
            layout: None,
        }
    };
    let sound = |shape, jitter, thickness, glow| Sound { shape, jitter, thickness, glow, ..Default::default() };
    vec![
        ("Northern night", theme("Aurora", None, style("Glass"), Face::Digital, sound(Shape::Ribbons, 0.2, 2.0, true))),
        ("Arcade", theme("Sunset grid", None, style("Neon"), Face::Digital, sound(Shape::Bars, 0.8, 4.0, true))),
        ("Still water", theme("Waves", None, style("Minimal"), Face::Stacked, sound(Shape::Wave, 0.1, 2.0, false))),
        ("Campfire", theme("Fireflies", None, style("Storybook"), Face::Words, sound(Shape::Line, 0.3, 2.5, true))),
        ("Deep space", theme("Nebula", Some("Violet"), style("Sci-fi"), Face::Digital, sound(Shape::Line, 0.6, 2.0, true))),
        ("First snow", theme("Snow", None, style("Smoke"), Face::Analog, sound(Shape::Dots, 0.3, 3.0, false))),
        ("Pixel garden", theme("Blocks", Some("Forest"), style("Blocky"), Face::Digital, sound(Shape::Bars, 0.7, 6.0, false))),
        ("Reading room", theme("Silk", Some("Gold"), style("Paper"), Face::Analog, sound(Shape::Wave, 0.1, 2.0, false))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskspace_core::config::EFFECTS;

    #[test]
    fn themes_use_effects_that_exist() {
        for (name, theme) in themes() {
            let Some(Wallpaper::Effect { name: effect }) = theme.wallpaper else { panic!("{name}") };
            assert!(EFFECTS.contains(&effect.as_str()) && theme.effects.contains_key(&effect), "{name}");
        }
        // Pictures are found by name, so a misspelled file would silently stay unused.
        let known = EFFECTS.map(|e| e.to_lowercase().replace(' ', "-"));
        assert!(PICTURES.iter().all(|(name, _)| known.contains(&name.to_string())));
    }
}
