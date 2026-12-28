# AGENTS.md — Local Sound

Multitrack audio workstation (audio and MIDI tracks, mixer, built-in plugins, score),
pure Rust + forked egui. It is the port of SoundCraft v0.17.0 to the Local suite: the base and the
divergences are in `UPSTREAM-SYNC.md`.

## How work reaches `main` (common to every Local app)

This repository is one of the Local apps. The suite-wide rules live in the maintainer's private
`dev-notes` repository (`AGENTS.md`, `MEMORY.md`, `docs/git-protocol.md`, `docs/planos/padrao-craft.md`).
**If you are an agent and that repository is not on this machine, stop and ask the maintainer before
changing anything:** the rules below are the summary, not the whole.

- **Never in the main checkout.** Work in a worktree `<root>/worktree-claude/<repo>-<topic>` on a
  branch `claude/<topic>`, created from an up-to-date `origin/main`; push the branch. The main
  checkout stays clean on `main`. Nothing is committed directly to `main`.
- **Commits:** in Portuguese, one intent per commit, no `Co-Authored-By`. Everything published in the
  repository (README, ROADMAP, docs, code comments, this file) is in English.
- **Local gate before every push:** `cargo xtask ci` (format, clippy with `-D warnings`, build, unit
  and kittest tests, the app's own checks, `cargo deny`, the `local-libs` mirror check). Never
  `cargo fmt --all`: it reformats the vendored code in `libs/`. Changed `packaging/`? The gate still
  runs: tests read the `.wxs`, `.desktop` and metainfo files.
- **Release only through `release.sh`** (`Styx-Studios-Crates/scripts/release.sh <app> <branch> <X.Y.Z>`
  in `dev-notes`): it merges the green branch, bumps the version, waits for CI on `main` and pushes
  the tag; GitHub Actions builds and publishes. Never create a tag or a release by hand. Changes that
  do not alter the binary (docs, this file, README, workflows, `deny.toml`) need no release: open a
  pull request from the `claude/<topic>` branch, wait for green CI and merge it; no version bump, no tag.
- **Delivery standard** for code and UI:
  - a clean-context review of each unit before the next one;
  - a test that fails without the change for every bug, and a test for every new function;
    `cargo test` never reads or writes the user's real settings, files or AI connections (how that
    is kept here: Tests, under Rules);
  - UI: a visual pass in light and dark, at the window's minimum width and at about 1100 px, using
    mouse **and** keyboard;
  - accessibility: every new or touched control has a name, the right role and works from the
    keyboard (visible focus, Tab order, Enter/Space, Esc), with an automatic kittest check on the
    AccessKit tree;
  - docs that the change made false (README, ROADMAP, this file) fixed in the same change.
- **Dependencies:** every added, removed or updated dependency needs the committed `Cargo.lock` and a
  line in the suite's dependency inventory (kept in a private repository of the organization). No git dependencies.
- **Shared code** (`craft-update`, `craft-mcp`, `craft-ai-ui`, `craft-icons`, `craft-palette` under
  `libs/craft-libs/crates/`, the fonts under `assets/craft-fonts/`, and `libs/local-ai/` where the app
  has it): these are mirrors of `Styx-Studios/local-libs` and `Styx-Studios/local-ai`. Change them at
  the source and sync; `scripts/check-mirror.sh` fails otherwise.
- **Secrets:** never read, copy or print keys, keystores, passphrases or `.env` files.

## Rules
- **No git sources:** no dependency may point to `git+` (CI checks this; it applies to the
  root `Cargo.lock` and the one in `libs/craft-libs`). Everything comes from crates.io (pinned by the lock) or from
  `libs/` (vendored).
- **egui/winit/craft-libs from the vendored fork**, never from crates.io; never `lab-ui`.
- **craft-update has a single source** (`Styx-Studios/local-libs`): the copy in `libs/craft-libs/crates/update`
  is a mirror — changes are made at the source and replicated with `scripts/sync.ps1 -Mode push`.
- **Never-crash:** no `unwrap`/`expect`/`panic!`/`unreachable!`/`todo!` outside tests (clippy
  blocks them). `unsafe` is denied: the one exception is at the top of each `main`, which
  takes the control token's variable out of the environment. In the app only `answer_opengl_probe` comes before it:
  a copy of the app that tries the OpenGL driver does nothing else. Every input (path, file, argument) is
  hostile until proven otherwise.
