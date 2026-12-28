//! Local Sound desktop app, the Local suite's multitrack audio workstation (port of SoundCraft
//! v0.17.0; see `UPSTREAM-SYNC.md`). No account, no telemetry, no third-party servers.
//!
//! Usage: `localsound [--demo] [--control <port> [--control-token <token>]] [--no-audio] [session.localsound | audio files…]`; `localsound --help` lists the flags and the variables.
//!
//! `--control <port>` (or `LOCALSOUND_CONTROL_PORT`) starts a localhost JSON-lines control server
//! (`0` picks a free port and prints it). A connection first sends the run's token
//! (`{"id":1,"method":"auth","params":{"token":"…"}}`, see [`control_server`]), then requests:
//! `{"id":2,"method":"ui.inspect","params":{}}` → `{"id":2,"ok":true,"result":…}`. See
//! `localsound_ui_egui::control` for the methods.
//!
//! `log` records go to standard error and `<settings dir>/logs/localsound.log` (`RUST_LOG` sets the
//! levels); see [`logging`].
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod config;
mod control_server;
mod env;
mod fonts;
mod launch_args;
mod logging;
#[cfg(target_os = "macos")]
mod native_menu;
mod startup;
mod switch;

use env::Env;
use localsound_audio_io::FileFormat;
use localsound_engine::Engine;
use localsound_ui_egui::theme::ThemeMode;
use localsound_ui_egui::{Services, SoundApp, UiState, dialogs};
use std::sync::Arc;

/// The app in its window. The fields have names because one of them exists only on macOS, which this
/// project's checks don't build: a wrong index there would go unseen.
struct App {
    sound: SoundApp,
    logger: Option<&'static logging::AppLogger>,
    env: Env,
    /// Who draws the window frame (the suite's `craft-window` probe): when the desktop leaves it to the app, `ui` draws the window buttons.
    frame: craft_window::Frame,
    /// Closes the control channel when the app ends.
    control: control_server::Handle,
    /// The theme in the preferences file.
    saved_theme: ThemeMode,
    #[cfg(target_os = "macos")]
    menu: Option<native_menu::NativeMenu>,
}

/// The window buttons, for the desktops that leave the frame to the app (GNOME on Wayland; see
/// `craft-window`). The rest of the strip drags the window; the DAW's own menu bar follows below.
fn title_strip(ui: &mut egui::Ui, layout: &craft_window::Layout) {
    egui::Panel::top("title_bar").show(ui, |ui| {
        craft_window::title_bar::empty_area(ui, ui.max_rect());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for button in &layout.right {
                window_button(ui, *button);
            }
            for button in &layout.left {
                window_button(ui, *button);
            }
        });
    });
}

/// One window button of the app-drawn title strip.
fn window_button(ui: &mut egui::Ui, button: craft_window::Button) {
    // Text labels: every face has these glyphs (a drawn glyph can be missing from the bundled fonts).
    let label = match button {
        craft_window::Button::Minimize => "-",
        craft_window::Button::Maximize => "[]",
        craft_window::Button::Close => "x",
    };
    if ui.small_button(label).clicked() {
        let command = match button {
            craft_window::Button::Minimize => egui::ViewportCommand::Minimized(true),
            craft_window::Button::Maximize => egui::ViewportCommand::Maximized(!ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false))),
            craft_window::Button::Close => egui::ViewportCommand::Close,
        };
        ui.ctx().send_viewport_cmd(command);
    }
}

/// Sends the title only when it changes, remembered here as X11 and Wayland can't read it back.
fn set_title(ctx: &egui::Context, title: String) {
    let id = egui::Id::unique("window_title");
    if ctx.data(|d| d.get_temp::<String>(id)).as_deref() != Some(title.as_str()) {
        ctx.data_mut(|d| d.insert_temp(id, title.clone()));
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
    }
}

