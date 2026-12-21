use crate::{
    layout::{Angle, Framing, Rect},
    light::Lighting,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::PathBuf,
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Wallpaper {
    /// Leave Windows' own wallpaper alone.
    #[default]
    Windows,
    Image { path: PathBuf },
    /// Pure black, with the widgets still on. Goodnight hides those too.
    Black,
    Video { path: PathBuf },
    Effect { name: String },
    /// A Wallpaper Engine scene: its `scene.pkg`.
    Scene { path: PathBuf },
}

/// Built-in effects, in the order the shader numbers them.
pub const EFFECTS: [&str; 12] = [
    "Aurora", "Starfield", "Rain", "Room", "Waves", "Nebula", "Fireflies", "Snow", "Lava", "Sunset grid", "Blocks", "Silk",
];

/// How a built-in effect is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectLook {
    /// 0 stands still, 1 is as designed, up to 3.
    pub speed: f32,
    /// How much there is of it, 0 to 1. 0.5 is as designed.
    pub amount: f32,
    /// Dark, middle and bright (None: the effect's own colours).
    pub colors: Option<[[u8; 3]; 3]>,
}

impl Default for EffectLook {
    fn default() -> Self {
        Self { speed: 1.0, amount: 0.5, colors: None }
    }
}

/// Wallpapers that take turns.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rotation {
    pub on: bool,
    pub wallpapers: Vec<Wallpaper>,
    pub minutes: u32,
    pub shuffle: bool,
}

impl Default for Rotation {
    fn default() -> Self {
        Self { on: false, wallpapers: vec![], minutes: 30, shuffle: false }
    }
}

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
    /// The plan limits of `Config::ai`. Saved under the name it had when it showed only Claude's.
    #[serde(rename = "claude")]
    Ai,
    Vitals,
    Phone,
    /// Sleep, steps and heart from Apple Health, sent by the iPhone.
    Health,
    Calendar,
    Month,
    Note,
    Countdown,
    World,
    /// How much of the month and the year is left.
    Progress,
    Habits,
    Goodnight,
}

impl WidgetKind {
    pub const ALL: [WidgetKind; 17] = [
        Self::Clock,
        Self::Date,
        Self::Media,
        Self::Visualizer,
        Self::Weather,
        Self::Ai,
        Self::Vitals,
        Self::Phone,
        Self::Health,
        Self::Calendar,
        Self::Month,
        Self::Note,
        Self::Countdown,
        Self::World,
        Self::Progress,
        Self::Habits,
        Self::Goodnight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Clock => "Clock",
            Self::Date => "Date",
            Self::Media => "Now playing",
            Self::Visualizer => "Audio visualizer",
            Self::Weather => "Weather",
            Self::Ai => "AI usage",
            Self::Vitals => "System vitals",
            Self::Phone => "iPhone battery",
            Self::Health => "Health",
            Self::Calendar => "Google Calendar",
            Self::Month => "Month",
            Self::Note => "Note",
            Self::Countdown => "Countdown",
            Self::World => "World clocks",
            Self::Progress => "Month and year done",
            Self::Habits => "Habit tracker",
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    /// Font family (None: the one Windows uses).
    pub font: Option<String>,
    /// Font family of the clock and other large numbers (None: the same).
    pub digits: Option<String>,
    pub italic: bool,
    /// Between letters, as a part of their size, -0.05 to 0.3.
    pub spacing: f32,
    pub weight: Weight,
    pub capitals: bool,
    pub ink: Ink,
    /// Everything in large square pixels.
    pub blocky: bool,
    pub finish: Finish,
    /// How see-through liquid glass is inside, 0 to 1.
    pub clear: f32,
    /// Thickness of the high contrast outline, 1 to 5.
    pub outline: f32,
    /// Bars, the sound line and other highlights.
    pub tone: Tone,
    pub card: Card,
    /// How solid the card is, 0 to 1.
    pub card_alpha: f32,
    /// Corner radius of cards, at 100% scaling.
    pub corners: f32,
    /// Strength of the shadow that keeps text readable, 0 to 1.
    pub shadow: f32,
    /// The shadow shines in the highlight colour instead.
    pub glow: bool,
    /// Thickness of a line around the widget, with or without a card, 0 to 8.
    pub border: f32,
    pub border_ink: Edge,
    /// How solid that line is, 0 to 1.
    pub border_alpha: f32,
    /// Of whole widgets, 0.2 to 1.
    pub opacity: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            font: None,
            digits: None,
            italic: false,
            spacing: 0.0,
            weight: Weight::Mixed,
            capitals: false,
            ink: Ink::White,
            blocky: false,
            finish: Finish::Plain,
            clear: 0.7,
            outline: 2.0,
            tone: Tone::Windows,
            card: Card::None,
            card_alpha: 0.35,
            corners: 14.0,
            shadow: 0.5,
            glow: false,
            border: 0.0,
            border_ink: Edge::Text,
            border_alpha: 0.8,
            opacity: 1.0,
        }
    }
}

