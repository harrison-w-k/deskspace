use crate::layout::{Angle, Framing, Rect};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{collections::BTreeMap, fs, io, path::PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Wallpaper {
    /// Leave Windows' own wallpaper alone.
    #[default]
    Windows,
    Image { path: PathBuf },
    Video { path: PathBuf },
    Effect { name: String },
    /// A Wallpaper Engine scene: its `scene.pkg`.
    Scene { path: PathBuf },
}

/// Built-in effects, in the order the shader numbers them.
pub const EFFECTS: [&str; 4] = ["Aurora", "Starfield", "Rain", "Room"];

/// What the wallpaper's point of view follows, so that it looks like space behind the screens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Follow {
    #[default]
    Nothing,
    Mouse,
    Head,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WidgetKind {
    Clock,
    Date,
    Media,
    Visualizer,
    Weather,
    Claude,
    Vitals,
    Phone,
    Calendar,
    Goodnight,
}

impl WidgetKind {
    pub const ALL: [WidgetKind; 10] = [
        Self::Clock,
        Self::Date,
        Self::Media,
        Self::Visualizer,
        Self::Weather,
        Self::Claude,
        Self::Vitals,
        Self::Phone,
        Self::Calendar,
        Self::Goodnight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Clock => "Clock",
            Self::Date => "Date",
            Self::Media => "Now playing",
            Self::Visualizer => "Audio visualizer",
            Self::Weather => "Weather",
            Self::Claude => "Claude usage",
            Self::Vitals => "System vitals",
            Self::Phone => "iPhone battery",
            Self::Calendar => "Google Calendar",
            Self::Goodnight => "Goodnight button",
        }
    }
}

/// How one monitor's part of the wallpaper is adjusted, so it matches the others. Each is -1 to 1; 0 changes nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    /// Above 0 is more orange, below is more blue.
    pub warmth: f32,
    /// Above 0 is more pink, below is more green.
    pub tint: f32,
    /// How strong each colour is, like the red, green and blue gain in a monitor's own menu.
    pub red: f32,
    pub green: f32,
    pub blue: f32,
}

impl Look {
    /// What to multiply (red, green, blue, 1) by to get each of the new red, green and blue.
    pub fn matrix(&self) -> [[f32; 4]; 3] {
        let luma = [0.2126, 0.7152, 0.0722];
        let gain = [1.0 + 0.25 * self.warmth, 1.0 - 0.2 * self.tint, 1.0 - 0.25 * self.warmth];
        // Warmth and tint leave greys as bright as they were.
        let bright: f32 = (0..3).map(|i| luma[i] * gain[i]).sum();
        let gain = gain.map(|g| g / bright);
        let (by, contrast, colour) =
            (1.0 + 0.5 * self.brightness, 1.0 + 0.5 * self.contrast, 1.0 + self.saturation);
        let strength = [self.red, self.green, self.blue].map(|v| 1.0 + 0.5 * v);
        std::array::from_fn(|to| {
            std::array::from_fn(|from| strength[to] * match from {
                3 => 0.5 * (1.0 - contrast),
                _ => {
                    let own = if from == to { colour } else { 0.0 };
                    by * contrast * gain[from] * (own + (1.0 - colour) * luma[from])
                }
            })
        })
    }
}

/// How the widgets' text looks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    /// Font family (None: the one Windows uses).
    pub font: Option<String>,
    pub weight: Weight,
    pub capitals: bool,
    pub ink: Ink,
    /// Everything in large square pixels.
    pub blocky: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weight {
    Light,
    /// Titles heavier than the rest, and large numbers light.
    #[default]
    Mixed,
    Bold,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ink {
    #[default]
    White,
    Accent,
    /// Red, green and blue.
    Own([u8; 3]),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct City {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

/// Written only by the settings window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub cursor: bool,
    /// Monitor set -> monitor -> its place in the room, in millimetres.
    pub layouts: BTreeMap<String, BTreeMap<String, Rect>>,
    /// Monitor -> how it is turned.
    pub angles: BTreeMap<String, Angle>,
    pub wallpaper: Wallpaper,
    pub framing: Framing,
    /// Monitor -> how its wallpaper is adjusted.
    pub colors: BTreeMap<String, Look>,
    pub fps: u32,
    pub follow: Follow,
    /// How strongly: 1 is what a real window would do.
    pub depth: f64,
    /// The monitor the camera sits on (None: the primary one).
    pub camera_on: Option<String>,
    /// Folder of the head tracker (None: "wallpaper tracking" on the desktop).
    pub tracker: Option<PathBuf>,
    /// Shown widgets, and the monitor each is on (None: the primary one).
    pub widgets: BTreeMap<WidgetKind, Option<String>>,
    /// Where widgets were put, if not left in the column.
    pub places: BTreeMap<WidgetKind, Position>,
    pub style: Style,
    pub city: Option<City>,
    pub fahrenheit: bool,
    pub clock_24h: bool,
    /// Calendar address, encrypted for this Windows user.
    pub calendar: Option<String>,
    /// What the phone must know to report its battery (None: not set up).
    pub phone: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            cursor: true,
            layouts: BTreeMap::new(),
            angles: BTreeMap::new(),
            wallpaper: Wallpaper::Windows,
            framing: Framing::default(),
            colors: BTreeMap::new(),
            fps: 30,
            follow: Follow::Nothing,
            depth: 1.0,
            camera_on: None,
            tracker: None,
            widgets: WidgetKind::ALL.into_iter().map(|k| (k, None)).collect(),
            places: BTreeMap::new(),
            style: Style::default(),
            city: None,
            fahrenheit: true,
            clock_24h: false,
            calendar: None,
            phone: None,
        }
    }
}