impl eframe::App for App {
    /// Per-frame app logic: report audio-thread logs, run the shared app logic with the macOS menu driven around it,
    /// then handle dropped paths, quit/close requests, window geometry, recent-list persistence and the window title.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // What the realtime audio thread logged is written here, off that thread.
        if let Some(logger) = self.logger {
            logger.report_audio_thread();
        }
        #[cfg(target_os = "macos")]
        if let Some(menu) = &mut self.menu {
            menu.process(&mut self.sound);
        }
        self.sound.guarded(|app| app.logic(ctx));
        #[cfg(target_os = "macos")]
        if let Some(menu) = &mut self.menu {
            menu.sync(&self.sound);
        }
        // Files dropped on the window: audio on an instrument track or a Sampler window loads
        // the sampler; otherwise sessions open and audio/MIDI import.
        for f in self.sound.take_dropped_files() {
            if !f.path().as_os_str().is_empty() {
                dialogs::open_path(&mut self.sound, f.path());
            }
        }
        if self.sound.quit_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if ctx.input(|i| i.viewport().close_requested()) && dialogs::ask_to_save(&mut self.sound, "app.quit", &serde_json::json!({})) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        localsound_ui_egui::fit_window_to_screen(ctx);
        let (inner, maximized) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().maximized.unwrap_or(false)));
        self.sound.ui.window_maximized = maximized;
        if let Some(r) = inner.filter(|_| !maximized) {
            self.sound.ui.window_size = (r.size() * ctx.zoom_factor()).round().into();
        }
        self.sound.ui.ui_scale = self.sound.extra.ui_scale;
        // Saved now rather than at exit: the recent list matters most after a crash, and a theme that comes back
        // wrong is the first thing seen.
        let theme = self.sound.ui.theme;
        let new_theme = std::mem::replace(&mut self.saved_theme, theme) != theme;
        if self.sound.take_recent_changed() || new_theme {
            save_prefs(&self.env, &self.sound.ui);
        }
        // With the system menu bar there is no egui bar showing the window and dirty state, so the
        // title carries them; elsewhere the egui menu bar already does.
        let title = if self.sound.native_menu_bar {
            format!(
                "{}{} — Local Sound — {}",
                self.sound.engine.session().name,
                if self.sound.engine.is_dirty() { " *" } else { "" },
                if self.sound.ui.window == localsound_ui_egui::MainWindow::Edit { "Edit" } else { "Mix" }
            )
        } else {
            format!("{} — Local Sound", self.sound.engine.session().name)
        };
        set_title(ctx, title);
    }
    /// Forward raw input to the shared app hook so scripted gestures and host-key protection behave like the desktop
    /// shell.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.sound.raw_input_hook(ctx, raw);
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // A close here goes through the same guard as any other close request (ask to save).
        if let craft_window::Frame::App(layout) = &self.frame {
            title_strip(ui, layout);
        }
        self.sound.guarded(|app| app.ui(ui));
    }
    /// Windows signs out, restarts or shuts down. Only this comes: no close, no question, no `on_exit`.
    fn on_session_end(&mut self, ending: &eframe::SessionEnding) {
        session_end(&mut self.sound, &self.env, ending.phase);
        if let Some(logger) = self.logger {
            logger.report_audio_thread();
        }
    }
    fn on_exit(&mut self) {
        // First, and here: the system Quit (⌘Q) never comes back to `main`, which closes it too.
        self.control.close();
        self.sound.close_autosave();
        save_prefs(&self.env, &self.sound.ui);
        if let Some(logger) = self.logger {
            logger.report_audio_thread();
        }
        // The system Quit (⌘Q) ends the process from inside the event loop, so `run_native` never
        // returns: release the player here.
        self.sound.player = None;
    }
}

/// What one phase of the end of the computer's session does. The window, the player and the control channel stay as
/// they are: the end can still be called off.
fn session_end(sound: &mut SoundApp, env: &Env, phase: eframe::SessionEndPhase) {
    match phase {
        eframe::SessionEndPhase::Query | eframe::SessionEndPhase::Ending => sound.save_for_session_end(|ui| save_prefs(env, ui)),
        eframe::SessionEndPhase::Cancelled => sound.session_end_cancelled(),
    }
}

fn prefs_path(env: &Env) -> Option<std::path::PathBuf> {
    env.config_dir.as_ref().map(|b| b.join("ui.json"))
}

/// Runs without preferences (`LOCALSOUND_NO_PREFS`, agents' test runs) neither read nor write them.
fn load_prefs(env: &Env) -> Option<UiState> {
    if !env.prefs_enabled() {
        return None;
    }
    let path = prefs_path(env)?;
    match config::load_ui(&path) {
        Ok(state) => state,
        Err(error) => {
            log::warn!("{error}");
            None
        }
    }
}

