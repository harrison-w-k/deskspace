//! Finds the Wallpaper Engine videos and scenes that Steam has downloaded.

use deskspace_core::{Wallpaper, package::Package};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{Foundation::ERROR_SUCCESS, System::Registry::*},
    core::w,
};

/// Wallpaper Engine's number on Steam.
const WORKSHOP: &str = r"steamapps\workshop\content\431960";

fn steam() -> Option<PathBuf> {
    let mut buf = [0u16; 520];
    let mut len = size_of_val(&buf) as u32;
    let found = unsafe {
        let to = Some(buf.as_mut_ptr().cast());
        let key = w!(r"Software\Valve\Steam");
        RegGetValueW(HKEY_CURRENT_USER, key, w!("SteamPath"), RRF_RT_REG_SZ, None, to, Some(&mut len))
    };
    let text = String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]);
    (found == ERROR_SUCCESS && !text.is_empty()).then(|| text.into())
}

/// The folders in Steam's list of where games are installed: lines like `"path"  "E:\\SteamLibrary"`.
fn libraries(list: &str) -> Vec<PathBuf> {
    let path = |line: &str| Some(line.trim().strip_prefix("\"path\"")?.trim().trim_matches('"').replace(r"\\", r"\").into());
    list.lines().filter_map(path).collect()
}

pub struct Found {
    pub title: String,
    pub wallpaper: Wallpaper,
    /// The picture its maker gave it.
    pub preview: Option<PathBuf>,
}

fn read(folder: &Path) -> Option<Found> {
    let text = fs::read_to_string(folder.join("project.json")).ok()?;
    let project: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let wallpaper = match project["type"].as_str()?.to_lowercase().as_str() {
        "video" => {
            // The name comes from a stranger: only a file directly in this folder will do.
            let file = Path::new(project["file"].as_str()?).file_name()?;
            let path = folder.join(file);
            path.exists().then_some(Wallpaper::Video { path })?
        }
        "scene" => {
            let file = |name| Some(folder.join(name)).filter(|p| p.exists());
            let path = file("scene.pkg").or_else(|| file("gifscene.pkg"))?;
            // 3D ones have no flat size.
            let flat = !Package::open(&path).ok()?.scene()?["general"]["orthogonalprojection"].is_null();
            flat.then_some(Wallpaper::Scene { path })?
        }
        _ => return None,
    };
    // The window's font has no Chinese, Japanese or emoji.
    let title: String = project["title"].as_str().unwrap_or_default().chars().filter(|c| *c < '\u{250}').collect();
    let title = title.trim();
    let id = folder.file_name()?.to_string_lossy();
    let readable = title.chars().filter(|c| c.is_alphabetic()).count() > 2;
    let title = if readable { title.to_string() } else { format!("Workshop {id}") };
    let preview = project["preview"].as_str().and_then(|p| Path::new(p).file_name()).map(|p| folder.join(p));
    Some(Found { title, wallpaper, preview })
}

/// In alphabetical order.
pub fn installed() -> Vec<Found> {
    let Some(steam) = steam() else { return vec![] };
    let list = fs::read_to_string(steam.join(r"steamapps\libraryfolders.vdf")).unwrap_or_default();
    let mut folders = libraries(&list);
    folders.push(steam);
    let mut all: Vec<_> = folders
        .iter()
        .filter_map(|f| fs::read_dir(f.join(WORKSHOP)).ok())
        .flat_map(|entries| entries.flatten().filter_map(|e| read(&e.path())))
        .collect();
    all.sort_by_key(|f| f.title.to_lowercase());
    // Steam's own folder is usually in the list too, spelled another way.
    all.dedup_by_key(|f| f.title.clone());
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_steams_folder_list() {
        let list = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"E:\\\\Steam Library\"\n\t\t\"label\"\t\t\"\"\n";
        assert_eq!(libraries(list), [PathBuf::from(r"E:\Steam Library")]);
    }
}