/// Where a widget was put.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position {
    /// The monitor chosen for it at the time. Choosing another one resets the place.
    pub assigned: Option<String>,
    pub monitor: String,
    /// Top left corner, as a fraction of the monitor.
    pub x: f64,
    pub y: f64,
}

/// Where the background app listens for the phone.
pub const PHONE_PORT: u16 = 8377;

/// The last battery level the phone reported.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Phone {
    pub level: u8,
    /// When, in seconds since 1970.
    pub at: i64,
}

/// Written only by the background app.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// From when widgets were dragged on the desktop itself. Only read, until there are `Config::places`.
    pub positions: BTreeMap<WidgetKind, Position>,
    /// What the current stills were drawn from, so a restart doesn't draw them again.
    pub still_of: String,
    /// Kept, because the phone may not report again for hours after a restart.
    pub phone: Option<Phone>,
}

pub fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".deskspace")
}

fn load<T: DeserializeOwned + Default>(file: &str) -> T {
    let path = dir().join(file);
    let Ok(text) = fs::read_to_string(&path) else { return T::default() };
    serde_json::from_str(&text).unwrap_or_else(|_| {
        // Keep an unreadable file instead of overwriting it with defaults.
        let _ = fs::rename(&path, path.with_extension("broken.json"));
        T::default()
    })
}

fn save<T: Serialize>(file: &str, value: &T) -> io::Result<()> {
    let path = dir().join(file);
    fs::create_dir_all(dir())?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
    fs::rename(tmp, path)
}

impl Config {
    pub fn load() -> Self {
        let mut c: Self = load("config.json");
        if c.places.is_empty() {
            c.places = State::load().positions;
            // It was a small box then, and is much wider now.
            c.places.remove(&WidgetKind::Visualizer);
        }
        c
    }
    pub fn save(&self) -> io::Result<()> {
        save("config.json", self)
    }
    pub fn tracker_folder(&self) -> PathBuf {
        let home = || PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default());
        self.tracker.clone().unwrap_or_else(|| home().join("Desktop").join("wallpaper tracking"))
    }
}

impl State {
    pub fn load() -> Self {
        load("state.json")
    }
    pub fn save(&self) -> io::Result<()> {
        save("state.json", self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_change_only_what_they_say() {
        let see = |l: Look, c: [f32; 3]| l.matrix().map(|r| r[0] * c[0] + r[1] * c[1] + r[2] * c[2] + r[3]);
        let near = |a: [f32; 3], b: [f32; 3]| assert!((0..3).all(|i| (a[i] - b[i]).abs() < 1e-5), "{a:?} {b:?}");
        let (teal, none) = ([0.1, 0.6, 0.5], Look::default());
        near(see(none, teal), teal);
        near(see(Look { brightness: 1.0, ..none }, teal), teal.map(|c| c * 1.5));
        near(see(Look { contrast: -1.0, ..none }, [0.0, 0.5, 1.0]), [0.25, 0.5, 0.75]);
        let grey = see(Look { saturation: -1.0, ..none }, teal);
        near(grey, [grey[0]; 3]);
        let light = |c: [f32; 3]| c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
        let warm = see(Look { warmth: 1.0, tint: 1.0, ..none }, [0.5; 3]);
        assert!(warm[0] > warm[2] && warm[0] > warm[1] && (light(warm) - 0.5).abs() < 1e-5, "{warm:?}");
        // Each channel alone, even on a picture made grey.
        near(see(Look { red: 1.0, blue: -1.0, ..none }, teal), [0.15, 0.6, 0.25]);
        let l = Look { saturation: -1.0, green: -0.5, ..none };
        near(see(l, teal), [grey[0], grey[0] * 0.75, grey[0]]);
        // Pure black stays black, which is what an OLED panel is for.
        near(see(Look { brightness: 1.0, saturation: 0.5, warmth: 1.0, tint: -1.0, ..none }, [0.0; 3]), [0.0; 3]);
    }

    #[test]
    fn config_survives_a_round_trip_and_missing_fields() {
        let mut c = Config { wallpaper: Wallpaper::Video { path: "C:/a.mp4".into() }, ..Default::default() };
        c.layouts.entry("set".into()).or_default().insert("m".into(), Rect { x: 1.0, y: 2.0, w: 3.0, h: 4.0 });
        let text = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), c);
        assert_eq!(serde_json::from_str::<Config>("{}").unwrap(), Config::default());
    }
}
