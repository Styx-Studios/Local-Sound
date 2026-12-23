# Roadmap and status

Local Sound is a port of SoundCraft `v0.17.0`, first released as 0.1.0. This page
lists what the port left out on purpose (first), then what is planned next, then what the upstream
revision has and what it does not.

## Left out of the port

### 1. A translated interface

The interface is **English only**. The upstream revision this app was ported from has no
translation catalogs (later upstream revisions do): its text is raw English in the code. The
suite's rule is TSV catalogs (`i18n/locales/`) with no raw interface text. The catalogs are in
place and empty; wiring the interface's text through them, then Portuguese, Spanish and Japanese,
is the first item of work. Until then the About window, the menus and every panel read English.

### 2. Third-party plugins (VST3, CLAP, Audio Units)

Not hosted. The upstream hosts load plugin binaries made by other companies through their C
interfaces; that is third-party native code inside the app, which this suite does not ship. A
session keeps such inserts and instruments by their id (`clap:`, `vst3:`, `au:`), so nothing is lost
by opening and saving it here, and they are left out of the signal path: the plugin menus list only
the built-in plugins, the mixer commands refuse those ids, and a bounce or export says in its
result how many were left out (`unhosted_plugins`). Hosting them is a later round of its own.

### 3. Video with picture

The session keeps video sources and the video commands that only move clips (`video.online`,
`video.offset`, `video.list`), but nothing imports a movie or decodes a frame: there is no video
window, and a video track shows its clips' name and duration. A later round reuses the decoder the
Local Player has.

### 4. ASIO, and the web build

The ASIO audio backend (it downloads Steinberg's SDK) and the upstream browser build are not
ported. The suite is desktop only, pure Rust.

## Known gaps in what was ported

Found by the first independent test of the real app (mouse and keyboard), unless noted. Most come
from the upstream revision and were not changed by the port; none is verified against the upstream
binary.

- **Keyboard in menus:** the menu bar opens with the mouse only (no `Alt`+letter), the arrow keys do
  not navigate a menu, and `Esc` does not close a menu or most dialogs; a menu can open over a
  dialog.
- **Narrow windows:** at 1200 px wide or less the transport buttons are cut off or gone (whole from
  1300 px); at the minimum size (960×600) the Window menu is taller than the screen and its last
  items cannot be reached.
- **Keyboard:** the `Delete` key does not delete the selected clip (use Clear or `Ctrl+B`); menus
  cannot be opened from the keyboard (no `Alt`+letter, arrow keys do not navigate).
- **Open Recent:** the first attempt after launching the app does nothing; the second opens.
- **Small screens:** a saved window size is reused as is; only the default (1440×860) is chosen to
  fit a 1080p screen.
- **Names:** a track can be named with spaces only; a name of 200 characters shows a tooltip that
  covers the editor until the mouse moves; emoji cannot be typed into a name (pasting works).
- **MIDI editor:** its header is cut at the top; the piano keyboard stays black in the light theme.
- A black strip without text stays at the top of the window until the mouse moves.
- The title bar the app draws itself (GNOME on Wayland, where the desktop leaves the frame to the
  app) has text buttons (`-`, `[]`, `x`), not icons.
- The playhead line in the Edit window has little contrast on the dark theme.
- The names "Shuffle, Spot, Slip, Grid" (edit modes), "Memory Locations", "Beat Detective" and
  "Elastic Properties" come from the upstream project's vocabulary.
- The About window's Models tab credits the AI models that contributed to the upstream project,
  with their makers' names.
- **Control channel:** a request that got `timeout` (80 s) is not withdrawn, so the app may still run it
  later.
- The editor machinery for native plugin windows was removed with the hosts; what is left of it is
  the `PluginEditor` trait in the `dsp` crate, unused.
- Clicking a third-party insert still opens an empty parameter window for it.
- The other Local apps do not list this one in their updater's catalog until its repository exists.

## What the upstream revision has

At `v0.17.0` the upstream project describes its own parity against a professional reference in its
`docs/target-app-parity.md`. In round figures: multitrack audio and MIDI editing, the mixer, bounce
and import/export are complete; the score editor is partial (grand staff, MusicXML and SVG export,
without tuplets, articulations, lyrics or parts layout); notation editing depth is the main gap.

## Not planned

- A mobile app.
- An account, a cloud service or any telemetry.
- Sample libraries shipped with the app.
