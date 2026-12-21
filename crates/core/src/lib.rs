pub mod account;
pub mod config;
pub mod http;
pub mod layout;
pub mod lbm;
pub mod light;
pub mod monitor;
pub mod package;
pub mod place;
pub mod secret;
pub mod snap;
pub mod startup;

pub use config::{Config, State, Wallpaper, WidgetKind};
pub use layout::{Framing, Px, Rect};
pub use monitor::Monitor;

/// Window class of the background app's hidden window; the settings window looks it up to say "reload".
pub const MAIN_CLASS: &str = "DeskSpaceMain";
/// Posted to that window after config.json changes.
pub const WM_RELOAD: u32 = 0x8000 + 1;
/// Posted to it to let widgets be dragged on the desktop: wparam is the process that asks, for as long as it runs,
/// or 0 to end that.
pub const WM_ARRANGE: u32 = 0x8000 + 7;

/// The monitors now connected, each placed in millimetres: the saved layout, else Little Big Mouse's, else a guess.
pub fn placed_monitors(config: &Config) -> Vec<Monitor> {
    let mut mons = monitor::connected();
    let saved = config.layouts.get(&monitor::set_key(&mons)).cloned().or_else(|| lbm::layout_for(&mons));
    match saved {
        Some(saved) if mons.iter().all(|m| saved.contains_key(&m.key)) => {
            for m in &mut mons {
                m.mm = saved[&m.key];
            }
        }
        _ => layout::arrange(&mut mons),
    }
    for m in &mut mons {
        m.angle = config.angles.get(&m.key).copied().unwrap_or_default();
    }
    mons
}