- **Control token** (`docs/control-channel.md`): never in a message, a log line, standard output or a
  test's output, and neither is what was typed where a port or a token goes (`usage_error` in
  `crates/automation/src/args.rs`; a new such argument goes into its `UNREPEATED`). The one exception is
  the path given to `--control-token-file`, which errors show. Nothing else may come
  before the `remove_var` in `main`: it covers the programs other crates start. The app's crate starts
  none itself; one that is added also calls `env_remove` on its `Command`. A path that ends the process
  with the channel open closes it first (`control_server::Handle`), the token file before the port
  (`control_server::Open`). Tests use
  `craft_mcp::control_auth::testing::TestTokenDir`, never the user's folder, variable or port.
- **Tests** never reach the person's system: no sound device, no update folder, no system fonts, home folder,
  clipboard, browser or native dialog. What the app asks of the system is off as it is built, and only
  `apps/localsound/src/main.rs` turns it on (`Services::audio`, `Services::home`, `connect_updater`,
  `set_system_fonts`, `appearance::ask_the_desktop`). A test that records feeds the input itself
  (`Recorder::fed`); one that needs a real device is `#[ignore]`d with the reason. Files go in
  `localsound_testkit::scratch(name)`, never in `temp_dir()` by hand; a test that starts a program goes through the
  one function of its file that isolates it. `crates/ui-egui/src/system_tests.rs` reads the code and fails on a new
  way out.
- **Closing, updating and the end of the session** (`crates/ui-egui/src/app/closing.rs`). An update closes the app
  through the normal path, so it waits (`holds_open_work`) for: unsaved changes, a name being typed, a
  recording, a bounce, imports (up to 10 minutes with nothing new), an open dialog, a held mouse button, a focused
  text field, and a request of the control channel being carried out. Not for the sound just playing, which loses
  nothing and can't be stopped from under the card. Something new that a close would lose goes there,
  if it ends by itself or is on the screen for the person to end. The offer gives way to the app's own questions
  (`updates_ui::step_aside`).
  When Windows ends the session nothing is asked and no close is refused: `save_for_session_end` writes the recovery
  copy, the takes and the preferences. The copy and the takes go to threads of their own, and it waits for them up to a
  deadline; the preferences are written and synced on the window's thread, with none. It runs from that thread, so while
  a native file dialog is open it only runs once that returns.
  What the end of the session loses: the text of a dialog that isn't a rename, a preset's name before Save, a number
  half typed in the mixer, a bounce in progress, imports still in the queue, and everything when there is no settings
  folder to write to. Audio already recorded stays: the take's header covers it up to the notice, and recovery reads
  what came after from the file's length.
  A close by the person asks about the session's unsaved changes alone: with none, the text of any dialog, a preset's
  name, a number half typed, a bounce in progress and the imports in the queue go without a word.
- **Keys and modals:** `egui::Modal` keeps the pointer and the focus from what is under it, not the keys. Code that
  reads a key itself (`key_pressed`, `i.events`) first asks `widgets::modal_open`; never `prompt_open()`, which is also
  true for the strip in the corner. New keys go into the tables of `app/open_work_tests.rs`.
- **Fields that write on an item** (a track, a send, a marker) take their id from `SoundApp::field_id`, with the item
  in it. An automatic id belongs to the place on the screen: when the list moves, or another session opens, what is
  typed next would go into another item. A name saved only when its field is left goes through `typed.rs`. Code that
  changes a field's text itself tells it with `TextEditState::record_edit`.
- **Disk:** on the maintainer's workstation the `target/` policy of `dev-notes` (`MEMORY.md` §4) applies; elsewhere, `cargo clean` when done.

## Structure
- `apps/localsound` — the app: `main.rs` (launch arguments, window, title, the title strip
  when the desktop leaves the frame to the app), `config.rs` (`ui.json` preferences), `env.rs`
  (`LOCALSOUND_*` variables, config folder), `logging.rs` (file log, with rotation),
  `control_server.rs` (JSON channel on `127.0.0.1`, behind the suite's token gate; opens before the
  window), `launch_args.rs`, `startup.rs` (opens the window with `craft_platform::graphics::Launch`,
  and says why when it doesn't open), `native_menu.rs` (macOS menu), `fonts.rs` (craft-fonts), `build.rs` (icon/VERSIONINFO
  and fonts)
- `apps/localsound-cli` — `localsound-cli`: headless editing, conversion, bounce, MCP server
  (`mcp`), control of the running app (`mcp --connect PORT`, `app --port PORT`; `app_target.rs` finds
  its token)
