use crate::layout::{Framing, Rect};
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
    Phone,
    Calendar,
    Goodnight,
}

impl WidgetKind {
    pub const ALL: [WidgetKind; 9] = [
        Self::Clock,
        Self::Date,
        Self::Media,
        Self::Visualizer,
        Self::Weather,
        Self::Claude,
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
            Self::Phone => "iPhone battery",
            Self::Calendar => "Google Calendar",
            Self::Goodnight => "Goodnight button",
        }
    }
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
    pub wallpaper: Wallpaper,
    pub framing: Framing,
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
            wallpaper: Wallpaper::Windows,
            framing: Framing::default(),
            fps: 30,
            follow: Follow::Nothing,
            depth: 1.0,
            camera_on: None,
            tracker: None,
            widgets: WidgetKind::ALL.into_iter().map(|k| (k, None)).collect(),
            city: None,
            fahrenheit: true,
            clock_24h: false,
            calendar: None,
            phone: None,
        }
    }
}

/// Where a widget was dragged to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position {
    /// The monitor the settings window had it on at the time. Choosing another one there resets the place.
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
        load("config.json")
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
    fn config_survives_a_round_trip_and_missing_fields() {
        let mut c = Config { wallpaper: Wallpaper::Video { path: "C:/a.mp4".into() }, ..Default::default() };
        c.layouts.entry("set".into()).or_default().insert("m".into(), Rect { x: 1.0, y: 2.0, w: 3.0, h: 4.0 });
        let text = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), c);
        assert_eq!(serde_json::from_str::<Config>("{}").unwrap(), Config::default());
    }
}