impl Style {
    fn parts(&self) -> Parts {
        match serde_json::to_value(self) {
            Ok(serde_json::Value::Object(parts)) => parts,
            _ => Parts::new(),
        }
    }
}

/// Some parts of a `Style`, as they are written in the file.
pub type Parts = serde_json::Map<String, serde_json::Value>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    /// Names at the left, and what belongs to them at the right.
    #[default]
    Left,
    Center,
    Right,
}

/// What the text and bars are made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Finish {
    #[default]
    Plain,
    /// See-through inside, with light on the edges.
    Glass,
    /// Solid, with an outline in the opposite brightness.
    Contrast,
}

/// The colour of a border.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    /// The same as the text.
    #[default]
    Text,
    Accent,
    Own([u8; 3]),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    /// The accent colour of Windows.
    #[default]
    Windows,
    /// The most striking colour of the wallpaper.
    Wallpaper,
    Own([u8; 3]),
}

/// What is behind a widget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Card {
    #[default]
    None,
    Dark,
    Light,
    /// In the highlight colour.
    Tinted,
    Outline,
    Own([u8; 3]),
}

/// The audio visualizer.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub shape: Shape,
    /// Part of the screen's width, 0.15 to 1.
    pub width: f32,
    /// At 100% scaling, 60 to 300.
    pub height: f32,
    /// 0 is smooth waves, 1 is nervous.
    pub jitter: f32,
    /// Of the line, or of each bar, 1 to 8.
    pub thickness: f32,
    pub glow: bool,
}

impl Default for Sound {
    fn default() -> Self {
        Self { shape: Shape::Line, width: 0.6, height: 140.0, jitter: 0.6, thickness: 2.5, glow: false }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    #[default]
    Line,
    /// Several lines, one behind the other.
    Ribbons,
    Bars,
    Dots,
    /// Filled from the middle out.
    Wave,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Face {
    #[default]
    Digital,
    /// Hours above minutes, very large.
    Stacked,
    /// With hands.
    Analog,
    /// "Twenty past four".
    Words,
}

pub type Copies = BTreeMap<WidgetKind, BTreeMap<String, [f64; 2]>>;

/// Whose plan limits the AI usage widget shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ai {
    Claude,
    Gemini,
    Chatgpt,
}

impl Ai {
    pub const ALL: [Ai; 3] = [Self::Claude, Self::Gemini, Self::Chatgpt];

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Gemini => "Gemini",
            Self::Chatgpt => "ChatGPT",
        }
    }
}

