# UPSTREAM-SYNC — Local Sound

What in this repository comes from elsewhere, at which revision, and how it differs from there.

## The app's upstream

**Source:** [storytold/soundcraft](https://github.com/storytold/soundcraft), tag **`v0.17.0`**,
commit `b35dd0f9eb0c08a198c1306021bd138f3a22d87c` (2026-11-02).

The engine, the mixer, the interface, the command-line tool and the desktop app's modules come from
that revision. Of its 213 engine files, 169 are identical here after the renames below; the rest
differ only in reordered `use` lines (the crate rename changes their sort order), in the
manifests, and in the cuts listed here. The interface (141 files) and the command-line tool (22)
were imported the same way.

Bringing later upstream changes in is selective, by the suite's `sync-upstream` procedure: fixes
for crashes, data loss, security, format compatibility and measurable performance. Layout, design,
CI and renames stay out. Before deriving a fix of our own for a bug that looks like the upstream's,
check their log after the base revision first.

### Renames (identity, not behaviour)

| There | Here |
|---|---|
| `soundcraft`, `SoundCraft` | `localsound`, `Local Sound` |
| crates `soundcraft-*` | `localsound-*` |
| binaries `soundcraft`, `soundcraft-cli` | `localsound`, `localsound-cli` |
| app id `ai.storyteller.soundcraft` | `com.localsound.app` |
| session file `<name>.scraft`, bundle `<name>.scraftz` | `<name>.localsound`, `<name>.localsoundz` |
| settings folder `SoundCraft`, portable `SoundCraftData` | `Local Sound`, `LocalSoundData` |
| env vars `SOUNDCRAFT_*` | `LOCALSOUND_*` |
| log file `soundcraft.log` | `localsound.log` |
| menu "AudioSuite" | menu "Process" (the old name is another company's trademark; command ids `audiosuite.*` are unchanged) |
| menu path `Window > Pro Tools Search` | `Window > Search` |

### File format: what is compatible and what is not

The session's content is the upstream's; only the file extension changed.

| Format | Reading a file made there | Writing |
|---|---|---|
| Session `.scraft` | opens after renaming the file to `.localsound`: commands and pickers go by the extension, and a `.scraft` path is read as audio and refused | `.localsound` |
| Bundle `.scraftz` | the library function `open_session_bytes` accepts it (the `<name>.scraft` session inside is recognized); no command opens a bundle by path, as in the upstream | `.localsoundz` is written by `session_bundle` only |
| Clip group `.scgrp` | opens: both format ids are read (`soundcraft.clipgroup`, `localsound.clipgroup`) | `localsound.clipgroup` |
| Track preset `.json` | opens: both format ids are read (`soundcraft-track-preset`, `localsound-track-preset`) | `localsound-track-preset` |
| Autosave folder | not recognized: this app's recovery file is `session.localsound`, theirs `session.scraft` | `session.localsound` |

Rule: read the upstream's format id and ours; write ours. Tests: `crates/engine/tests/it/upstream_and_third_party.rs`.

Interfaces that changed and are **not** compatible: the MCP resource URIs (`localsound://session`,
`localsound://commands`) and `serverInfo.name` (`localsound`). An agent written for the upstream
must change those two strings.

The control channel is not compatible either: every connection first sends the run's token
([docs/control-channel.md](docs/control-channel.md)), where the upstream's asks for none. A client
written for the upstream's port must add that line. `localsound-cli` reaches loopback addresses only
and no longer sends a read-only call again after a lost connection, since its client is the suite's
(`craft_mcp::remote`).

### Behaviour that differs from the base

- **Opening the window:** the upstream's `graphics.rs` is gone; `apps/localsound/src/startup.rs` opens it with the
  suite's `craft_platform::graphics::Launch`.
- **The system is off by default:** the sound device, the updater, the system fonts, the home folder and the desktop's
  theme are turned on by the app's `main` alone, so a ported test that expects them needs the app's own services.
- **Names in lists** (Memory Locations, I/O Setup) are saved when the field is left, by the item's number
  (`crates/ui-egui/src/typed.rs`), where the upstream looks the item up by its place in the list. The other fields
  that write on an item have ids of their own (`SoundApp::field_id`), and a dialog closes with its session.
- **The end of the Windows session** and the wait of an update for open work are ours
  (`crates/ui-egui/src/app/closing.rs`).

### Features cut on purpose

| Feature | What changed here |
|---|---|
| Plugin hosts (`clap-host`, `vst3-host`, `au-host`) | Crates not ported. The session keeps third-party inserts by id; `localsound_mix::instances::THIRD_PARTY_PREFIXES` recognizes them and no plugin is created for them. Removed: commands `engine.clap_plugins`, `engine.vst3_plugins`, `engine::shutdown_plugin_hosts`, the plugin menus' CLAP/VST3/AU submenus and scan buttons, the native editor buttons, and the whole native-editor machinery of `playback` and the UI (`Player::capture_states`, `has_editor`, `open_editor`, `close_editor`, `editor_open`, `any_editor_open`, …). The `PluginEditor` trait in `dsp` stays, unused. Added: `unhosted_plugins` in the result of `file.bounce_mix`, `file.bounce_stems` and `file.export_clips` (for the exported clips' tracks), and a session message when one was left out. |
| Video decode (`video` crate, `craft-media`, `craft-video`) | Crates not ported. Removed: `file.import_video`, `io::import_video_bytes`, the UI's video window, "Video Universe", video pool and thumbnails, the `window.video` and `window.video_universe` commands (Cmd+9 has no command now). Kept: `Session::videos`, `video.online`, `video.offset`, `video.list`; a video track shows name and duration. |
| Web build (`apps/soundcraft-web`, wasm32) | Not ported; 22 + 49 `cfg(wasm32)` guards removed from the code; also removed, web-only: `save_session_bundle`, `Out::Memory`, `DeliverHook`, `set_deliver`, `silent_clock_with`'s web variant. Opening a bundle (`open_session_bytes`) stays. |
| ASIO (`cpal/asio`) | Feature removed: it downloads Steinberg's ASIO SDK. |
| AAF interchange | Not in the base revision (added upstream after `v0.17.0`); nothing to port. |

### Tests removed with the cuts

`crates/engine/tests/it/clap_e2e.rs`, the tests of `cmd/clap.rs` and `cmd/vst3.rs`, the import test
of `cmd/video.rs`, `strip_position_is_the_timeline_position_for_clips_after_zero` and
`strip_position_is_unchanged_for_clips_at_or_below_zero` (video window), and
`track_preset_captures_live_plugin_state_before_serializing` (needed the CLAP host's test helpers).
In `crates/automation/tests/it/automation_roots.rs` the `file.import_video` case left the list of
reading commands; the property it alone showed (a missing file inside the read root is an ordinary
error, not a refusal) is now shown with `file.import_midi`.

### Dependencies

The upstream pins `storytold/craft-libs` at `c5a1cbfb` (plus three other revisions for later
crates). This suite has no git dependencies: the vendored `libs/craft-libs` is the suite's own
tree (see below), which is older than the upstream's for `craft-ui`. One module was brought over
from `c5a1cbfb` for that reason: **`crates/ui/src/combo.rs`** (`craft_ui::ComboBox`, the combo box
whose menu follows its content's height, emilk/egui#5225) with its tests. The suite's app template
does not have it yet.

The upstream's `chrono` (unmaintained) is not used: the log timestamps use `jiff`, as the suite's
updater does.

## Vendored trees (`libs/`)

| Tree | Origin | Revision | Sync |
|---|---|---|---|
| `libs/egui` | storytold/egui (fork of egui) | `079906a4e03f06680c1e971808416a25827c6685` | suite's `sync-upstream`; suite patches (bidi, scripting, viewport hooks) |
| `libs/winit` | storytold/winit (fork of winit) | `3fd7ae64762f82a73b78bd24f453f82c4291067d` | same |
| `libs/craft-libs` | the suite's vendored tree (from `Styx-Studios/local-app-template` at `d8fa196`) | per crate | `sync-upstream`; **except** `crates/update` (next line) |
| `libs/craft-libs/crates/update` | **`local-libs`** (the suite's single source) | `HASHES.update` of the source | out of `sync-upstream`: a permanent fork. Change it in the source and replicate with `scripts/sync.ps1 -Crate update -Mode push`; the copy here is a mirror |
| `libs/craft-libs/crates/platform`, `libs/craft-libs/crates/window` | **`Styx-Studios/local-libs`** (ours since 2026-12-04) | `HASHES.platform`, `HASHES.window` of the source | **out of `sync-upstream`**, like `update`: change them in the source and replicate with `scripts/sync.ps1 -Crate <crate> -Mode push`; `scripts/check-mirror.sh` fails on an edited copy |
| `libs/rustls-rustcrypto` | RustCrypto/rustls-rustcrypto `0.0.2-alpha` (crates.io) | — | the updater pins it; the code is a mirror of `vendor/rustls-rustcrypto` in `Styx-Studios/local-libs` (`scripts/vendor.ps1 -Lib rustls-rustcrypto`), patches in its `PATCHES.md` |
| `assets/craft-fonts` | mirror of `local-libs` | tree checked by `check-mirror` | build input (`CRAFT_FONTS_DIR`); `sync.ps1 -Asset craft-fonts` |

The mirrors of `local-libs` hold the source as it is at `26a012e`.

Rule of this repository: nothing is read from an upstream checkout in build, test or release.
Mentions of `storytold/*` in code, comments, docs and attributions are historical reference and
licence obligation.

## Credits and data kept from the upstream

- `contributors/contributors.json` and `contributors/people.toml`: baked into the About window's
  Contributors tab by `crates/ui-egui/build.rs`.
- `crates/audio-io/tests/fixtures/`: tiny audio test files (`assets/ATTRIBUTION.md`).
