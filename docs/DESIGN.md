# DeskSpace design

One lean background app replacing Little Big Mouse, Wallpaper Engine (images, videos, effects)
and a widgets app. The point is RAM and CPU.

## Decisions
- Wallpapers: images, videos, built-in effects. Wallpaper Engine scenes, as far as `scene.rs` goes.
- One image or video spans all screens at true physical scale, gaps between screens included.
- A screen with a maximized app stops animating; the others keep going.
- On battery: always the most efficient mode.
- Goodnight: pure black wallpapers, for an OLED laptop panel that cannot be switched off.
  Its button sits on one chosen monitor.
- Widgets: clock, date, media, audio visualizer, weather, Claude plan limits, system vitals, iPhone battery,
  Google Calendar.
- Background app, with a popup window to work on it.
- Depth that follows the head or the mouse, and a 3D room.
- Phone widget: battery level. Later: more of scene files.

## Approaches considered
- **Rust + Win32 (picked):** as small as C++, safer, toolchain already installed.
- C++ + Win32: same footprint, more ways to crash a mouse hook.
- Tauri/Electron: a web engine alone costs more than the whole target.

## Shape
Two programs share `deskspace-core` (monitors, layout maths, config):
- `deskspace.exe`: the background app. No UI toolkit.
- `deskspace-settings.exe`: the popup. A separate process, so closing it frees all of its memory.

`config.json` is written only by the settings window, `state.json` only by the background app, so
neither can overwrite the other's changes. Both live in `%USERPROFILE%\.deskspace`.

### Cursor
A low-level mouse hook on its own thread, installed only with two or more monitors. Geometry is the
pure function `layout::cross`. Injected input passes through, so ShadowDesk's pointer is unaffected.
Monitor identity matches Little Big Mouse's, so its saved layouts are used until one is saved here.

### Wallpaper
- Stills are cropped per monitor, then handed to Windows as the normal wallpaper: no window, no GPU.
- Videos and effects set a still the same way, then play in windows behind the icons. One decoder
  feeds every monitor; each draws its own crop.
- When nothing should animate (battery, lock, display off, all covered, goodnight) the decoder and
  GPU device are released and the still shows.

### Angles and colours
`layout::glass` gives, for a point of a turned monitor, the point of the flat wall seen through it. Every pixel shader
looks there, and scenes move their corners by the inverse, so one function covers all kinds of wallpaper.
`layout::canvas` is the part of that wall all monitors show together. Cursor crossing ignores angles.

`Look::matrix` turns a monitor's colours into one matrix, applied in the same pass; only scenes need a second one,
since their layers blend with each other. A playing wallpaper takes on new colours without starting over.

### Depth
`view.rs` turns the mouse or the tracker's poses into an eye position in millimetres. Something `d` mm behind the
glass slides by `(home - eye) * d / (600 + d)`, which is nothing at home, so stills match the first moving frame.
The tracker is the user's own Python program, started in a job object so it and the camera die with the player.

### Wallpaper Engine scenes
- `package.rs` reads `scene.pkg` and `.tex`. The files come from strangers, so every length is checked.
- `scene.rs` draws each layer once. Effects only move the point looked at or change its colour, so one shader runs
  the whole chain, backwards for the point and forwards for the colour, with no pictures in between.
- Pictures are kept at the size they are shown. An unknown effect is skipped; a plain or see-through layer with one
  is left out, since it would be a white box.

### Effects

- `shaders/effects.hlsl` holds one function per effect, from a point of the wall in mm to a colour. `build.rs` compiles
  each into its own shader, in the order of `config::EFFECTS`, so only the one shown is loaded. Soft ones are drawn at
  half size; `gpu::FINE` lists those that need every pixel.
- `amount` 0.5 is as designed; three chosen colours replace the effect's own by brightness. The player adds up effect
  time itself, so a new speed never makes the picture jump. A hash of the shader file is part of `still_of`, so a
  better looking version redraws its still.

### Taking turns

- Only the main app picks the next wallpaper and writes `State.turn` and `State.turned`; the player and the still
  program read it through `Config::showing`. The minute timer looks whether the time is over, but not while locked,
  off, in goodnight, paused or with every screen covered. On battery only the still changes.

### Settings window

- One background thread makes every thumbnail, still and widget sample; a page's pictures are freed when another is
  opened. The letter texture is capped at 2048 px, which saves about 15 MB. Nothing redraws while idle except the
  Sound preview, at 20 fps and only with focus.
- `DESKSPACE_SHOT=<folder>` saves a PNG of every page from a window that is only ever visible off-screen;
  `DESKSPACE_SHOT_SIZE` and `DESKSPACE_SHOT_SCALE` change it.

### Widgets
Small layered windows at the bottom of the window stack, redrawn only when their content changes.
- They can't be moved on the desktop. `place::widgets` decides where they go for both programs, so the settings page
  shows what the desktop does.
- They have no background unless a card is chosen, so text and shapes carry a thin shadow to stay readable on bright wallpapers.
- Claude plan limits come from `claude -p /usage`, which answers without calling a model. DeskSpace never touches
  the login. The text is meant for people, so a later Claude Code may change it; `claude::parse` is the place to fix.
  The status line gets the same numbers as JSON, but only while a terminal session runs, and it is often taken.
- Widgets with no place of their own fill a column on the right, around those that were put there, then another beside it.
- `figure.rs` draws the visualizer straight into pixels, half of it, then mirrors it. Glow is drawn at a quarter of
  the size and enlarged, which looks the same at a third of the cost.
- Goodnight's hours act only at their turning points (`night_turn`), so a change by hand holds until the next one.
- The visualizer records the speakers' output (WASAPI loopback) only while the volume meter shows sound.
- Vitals come from performance counters (GPU engines, the ACPI thermal zone) and, for GPU temperature, from
  `D3DKMTQueryAdapterInfo`. A GPU that did nothing since the last look isn't asked, as that could wake it. The thermal
  zone is the processor's on the laptop this was made on; other PCs may report something else or nothing.
- The phone's battery comes in over plain HTTP on port 8377, open only while the widget is shown and set up. A random
  key in the address keeps others out. It isn't encrypted on shared Wi-Fi unless sent over Tailscale, and all it
  can do is set the number shown.
- Calendar takes a secret iCal address or ShadowDesk's Apps Script address, stored encrypted (DPAPI).

## Found while testing live

- After Win+D, Windows 11 draws the wallpaper over desktop widgets unless a window covers the space behind
  the icons. `desktop::anchor` is that window, fully see-through.
- Behind the icons only GPU-presented content shows, so goodnight's black sits above the icons instead.
- Desktop replacements such as rustyfiles keep a see-through window over the desktop that takes clicks.
  `desktop::lower` places widgets just above it, again after each window switch.
- Show Desktop sometimes minimizes windows and sometimes lifts the desktop above them, so the desktop is not
  always at the bottom of the window stack.
- `MF_LOW_LATENCY` saves 60 MB RAM and 75 MB GPU memory on 4K video. `frames_come_in_order` checks its one
  risk, frames out of order.
