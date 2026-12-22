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
  Give a monitor its angles (turned, tilted back, leaning) and every wallpaper lines up as seen from about 60 cm in
  front of the middle of all screens.
- **Snap into place** (Screens and Widgets): what you drag lines up with the edges and middles around it, with a guide
  line. Widgets also keep the usual spacing. Turn it off on either page; the arrow keys never snap.
  They move what you clicked last by one pixel, or a screen by one millimeter, and ten with Shift.
- **Wallpaper**: plain black (widgets stay, unlike goodnight), a picture, a video, a built-in effect, or one of your downloaded Wallpaper Engine *video* and
  *scene* wallpapers. Scenes show their layers, animated pictures and the most used effects, but not particles,
  text, sound, scripts, jointed "puppet" pictures or 3D models. *Web* wallpapers are not supported.
- **Built-in effects**: Aurora, Starfield, Rain, Room, Waves, Nebula, Fireflies, Snow, Lava, Sunset grid, Blocks and
  Silk, each with its own speed, amount and, if you like, three colors.
- **Take turns**: a new wallpaper every so many minutes from a list you make, in order or shuffled. "Next wallpaper"
  in the tray menu skips ahead.
- **Themes**: a whole look at once (wallpaper, text style, clock and sound line). Save your own or start from a
  ready-made one. Your own also keep which widgets you have, where they are and how they show things; ready-made
  ones leave your widgets alone. Either can leave your fonts alone too.
- **Depth follows** the mouse or your head, so the screens look like windows. The Room effect is a real 3D space;
  scenes use their own layers; a picture gets depth from a depth map beside it (`photo.jpg` and
  `photo.depth.png`, white is near). Head tracking runs the `wallpaper tracking` project on the desktop, and the
  camera is on only while the wallpaper can be seen.
- **Colors**: brightness, contrast, saturation, warmth, tint, red, green and blue of each monitor's part of the
  wallpaper. Nothing else on the screen changes, and neither does Windows' own wallpaper.
- **Widgets** stay where they are on the desktop. Arrange them on the picture of each screen in the settings, or press
  Unlock there to drag them on the desktop itself, until you press Done or close the settings. Ctrl or Shift-click
  picks several on one screen to drag together; a plain click lets them go. To show a widget on several screens, copy
  it on the settings picture (Ctrl+C), choose another screen and paste (Ctrl+V); Delete takes the copy away.
- **Battery, lock screen, maximized app**: the animation stops. With nothing to show, the video player exits.
- **AI usage** shows the 5-hour and weekly limits of your Claude, Gemini and ChatGPT plans; pick which.
  Every 10 minutes (40 on battery) it asks Claude Code, the Antigravity CLI (`agy usage`) or Codex, which must be installed
  and signed in. Asking uses none of the plans.
- **iPhone battery** shows the level your iPhone last sent, and how long ago. Press **Set it up** under Widgets to get
  an address, then on the iPhone make an automation in Shortcuts: *Charger* or *Battery Level*, *Run Immediately*,
  with the actions *Get Battery Level* and *Get Contents of URL* (the address, then the Battery Level variable).
  The phone must be able to reach the PC: on campus or guest Wi-Fi, use Tailscale on both.
- **More widgets**: clock (digital, stacked, hands or in words, with seconds if you like, small or as large as the
  rest), date, weather with a
  forecast, now playing, Google Calendar, month, note with check boxes, countdown, world clocks, and how much of
  the month and the year is done.
- **Account** (General): sign in with Google to save your settings and load them again, and to let the iPhone send its
  battery and health numbers from any network: scan the code there, sign in, and use the address it shows. The numbers
  and saved settings are kept by your own server ([cloud/](cloud/README.md)); the calendar address never leaves this PC.
- **Health** shows last night's sleep, today's steps, resting heart rate and HRV from Apple Health, sent by a
  Shortcut on the iPhone to the same address as the battery (see the widget's settings for the steps). Bevel has no
  API, so its own scores can't be shown.
- **Habit tracker**: this year's days as squares, as on GitHub, in the Windows accent color, fuller the more habits
  were done. Click a habit on the desktop to tick it for today, or a square first to tick an earlier day. Kept in
  `habits.md`, a table you can read.
- **Productivity dashboard**: under Widgets, *Set it up* lays out clock, date, month and year done, habits, note,
  month and calendar on the screen picked there. *Put back how it was* undoes it while the settings stay open.
- **Audio visualizer** is a line, ribbons, bars, dots or a wave that moves with whatever the PC is playing,
  bass in the middle. It stops when it's quiet, covered by a maximized app, on battery or in goodnight.
- **System vitals** shows processor, graphics, memory, disk, network and battery, whichever you choose, with
  temperatures where the PC reports them. It needs no admin rights, and leaves a sleeping graphics chip asleep.
- **Styles**: ready-made ones, from blocky pixels to handwriting, or your own: any installed font (the list shows
  each in its own letters) and another for the clock, weight, color, italics, spacing, shadow or glow,
  card and border, and a finish: liquid glass (clear inside, light on its edges) or high contrast (solid,
  with an outline). Under Widgets, each widget can differ from the rest in any of these, and its
  text goes to the side of the screen it is on, or the way you choose. The visualizer and the bars take your Windows accent color, the
  wallpaper's own color or one you pick, lightened if it is too dark to see.
- **Lighting** of a HyperX Alloy Origins keyboard and a wired Glorious Model O: still, breathing, all colors or a
  rainbow, in your accent color, the wallpaper's or one you pick, and off during goodnight. Off until you turn it on.
  The keyboard gets its colors 20 times a second, as it forgets them otherwise. The mouse keeps them in its own memory,
  which is only written to when something changed; `mouse-before.bin` beside the settings is what was in it at first.
  How both are spoken to is known thanks to the [OpenRGB](https://openrgb.org) project.
- **Goodnight by itself**: set its hours under General. A change by hand holds until the next of those times.

In the settings window, changes apply as soon as you let go. Ctrl and + or - makes everything larger or smaller.

Settings are in `%USERPROFILE%\.deskspace`. "Use Windows' own" puts back the wallpaper from before DeskSpace.

## Memory, measured on one 2560x1600 screen

| | Private RAM | CPU (one core) |
|---|---|---|
| Widgets, still wallpaper | 13 MB | under 1% |
| plus the visualizer, while sound plays | +1 MB | +6% |
| plus an effect | +39 MB | +2-3% |
| plus the Room effect, following your head | +39 MB | +2% |
| plus a Wallpaper Engine scene | +130-170 MB | +1-5% |
| plus the head tracker (a separate Python program) | about 830 MB reserved, 125 MB in use | +11% |
| plus a 4K 30 fps video | +124-134 MB, and 240 MB of shared GPU memory | +5-12% |
| Settings window, while open | +80-110 MB | |
| In goodnight | 6 MB in all | 0% |

On three screens an effect adds about 127 MB (Room and Sunset grid 197 MB) and 2-9% of one core.

## Building

`cargo build --release`, and `cargo test` for the checks. How it works and why: [docs/DESIGN.md](docs/DESIGN.md).

## Known limits

- The cursor can't be corrected over windows running as administrator.
- Goodnight covers the desktop, not open windows or the taskbar.

## License

[MIT](LICENSE). Signing in works only for accounts the server in `account.rs` allows; to use your own, set up
[cloud/](cloud/README.md) and put its address there.