fn save_prefs(env: &Env, ui: &UiState) {
    if !env.prefs_enabled() {
        return;
    }
    if let Some(path) = prefs_path(env)
        && let Err(error) = config::save_ui(&path, ui)
    {
        log::warn!("{error}");
    }
}

/// The computer's own dialogs, devices and folders. Only `main` hands them to the app: a test that did would open
/// them.
fn services() -> Services {
    Services {
        pick_open: Some(Box::new(|purpose: &str, _exts: &[&str]| {
            let d = rfd::FileDialog::new();
            let d = match purpose {
                "session.open" => d.add_filter("Local Sound Session", &["localsound"]),
                "file.import_midi" => d.add_filter("MIDI", &["mid", "midi", "smf"]),
                _ => d.add_filter("Audio", &FileFormat::readable_extensions()),
            };
            d.pick_file()
        })),
        pick_save: Some(Box::new(|purpose: &str, path: &std::path::Path| {
            let mut d = match purpose {
                "file.bounce_mix" => rfd::FileDialog::new().add_filter("Audio", &FileFormat::writable_extensions()),
                _ => rfd::FileDialog::new().add_filter("Local Sound Session", &["localsound"]),
            };
            if let Some(dir) = path.parent().filter(|dir| dir.is_dir()) {
                d = d.set_directory(dir);
            }
            if let Some(n) = path.file_name().and_then(std::ffi::OsStr::to_str) {
                d = d.set_file_name(n);
            }
            d.save_file()
        })),
        pick_folder: Some(Box::new(|start: &std::path::Path| rfd::FileDialog::new().set_directory(start).pick_folder())),
        audio: localsound_playback::Devices::System,
        home: std::env::home_dir(),
    }
}

/// Reverse-DNS app id: the Wayland app id, the `.desktop` file and the hicolor icon name. It must
/// match `packaging/linux/com.localsound.app.desktop` and the MSI's icon/registry names.
const APP_ID: &str = "com.localsound.app";

/// The window, Dock, taskbar and Alt-Tab icon, committed by `packaging/icons.sh` from the master
/// SVG in `assets/app-icon/`.
fn app_icon() -> Option<egui::IconData> {
    let png: &[u8] = include_bytes!("../../../assets/app-icon/hicolor/256x256/apps/com.localsound.app.png");
    eframe::icon_data::from_png_bytes(png).map_err(|e| log::warn!("app icon: {e}")).ok()
}

/// The app doesn't start: `why` once on standard error, once in the log file, and in a message box for a person who
/// can't read the first ([`startup::Audience`]). Only before the control channel is open: nothing is
/// dropped on the way out.
fn refuse_start(logger: Option<&logging::AppLogger>, audience: &startup::Audience, why: &str) -> ! {
    use std::io::Write as _;
    if let Some(logger) = logger {
        logger.error_in_file(why);
    }
    // Not `eprintln!`, which panics when standard error is a closed pipe.
    let _ = writeln!(std::io::stderr(), "localsound: {why}");
    audience.refused(why);
    std::process::exit(USAGE_ERROR);
}

/// [`refuse_start`] for the command line, in clap's words and before the log file is open: it gets the
/// line that says what is wrong, without the usage.
fn refuse_arguments(logger: Option<&logging::AppLogger>, audience: &startup::Audience, env: &Env, error: &clap::Error) -> ! {
    let text = error.to_string();
    let why = text.lines().next().unwrap_or_default();
    let why = why.strip_prefix("error: ").unwrap_or(why);
    if let (Some(logger), Some(dir), true) = (logger, env.config_dir.as_deref(), env.prefs_enabled()) {
        // Without a log file, standard error still says it.
        if logger.attach_dir(&dir.join(logging::LOG_DIR)).is_ok() {
            logger.error_in_file(why);
        }
    }
    // A closed standard error has nobody left to tell.
    let _ = error.print();
    audience.refused(why);
    std::process::exit(USAGE_ERROR);
}

/// The exit status of a start refused for its command line or its control channel: clap's.
const USAGE_ERROR: i32 = 2;