/// ChatGPT is there to be chosen; themes saved before there was a choice get these too.
fn default_ai() -> BTreeSet<Ai> {
    [Ai::Claude, Ai::Gemini].into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vital {
    Processor,
    Graphics,
    Memory,
    Disk,
    Network,
    Battery,
}

impl Vital {
    pub const ALL: [Vital; 6] =
        [Self::Processor, Self::Graphics, Self::Memory, Self::Disk, Self::Network, Self::Battery];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Countdown {
    pub name: String,
    /// "2027-01-31".
    pub date: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldClock {
    pub name: String,
    /// "Asia/Seoul".
    pub zone: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Habit {
    /// When it was made, so a renamed one keeps its days and a new one never gets an old one's.
    pub id: i64,
    pub name: String,
}

/// Habit -> the days it was done, as "2026-12-20". Written only by the background app, when one is ticked.
pub type Done = BTreeMap<i64, BTreeSet<String>>;

const HABITS: &str = "habits.md";

/// From habits.md, or else the habits.json kept before it.
pub fn load_done() -> Done {
    match fs::read_to_string(dir().join(HABITS)) {
        Ok(text) => read_done(&text),
        Err(_) => load("habits.json"),
    }
}

pub fn save_done(done: &Done, habits: &[Habit]) -> io::Result<()> {
    fs::create_dir_all(dir())?;
    let path = dir().join(HABITS);
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, write_done(done, habits))?;
    fs::rename(tmp, path)
}

/// A table with a row for each day and a column for each habit, newest day first. The comment says which habit each
/// column is, so a renamed one keeps its days.
fn write_done(done: &Done, habits: &[Habit]) -> String {
    let gone = done.keys().filter(|id| !habits.iter().any(|h| h.id == **id)).map(|&id| (id, format!("Habit {id}")));
    let columns: Vec<(i64, String)> = habits.iter().map(|h| (h.id, h.name.replace('|', "/"))).chain(gone).collect();
    let ids: Vec<String> = columns.iter().map(|c| c.0.to_string()).collect();
    let mut text = format!("# Habits\n\n<!-- DeskSpace habit ids: {} -->\n\n", ids.join(", "));
    text += &format!("| Day |{}\n|---|{}\n", columns.iter().map(|c| format!(" {} |", c.1)).collect::<String>(), "---|".repeat(columns.len()));
    let days: BTreeSet<&String> = done.values().flatten().collect();
    for day in days.into_iter().rev() {
        let marks: String = columns.iter().map(|c| if done.get(&c.0).is_some_and(|d| d.contains(day)) { " x |" } else { "   |" }).collect();
        text += &format!("| {day} |{marks}\n");
    }
    text
}

fn read_done(text: &str) -> Done {
    let ids: Vec<i64> = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("<!-- DeskSpace habit ids:")?.strip_suffix("-->").map(str::to_string))
        .map(|l| l.split(',').filter_map(|id| id.trim().parse().ok()).collect())
        .unwrap_or_default();
    let mut done = Done::new();
    for line in text.lines().filter(|l| l.trim_start().starts_with("| ") && l.contains('-')) {
        let cells: Vec<&str> = line.trim().trim_matches('|').split('|').map(str::trim).collect();
        let Some((day, marks)) = cells.split_first().filter(|(d, _)| d.len() == 10 && d.as_bytes()[4] == b'-') else { continue };
        for (id, mark) in ids.iter().zip(marks) {
            if !mark.is_empty() {
                done.entry(*id).or_default().insert(day.to_string());
            }
        }
    }
    done
}

/// A whole look, kept under a name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub style: Style,
    pub looks: BTreeMap<WidgetKind, Parts>,
    pub sound: Sound,
    pub face: Face,
    /// None leaves the wallpaper alone.
    pub wallpaper: Option<Wallpaper>,
    pub effects: BTreeMap<String, EffectLook>,
    /// None (the ready-made ones) leaves the widgets alone.
    pub layout: Option<Layout>,
}

/// Which widgets there are, where, and how they show things. Not what is in them: notes, habits, places.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub widgets: BTreeMap<WidgetKind, Option<String>>,
    pub places: BTreeMap<WidgetKind, Position>,
    pub copies: Copies,
    pub sizes: BTreeMap<WidgetKind, f32>,
    pub aligns: BTreeMap<WidgetKind, Align>,
    pub clock_seconds: bool,
    pub big_seconds: bool,
    pub clock_24h: bool,
    pub forecast: bool,
    pub fahrenheit: bool,
    pub vitals: BTreeSet<Vital>,
    #[serde(default = "default_ai")]
    pub ai: BTreeSet<Ai>,
}

impl Config {
    pub fn layout(&self) -> Layout {
        Layout {
            widgets: self.widgets.clone(),
            places: self.places.clone(),
            copies: self.copies.clone(),
            sizes: self.sizes.clone(),
            aligns: self.aligns.clone(),
            clock_seconds: self.clock_seconds,
            big_seconds: self.big_seconds,
            clock_24h: self.clock_24h,
            forecast: self.forecast,
            fahrenheit: self.fahrenheit,
            vitals: self.vitals.clone(),
            ai: self.ai.clone(),
        }
    }