- `crates/` — the app's crates (`localsound-<name>`), in layers checked by `cargo xtask layers`
  (nothing from L0 to L5 depends on egui, eframe, winit or rfd; the UI is L6):
  L0 `time` (samples, time, bars, grid) and `midi`; L1 `audio-io` (audio formats, waveform
  peaks) and `dsp` (built-in plugins, FFT, meters); L2 `model` (the session document);
  L3 `mix` (mixing engine); L4 `engine` (command registry, undo, editing, import/export,
  bounce), `score.rs` (score: MusicXML and SVG) and `playback` (audio device I/O);
  L5 `automation` (MCP server, the control flags and the client of a
  running app); L6 `ui-egui` (Edit and Mix windows, panels,
  dialogs; `control.rs` is the control channel protocol). `testkit` (folders for tests) is outside the layers and only
  a dev-dependency.
  Commands in `crates/engine/src/cmd/*` (id, label, menu, shortcut, parameter docs, `enabled`,
  `run`), one module per menu area with its `specs()` in `cmd.rs`; UI-only commands in
  `crates/ui-egui/src/menus.rs` (`UI_COMMANDS`). Menus, shortcuts, CLI, control channel and MCP
  dispatch the same ids; the panels act through `engine.execute(id, params)`.
  The layer table lives in `xtask/src/layers.rs` (`TABLE`).
- `contributors/` — credits of the origin project, embedded in About by the UI's `build.rs`
- `libs/` — vendored forks: `craft-libs` (with `crates/update` mirrored from `local-libs` and
  `crates/ui/src/combo.rs` brought from the upstream; see `UPSTREAM-SYNC.md`), `egui` 079906a, `winit`
  3fd7ae6, `winprint.rs`, `rustls-rustcrypto`
- `assets/` — `app-icon/` (masters `localsound.svg` and `localsound-small.svg`; generate with
  `packaging/icons.sh`), vendored `craft-fonts/` (build input `CRAFT_FONTS_DIR`), `ATTRIBUTION.md`
- `i18n/locales/` — the suite's TSV catalogs, **empty**: the interface is English only in this version (first
  item of `ROADMAP.md`)
- `packaging/` — Windows (WiX/MSI with `.localsound` association), Linux (AppImage/deb/rpm/tar,
  `mime.xml`), Arch (PKGBUILD). The packages carry both binaries.
- `scripts/` — `smoke.ps1` (runs the real app through the control channel: opens the demo, plays, saves,
  reopens, takes a screenshot, quits; `-Exe <localsound.exe> -Out <folder>`), `nascer-app.ps1` (from the template),
  `check-mirror.sh`
- `xtask/` — `ci`, `fmt`, `assets`, `layers`, `version`, `ico`

## Out of this version (ROADMAP)

- **Translated interface:** English only; the catalogs in `i18n/` are empty until the UI text goes
  through them.
- **Third-party plugins (CLAP, VST3, Audio Units):** the host crates were not ported (FFI with
  third-party code). A session still keeps those inserts and instruments by id
  (`clap:`, `vst3:`, `au:`; `localsound_mix::instances::THIRD_PARTY_PREFIXES`), but none of them
  resolves to a plugin: they stay out of the signal path, the mixer commands refuse the id and the bounce
  warns (`unhosted_plugins`).
- **Video track:** no movie import and no image decoding. The model keeps `Session::videos`
  and the `video.*` commands that only move clips; the track shows name and duration.
- **Web (wasm32) and ASIO** (downloads the Steinberg SDK): out.
- **Format:** format id read from the origin app and from ours, ours written (`UPSTREAM-SYNC.md`).

## Build
```
cargo build --locked          # debug
cargo test --locked           # the vendored fonts are always included (.cargo/config.toml), same as CI
cargo xtask ci                # the local gate: the same as CI (fmt, clippy, build, assets, layers,
                              # tests, cargo-deny, local-libs mirrors)
packaging/windows/package.ps1 # MSI + portable (Windows)
packaging/linux/package.sh    # AppImage/deb/rpm/tar (Linux)
```

## Assets
- No proprietary product assets (Adobe and the like). Only own work, public domain/CC0,
  CC-BY with attribution, OFL or permissive (MIT/Apache).
- Every asset has a line in `assets/ATTRIBUTION.md` in the same commit (`cargo xtask assets` validates;
  `libs/` is a vendored tree and carries the origin attribution).
- Fonts beyond what egui embeds live in craft-fonts (vendored in `assets/craft-fonts`).

## Upstream and the `C:\Dev\storytold` folder

Mentions of `storytold/*` in code, comments, docs and attributions (NOTICE/ATTRIBUTION) are
historical reference and a license obligation. **Nothing** is read from `C:\Dev\storytold` at build, test
or release: everything comes from the repo itself (crates.io pinned by the lock + vendored `libs/`/`assets/craft-fonts`).
That folder exists only as a local reference for the `sync-upstream` skill.