/// The log file lives in the settings directory. Records logged until now are written to it first.
/// Runs without preferences (agents' test runs) log to standard error only, so they don't rotate away
/// the user's own logs. The file, when there is one.
fn open_log(logger: &logging::AppLogger, env: &Env) -> Option<std::path::PathBuf> {
    match env.config_dir.as_deref() {
        _ if !env.prefs_enabled() => {
            logger.no_file();
            None
        }
        Some(dir) => match logger.attach_dir(&dir.join(logging::LOG_DIR)) {
            Ok(path) => {
                log::info!("log file {}", path.display());
                Some(path)
            }
            Err(e) => {
                log::warn!("no log file: {e}");
                None
            }
        },
        None => {
            logger.no_file();
            log::warn!("no log file: no settings directory (profile override is empty or platform configuration is unavailable)");
            None
        }
    }
}

fn main() -> std::process::ExitCode {
    // Windows: a copy of this program started to try the OpenGL driver does only that, and ends here.
    let opengl = craft_platform::graphics::answer_opengl_probe();
    // The control token's variable leaves the environment before anything else, in every mode, so no process
    // started from here, by any crate (the update helper, the file dialogs, the browser), inherits it.
    let token_variable = match localsound_automation::channel_name() {
        Ok(name) => {
            let value = std::env::var_os(name.env_var());
            // SAFETY: the only call before this one, `answer_opengl_probe`, starts a thread in the copy of the
            // app that tries the OpenGL driver, and there it never returns; in this process it only read the
            // arguments and the environment. So no thread of this program exists yet and no static of it
            // starts one: nothing else reads or writes the environment.
            #[allow(unsafe_code, reason = "removing the token's variable before any thread exists")]
            unsafe {
                std::env::remove_var(name.env_var());
            }
            value
        }
        // A constant name: never refused.
        Err(_) => None,
    };
    // Windows: the update helper is a copy of this program started with `--finish-update`.
    #[cfg(windows)]
    if let Some(result) = craft_update::self_update::finish(&localsound_ui_egui::UPDATE_APP, &std::env::args_os().skip(1).collect::<Vec<_>>()) {
        std::process::exit(i32::from(result.is_err()));
    }
    // First, so every start-up record (and the engine's panic hook, installed with the first
    // Engine) is captured; see `logging`.
    let logger = logging::install(env::rust_log().as_deref());
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let launch = launch_args::parse(launch_args::command(), args.iter().cloned());
    // Help and the version print and exit here, before a log file exists: they leave none behind.
    let launch = match launch {
        Err(e) if !e.use_stderr() => e.exit(),
        launch => launch,
    };
    // After the arguments and the logger: reading resolves the settings folder, which creates it,
    // and a malformed switch is logged.
    let env = Env::read();
    let mut audience = startup::Audience { automated: launch_args::started_by_a_program(&args, !env.prefs_enabled()), log: None };
    // A usage error stops the app here: before the control channel and the window.
    let launch = launch.unwrap_or_else(|e| refuse_arguments(logger, &audience, &env, &e));
    log::info!("Local Sound {}", localsound_automation::args::long_version());
    if let Some(logger) = logger {
        audience.log = open_log(logger, &env);
    }
    let (demo, no_audio, files, again) = (launch.demo, launch.no_audio, launch.files, launch.again);
    // The control channel opens before the window, so a port or a token that can't be used stops the
    // app before anything else does; requests wait for the window. From here on the process ends by
    // coming back to `main` or through `on_exit`, which close the channel and remove the token file.
    let control = control_server::Control::default();
    let requests = launch
        .control_port
        .map(|port| control.open(port, launch.control_token, token_variable).unwrap_or_else(|why| refuse_start(logger, &audience, &why)));
    let handle = control.handle();

    let engine = if demo { localsound_engine::demo::demo_engine() } else { Engine::default() };
    let prefs = load_prefs(&env).unwrap_or_default();
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Local Sound")
            .with_inner_size(sane_window_size(prefs.window_size))
            .with_maximized(prefs.window_maximized)
            .with_min_inner_size([960.0, 600.0])
            .with_drag_and_drop(true)
            .with_app_id(APP_ID),
        ..Default::default()
    };
    if let Some(icon) = app_icon() {
        options.viewport = options.viewport.with_icon(icon);
    }
    // Who draws the window frame is the suite's one decision (the desktop on Windows, macOS and
    // X11; on Wayland, the compositor when it offers server-side decorations, the app on GNOME's
    // Mutter). `LOCALSOUND_TITLEBAR=app|system` overrides it.
    let choice = craft_window::Choice::probe(craft_window::Prefix::new("LOCALSOUND"));
    options.viewport = craft_window::decorate(options.viewport, choice.frame());
    let frame = choice.into_frame();
    #[cfg(all(unix, not(target_os = "macos")))]
    // winit has no file drag-and-drop on Wayland (only on X11), so dropping files from the file
    // manager showed a "no" cursor. Run through XWayland when it's there; LOCALSOUND_WAYLAND=1
    // keeps the native Wayland backend.
    if env.use_xwayland(std::env::var_os("DISPLAY").as_ref()) {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            b.with_x11();
        }));
    }
    // Runs without preferences leave no record, as they leave no log.
    let settings = env.config_dir.clone().filter(|_| env.prefs_enabled());
    let opened = std::rc::Rc::new(std::cell::Cell::new(false));
    let opening = std::rc::Rc::clone(&opened);
    // The creator runs once, in whichever start gets a window: the engine, the channel and the files wait for it.
    let result = startup::opening(opengl, settings.as_deref(), audience.automated).run(
        options,
        Box::new(move |cc| {
            opening.set(true);
            let services = services();
            let player = if no_audio {
                None
            } else {
                Some(localsound_playback::Player::with_config(Arc::new(engine.session().clone()), &prefs.audio, services.audio))
            };
            let mut app = SoundApp::new(engine, player, services);
            app.connect_updater(again);
            app.set_system_fonts(env.system_fonts());
            // The suite's fonts (CJK, Arabic, Hebrew, Devanagari) as fallbacks, and the desktop's
            // light/dark choice on Linux.
            fonts::install(&cc.egui_ctx);
            craft_desktop_theme::follow(&cc.egui_ctx);
            localsound_ui_egui::appearance::ask_the_desktop();
            app.autosave_dir = env.config_dir.as_ref().map(|d| d.join("Autosave"));
            app.leftovers = app.autosave_dir.as_deref().map(localsound_engine::autosave::leftovers).unwrap_or_default();
            app.preset_dir = env.config_dir.as_ref().map(|d| d.join("Presets"));
            app.extra.ui_scale = prefs.ui_scale;
            let saved_theme = prefs.theme;
            app.ui = prefs;
            if let Some(requests) = requests {
                app = app.with_control(requests.attach(&cc.egui_ctx));
            }
            for f in &files {
                dialogs::open_path(&mut app, f);
            }
            // If the system menu bar cannot be built, keep the egui menu bar rather than fail to start.
            #[cfg(target_os = "macos")]
            let menu = match native_menu::NativeMenu::new(&app, &cc.egui_ctx) {
                Ok(m) => {
                    app.native_menu_bar = true;
                    Some(m)
                }
                Err(e) => {
                    log::warn!("system menu bar unavailable, using the in-window menu bar: {e}");
                    None
                }
            };
            Ok(Box::new(App {
                sound: app,
                logger,
                env,
                frame,
                control: handle,
                saved_theme,
                #[cfg(target_os = "macos")]
                menu,
            }))
        }),
    );
    // Closed already by `on_exit`, unless the window never opened.
    drop(control);
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            // A window that found no graphics was told by `Launch`.
            if opened.get() || !matches!(error, eframe::Error::Wgpu(_)) {
                audience.ended(logger, opened.get(), &error.to_string());
            }
            std::process::ExitCode::FAILURE
        }
    }
}

