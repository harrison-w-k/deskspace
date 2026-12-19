# DeskSpace

One small Windows app for three jobs: moving the cursor between monitors by where they really are,
wallpapers that span the monitors at true physical scale, and desktop widgets.

Run `target/release/deskspace.exe`. It lives in the tray; click its icon for the settings window.
Keep `deskspace.exe` and `deskspace-settings.exe` in the same folder.

Close LittleBigMouse and Wallpaper Engine while using it, or both will move the cursor and draw wallpapers.

| | |
|---|---|
| Ctrl+Alt+G | Goodnight: every screen pure black, until pressed again or the faint moon is clicked |
| Ctrl+Alt+Shift+M | Cursor alignment off and on |

- **Screens**: starts from LittleBigMouse's saved layout if it has one for the connected monitors.
- **Wallpaper**: a picture, a video, or a built-in effect. Wallpaper Engine's *video* wallpapers are ordinary
  files under `steamapps/workshop/content/431960`. Its *scene* and *web* wallpapers are not supported.
- **Battery, lock screen, maximized app**: the animation stops. With nothing to show, the video player exits.
- **Claude usage** shows your plan's 5-hour and weekly limits and when they reset. Every 10 minutes (40 on battery)
  it asks Claude Code, which must be installed and signed in. Asking uses none of the plan.
- **Audio visualizer** shows whatever the PC is playing. It stops when it's quiet, covered by a maximized app,
  on battery or in goodnight.

Settings are in `%USERPROFILE%\.deskspace`. "Use Windows' own" puts back the wallpaper from before DeskSpace.

## Memory, measured on one 2560x1600 screen

| | Private RAM | CPU (one core) |
|---|---|---|
| Widgets, still wallpaper | 13 MB | under 1% |
| plus the visualizer, while sound plays | +1 MB | +6% |
| plus an effect | +39 MB | +2-3% |
| plus a 4K 30 fps video | +124-134 MB, and 240 MB of shared GPU memory | +5-12% |
| Settings window, while open | +55 MB | |

## Building

`cargo build --release`, and `cargo test` for the checks. How it works and why: [docs/DESIGN.md](docs/DESIGN.md).

## Known limits

- The cursor can't be corrected over windows running as administrator.
- Goodnight covers the desktop, not open windows or the taskbar.