    pub fn set_layout(&mut self, l: &Layout) {
        let l = l.clone();
        (self.widgets, self.places, self.sizes, self.aligns, self.vitals) = (l.widgets, l.places, l.sizes, l.aligns, l.vitals);
        self.ai = l.ai;
        self.copies = l.copies;
        (self.clock_seconds, self.big_seconds, self.clock_24h, self.forecast, self.fahrenheit) =
            (l.clock_seconds, l.big_seconds, l.clock_24h, l.forecast, l.fahrenheit);
    }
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
    /// Widgets and screens line up with what is near while they are dragged in the settings.
    pub snap: bool,
    /// Widgets stay above other windows, so they show over a video. They take clicks there too.
    pub in_front: bool,
    /// Monitor set -> monitor -> its place in the room, in millimetres.
    pub layouts: BTreeMap<String, BTreeMap<String, Rect>>,
    /// Monitor -> how it is turned.
    pub angles: BTreeMap<String, Angle>,
    pub wallpaper: Wallpaper,
    pub framing: Framing,
    /// Monitor -> how its wallpaper is adjusted.
    pub colors: BTreeMap<String, Look>,
    pub fps: u32,
    /// Effect -> how it is drawn.
    pub effects: BTreeMap<String, EffectLook>,
    /// When on, its wallpapers take turns instead of `wallpaper`.
    pub rotation: Rotation,
    /// From and to, in minutes after midnight, for goodnight to turn on and off by itself.
    pub goodnight_hours: Option<(u16, u16)>,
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
    /// The same widget shown on other screens too: screen -> where, from 0 to 1 across and down.
    pub copies: Copies,
    /// Widget -> how large, 0.5 to 2.5 (missing: 1).
    pub sizes: BTreeMap<WidgetKind, f32>,
    /// Widget -> which way its text goes (missing: by its place, see `place::align`).
    pub aligns: BTreeMap<WidgetKind, Align>,
    pub style: Style,
    /// Widget -> what is different about it. Everything else is as in `style`.
    pub looks: BTreeMap<WidgetKind, Parts>,
    /// Of the keyboard and the mouse.
    pub lighting: Lighting,
    /// Themes change everything but the fonts.
    pub keep_fonts: bool,
    pub sound: Sound,
    pub face: Face,
    pub clock_seconds: bool,
    /// Seconds as large as the hours and minutes, on the digital face.
    pub big_seconds: bool,
    /// Show the next days under the weather.
    pub forecast: bool,
    /// Rows of the system widget.
    pub vitals: BTreeSet<Vital>,
    /// Plans in the AI usage widget.
    pub ai: BTreeSet<Ai>,
    pub note: String,
    pub countdown: Option<Countdown>,
    pub world: Vec<WorldClock>,
    pub habits: Vec<Habit>,
    /// Looks saved by name.
    pub themes: BTreeMap<String, Theme>,
    pub city: Option<City>,
    pub fahrenheit: bool,
    pub clock_24h: bool,
    /// Calendar address, encrypted for this Windows user.
    pub calendar: Option<String>,
    /// What the phone must know to report its battery (None: not set up).
    pub phone: Option<String>,
}

/// Shown until something else is chosen.
const FIRST: [WidgetKind; 7] = [
    WidgetKind::Clock,
    WidgetKind::Date,
    WidgetKind::Media,
    WidgetKind::Visualizer,
    WidgetKind::Weather,
    WidgetKind::Vitals,
    WidgetKind::Goodnight,
];