/// A saved window size, or the default when the prefs file holds nonsense (NaN, negative, tiny).
/// The default fits a 1080p screen with its taskbar and title bar.
fn sane_window_size([w, h]: [f32; 2]) -> [f32; 2] {
    if w.is_finite() && h.is_finite() && w >= 960.0 && h >= 600.0 { [w.min(16_384.0), h.min(16_384.0)] } else { [1440.0, 860.0] }
}

#[cfg(test)]
mod tests {
    use super::{App, Env, config, session_end, set_title};
    use eframe::SessionEndPhase::{Cancelled, Ending, Query};
    use localsound_ui_egui::theme::ThemeMode;
    use localsound_ui_egui::{Services, SoundApp};

    /// The preferences written in `dir`, a folder of the test's.
    fn saved_in(dir: &std::path::Path) -> Option<localsound_ui_egui::UiState> {
        config::load_ui(&dir.join("ui.json")).unwrap()
    }

    /// The end of the session calls neither the close nor `on_exit`: what they write is written here.
    #[test]
    fn the_end_of_the_session_writes_the_work_and_the_preferences() {
        let dir = localsound_testkit::scratch("session-end");
        let env = Env { config_dir: Some(dir.clone()), ..Env::default() };
        for phase in [Query, Ending] {
            let mut sound = SoundApp::new(localsound_engine::Engine::default(), None, Services::default());
            let autosave = dir.join(format!("Autosave {phase:?}"));
            sound.autosave_dir = Some(autosave.clone());
            sound.engine.execute("track.new", &serde_json::json!({"name": "Vox"})).unwrap();
            sound.ui.theme = if phase == Query { ThemeMode::Light } else { ThemeMode::System };
            sound.ui.window_size = [1111.0, 777.0];
            session_end(&mut sound, &env, phase);
            let saved = saved_in(&dir).unwrap();
            assert_eq!((saved.theme, saved.window_size), (sound.ui.theme, [1111.0, 777.0]), "{phase:?}");
            assert_eq!(std::fs::read_dir(&autosave).unwrap().count(), 1, "{phase:?}");
            assert!(sound.engine.is_dirty() && !sound.quit_requested, "{phase:?}: nothing the app couldn't go on from");
        }
        std::fs::remove_file(dir.join("ui.json")).unwrap();
        let mut sound = SoundApp::new(localsound_engine::Engine::default(), None, Services::default());
        session_end(&mut sound, &env, Cancelled);
        assert!(saved_in(&dir).is_none(), "an end called off has nothing to write");
    }

