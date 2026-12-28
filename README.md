<p align="center">
  <img src="assets/app-icon/hicolor/128x128/apps/com.localsound.app.png" width="96" height="96" alt="Local Sound icon">
</p>

<h1 align="center">Local Sound</h1>

<p align="center">
  A multitrack audio workstation for Windows and Linux: tracks, a mixer, built-in plugins, MIDI and a score.
  Rust only, no account, no plugin binaries from third parties.<br>
  <a href="https://github.com/Styx-Studios/Local-Sound/releases/latest">Download</a> ·
  <a href="ROADMAP.md">Roadmap and status</a> ·
  <a href="#where-it-comes-from">Where it comes from</a> ·
  <a href="#how-it-is-made">How it is made</a>
</p>

<!-- README-SHOT: the Edit window with the demo session (waveforms, MIDI tracks, transport); dark and light -->

Local Sound is a port of **SoundCraft**, an open-source digital audio workstation. It is not affiliated
with the SoundCraft contributors or with Avid; see [Where it comes from](#where-it-comes-from).

## What it does

- Audio and MIDI tracks with takes, playlists, fades, crossfades, elastic-style edits, clip groups.
- A mixer with inserts, sends, busses, automation, surround formats, meters and loudness.
- Built-in plugins only: EQ, dynamics, reverb, delay, modulation, samplers and synthesizers.
- MIDI: Standard MIDI Files in and out, a MIDI editor, event list, quantize and transpose.
- A score editor for the MIDI and instrument tracks, with MusicXML and SVG export.
- Bounce to WAV, AIFF or FLAC; import of MP3, MP2, FLAC, Ogg Vorbis, AAC, Apple Lossless, AIFF, CAF
  and Matroska audio, among others.
- Every command is reachable by keyboard, by a search window, and by an agent over MCP.

What it does **not** do in this version, and why, is the first section of the [roadmap](ROADMAP.md):
third-party plugins (VST3, CLAP, Audio Units), video tracks with picture, and a translated interface.

### Keyboard only and screen readers

`Tab` and `Shift+Tab` walk every control of each dialog, and `Space` or `Enter` activates the focused one; a test
walks them on every change, so a control that Tab cannot reach fails the build. Controls announce a name and a
role to screen readers through AccessKit (UI Automation on Windows, AT-SPI on Linux). We have not yet run the app
end to end with NVDA, Narrator or Orca: if something reads wrong or cannot be reached, please open an issue.

The exception is the main windows (Edit and Mix) and the tool windows: there `Tab` is the edit shortcut that
moves to the next clip boundary, as in Pro Tools, so it does not move the keyboard focus to the controls. Every
command is still reachable by its shortcut and by the command search. Drawing and moving clips, trimming, fades,
automation points and the other work on the timeline are done with a pointer, and the waveforms and the timeline
are painted and not announced item by item.

## Where your work lives

A session is a `.localsound` file (text, with the audio it uses beside it in an `Audio Files/`
folder), so your files are ordinary files you can back up or sync with any tool. Saving is atomic,
and a recovery copy is kept while you work, also of a take still being recorded. When Windows shuts down
or signs you out with the app open, the copy is brought up to date first, and the next start offers to
recover it. A session made by SoundCraft opens here with its audio
and MIDI once you rename it from `.scraft` to `.localsound`; its third-party plugin inserts are kept
in the file and stay silent.

## Download

Windows 10 version 1709 or later, or Windows 11, 64-bit: `.msi` installer or portable `.zip`. Linux (x86_64): `.AppImage`, `.deb`,
`.rpm`, Arch package or `.tar.gz`. All in
[Releases](https://github.com/Styx-Studios/Local-Sound/releases). macOS is not published.

No particular graphics card is needed. On Windows the window is drawn with DirectX 12, or with OpenGL where
the card has no DirectX 12 driver; without a card that either can use, the processor draws it, which is
slower. When nothing can draw the window, a message says so, and `graphics.log`, in the settings folder
(`%APPDATA%\Local Sound`), says what was tried.

Each release lists the SHA-256 of every file in `SHA256SUMS.txt`; the in-app updater checks the
download against it.

## Network and privacy

- Your audio and sessions never leave the folders you chose.
- The app looks for updates on GitHub when it starts (a short check; offline is fine; you can turn
  it off in Setup › Preferences) and when you choose Help › Check for Updates….
- No account, analytics or crash reporting.

The control channel, which lets an agent or a script drive the running app, exists only when the app
is started with `--control`. It listens on `127.0.0.1` only and asks every client for a token: a new
random one on each run, in a file in your own folder, unless you choose one. Whoever has the token can
read and write the files your account can. `localsound-cli mcp --connect` and `localsound-cli app` find
it by themselves: [docs/control-channel.md](docs/control-channel.md).

The app has no `unsafe` code (denied in the workspace lints) but for one call: each program takes the
control token out of its environment before any thread exists. Releases are built by GitHub Actions
from a tagged commit with locked dependencies checked by `cargo-deny`.

## Where it comes from

Local Sound is a port of [SoundCraft](https://github.com/storytold/soundcraft) at its `v0.17.0`
revision: the engine, the mixer, the interface and the command-line tool come from there, with the
names changed, the suite's shell (window frame, fonts, updater, installer) put around them, and
three features left out on purpose. Every difference from the upstream revision is listed in
[UPSTREAM-SYNC.md](UPSTREAM-SYNC.md).

## How the app is built

| Crate | Layer | Role |
|---|---|---|
| `time`, `midi` | 0 | timebases (samples, bars and beats, timecode), tempo and meter maps; Standard MIDI Files |
| `audio-io`, `dsp` | 1 | audio file formats, codecs and waveform peaks; the built-in plugins and meters |
| `model` | 2 | the session document |
| `mix` | 3 | the mix engine for playback and offline renders |
| `engine`, `playback` | 4 | the command registry, undo, editing, import and export; the audio device |
| `automation` | 5 | the MCP server and the control channel |
| `ui-egui` | 6 | the interface (the only crate that knows egui) |

Nothing below the interface depends on a UI toolkit; `cargo xtask layers` enforces it. The desktop
app (`apps/localsound`) and the command-line tool (`apps/localsound-cli`) sit on top.

## Build from source

```sh
git clone https://github.com/Styx-Studios/Local-Sound
cd Local-Sound
cargo run --release -p localsound -- --demo   # the app with its demo session
cargo xtask ci                                # all local checks
cargo run --release -p localsound-cli -- run --demo --bounce out.wav   # headless
```

## How it is made

Local Sound follows the same rules as every Local app: local files and no account, Rust only
(including the UI), one self-contained repository per app, governed dependencies, signed releases
built from a tag, and MCP so agents can use the app. Most of the code is written by AI coding
agents from written plans, reviewed by the maintainer and held to the
same checks and CI. The reasons for each decision:
[How we make the Local apps](https://github.com/Styx-Studios/.github/blob/main/profile/README.md#how-we-make-the-local-apps).

## License

MIT or Apache-2.0, at your option ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE));
third-party notices in [NOTICE](NOTICE) and asset credits in
[assets/ATTRIBUTION.md](assets/ATTRIBUTION.md). Other Local apps: [the full list](https://github.com/Styx-Studios).