impl Default for Config {
    fn default() -> Self {
        Self {
            cursor: true,
            snap: true,
            in_front: false,
            layouts: BTreeMap::new(),
            angles: BTreeMap::new(),
            wallpaper: Wallpaper::Windows,
            framing: Framing::default(),
            colors: BTreeMap::new(),
            fps: 30,
            effects: BTreeMap::new(),
            rotation: Rotation::default(),
            goodnight_hours: None,
            follow: Follow::Nothing,
            depth: 1.0,
            camera_on: None,
            tracker: None,
            widgets: FIRST.into_iter().map(|k| (k, None)).collect(),
            places: BTreeMap::new(),
            copies: BTreeMap::new(),
            sizes: BTreeMap::new(),
            aligns: BTreeMap::new(),
            style: Style::default(),
            looks: BTreeMap::new(),
            lighting: Lighting::default(),
            keep_fonts: false,
            sound: Sound::default(),
            face: Face::Digital,
            clock_seconds: false,
            big_seconds: false,
            forecast: false,
            vitals: [Vital::Processor, Vital::Graphics, Vital::Memory].into(),
            ai: default_ai(),
            note: String::new(),
            countdown: None,
            world: vec![],
            habits: vec![],
            themes: BTreeMap::new(),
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

/// The last numbers from Apple Health the phone sent. Each is missing if the phone left it out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Health {
    /// Hours asleep last night.
    pub sleep: Option<f32>,
    pub steps: Option<u32>,
    /// Resting heart rate, beats a minute.
    pub rest: Option<u32>,
    /// Heart rate variability, milliseconds.
    pub hrv: Option<u32>,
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
    pub health: Option<Health>,
    /// The wallpaper whose turn it is.
    pub turn: Option<Wallpaper>,
    /// Since when, in seconds since 1970.
    pub turned: i64,
    /// Kept, so a restart in the night doesn't light up the room.
    pub goodnight: bool,
    /// The last turning point of `Config::goodnight_hours` that was acted on, in local seconds since 1970.
    /// Kept, so that a change made by hand since then holds through a restart.
    pub goodnight_turn: Option<i64>,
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
        // Edited by hand or by a later version, so nothing here is trusted to be in range.
        c.sizes.values_mut().for_each(|s| *s = if s.is_finite() { s.clamp(0.5, 2.5) } else { 1.0 });
        let s = &mut c.sound;
        (s.width, s.height) = (s.width.clamp(0.15, 1.0), s.height.clamp(60.0, 300.0));
        (s.jitter, s.thickness) = (s.jitter.clamp(0.0, 1.0), s.thickness.clamp(1.0, 8.0));
        c
    }

    /// How a widget looks.
    pub fn look(&self, kind: WidgetKind) -> Style {
        let Some(own) = self.looks.get(&kind) else { return self.style.clone() };
        let mut parts = self.style.parts();
        parts.extend(own.clone());
        serde_json::from_value(parts.into()).unwrap_or_else(|_| self.style.clone())
    }

    /// Gives a widget a look, of which only what differs from the others is kept.
    pub fn set_look(&mut self, kind: WidgetKind, look: &Style) {
        let usual = self.style.parts();
        let own: Parts = look.parts().into_iter().filter(|(name, value)| usual.get(name) != Some(value)).collect();
        if own.is_empty() {
            self.looks.remove(&kind);
        } else {
            self.looks.insert(kind, own);
        }
    }

    /// The wallpaper to show now: the one whose turn it is, or the chosen one.
    pub fn showing<'a>(&'a self, state: &'a State) -> &'a Wallpaper {
        let turns = &self.rotation;
        if !turns.on || turns.wallpapers.is_empty() {
            return &self.wallpaper;
        }
        state.turn.as_ref().filter(|w| turns.wallpapers.contains(w)).unwrap_or(&turns.wallpapers[0])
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
    fn habits_go_to_markdown_and_back() {
        let habit = |id, name: &str| Habit { id, name: name.into() };
        let mut done = Done::new();
        done.entry(1).or_default().extend(["2026-12-19".to_string(), "2026-12-20".into()]);
        done.entry(7).or_default().insert("2026-12-20".into());
        done.entry(9).or_default().insert("2026-11-02".into());
        let text = write_done(&done, &[habit(7, "Read | write"), habit(1, "Run")]);
        assert!(text.contains("| Day | Read / write | Run | Habit 9 |"), "{text}");
        assert!(text.find("2026-12-20").unwrap() < text.find("2026-11-02").unwrap());
        assert_eq!(read_done(&text), done);
    }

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
    fn a_widget_follows_the_others_except_where_it_differs() {
        let mut c = Config::default();
        let clock = WidgetKind::Clock;
        c.set_look(clock, &Style { italic: true, card: Card::Own([1, 2, 3]), shadow: 0.35, ..Default::default() });
        assert_eq!(c.looks[&clock].len(), 3);
        let text = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), c);
        c.style.font = Some("Georgia".into());
        let look = c.look(clock);
        assert_eq!((look.italic, look.shadow, look.font.as_deref()), (true, 0.35, Some("Georgia")));
        assert_eq!(c.look(WidgetKind::Date), c.style);
        // Nonsense written by hand is ignored.
        c.looks.get_mut(&clock).unwrap().insert("italic".into(), 7.into());
        assert_eq!(c.look(clock), c.style);
        c.set_look(clock, &c.style.clone());
        assert!(c.looks.is_empty());
    }

    #[test]
    fn config_survives_a_round_trip_and_missing_fields() {
        let mut c = Config { wallpaper: Wallpaper::Video { path: "C:/a.mp4".into() }, ..Default::default() };
        c.layouts.entry("set".into()).or_default().insert("m".into(), Rect { x: 1.0, y: 2.0, w: 3.0, h: 4.0 });
        let text = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), c);
        assert_eq!(serde_json::from_str::<Config>("{}").unwrap(), Config::default());
    }

    #[test]
    fn wallpapers_take_turns_only_while_that_is_on() {
        let effect = |n: &str| Wallpaper::Effect { name: n.into() };
        let mut c = Config { wallpaper: effect("Rain"), ..Default::default() };
        let mut state = State { turn: Some(effect("Snow")), ..Default::default() };
        assert_eq!(c.showing(&state), &effect("Rain"));
        c.rotation = Rotation { on: true, wallpapers: vec![effect("Lava"), effect("Snow")], ..Default::default() };
        assert_eq!(c.showing(&state), &effect("Snow"));
        state.turn = Some(effect("gone from the list"));
        assert_eq!(c.showing(&state), &effect("Lava"));
        c.rotation.wallpapers.clear();
        assert_eq!(c.showing(&state), &effect("Rain"));
    }
}