    /// The end of the session may come without a word, and a crash always does: the theme is saved when it is chosen.
    #[test]
    fn a_new_theme_is_saved_at_once() {
        let dir = localsound_testkit::scratch("theme");
        let env = Env { config_dir: Some(dir.clone()), ..Env::default() };
        let mut app = App {
            sound: SoundApp::new(localsound_engine::Engine::default(), None, Services::default()),
            logger: None,
            env,
            frame: craft_window::Frame::Desktop,
            control: crate::control_server::Handle::default(),
            saved_theme: ThemeMode::Dark,
            #[cfg(target_os = "macos")]
            menu: None,
        };
        let ctx = egui::Context::default();
        let mut tick = |theme| {
            app.sound.ui.theme = theme;
            let mut frame = eframe::Frame::_new_kittest();
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| eframe::App::logic(&mut app, ui.ctx(), &mut frame));
            out.textures_delta.clear();
            saved_in(&dir).map(|ui| ui.theme)
        };
        assert_eq!(tick(ThemeMode::Dark), None, "nothing new to save");
        assert_eq!(tick(ThemeMode::Light), Some(ThemeMode::Light));
        assert_eq!(tick(ThemeMode::Dark), Some(ThemeMode::Dark));
    }

    /// `eframe` calls the app's own hook, and that is where the phases go.
    #[test]
    fn the_window_hands_the_end_of_the_session_over() {
        let main = include_str!("main.rs");
        let hook = main.split("fn on_session_end(").nth(1).unwrap().split("\n    }\n").next().unwrap();
        assert!(hook.contains("session_end(&mut self.sound, &self.env, ending.phase);"), "{hook}");
    }

    #[test]
    fn the_app_id_is_reverse_dns_and_matches_the_packaging_names() {
        assert_eq!(super::APP_ID, "com.localsound.app");
        assert_eq!(super::APP_ID, format!("com.{}.app", localsound_ui_egui::UPDATE_APP.id));
    }

    #[test]
    fn the_title_is_sent_only_when_it_changes() {
        let ctx = egui::Context::default();
        let titles = |title: &str| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| set_title(ui.ctx(), title.to_string()));
            out.textures_delta.clear();
            out.viewport_output.values().flat_map(|v| &v.commands).filter(|c| matches!(c, egui::ViewportCommand::Title(_))).count()
        };
        assert_eq!(titles("Song — Local Sound"), 1);
        assert_eq!(titles("Song — Local Sound"), 0);
        assert_eq!(titles("Song * — Local Sound"), 1);
    }
}
