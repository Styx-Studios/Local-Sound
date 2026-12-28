//! Opening the window, and telling the person why it did not open when there is no window to say it in.
//!
//! The Windows build has no console: an app opened from the Explorer or the Start menu that failed to start just
//! wasn't there. The reason goes to a message box then, and to the log. Whoever reads standard error (a terminal, a
//! script, a program that drives the app through its control channel) gets it there, and never a box that nobody
//! would close.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use craft_platform::graphics::{Launch, OpenGlProbe};

use crate::logging::AppLogger;

const APP: &str = "Local Sound";

/// How the window opens. On Windows: DirectX 12 with FXC, never Vulkan, OpenGL only where DirectX 12 has no usable
/// GPU and its driver loads in a copy of the app, and a second start when the first finds no graphics. When nothing
/// opens, a message says so. The record of the start's graphics goes to `settings`, the app's settings folder.
pub(crate) fn opening(opengl: OpenGlProbe, settings: Option<&Path>, automated: bool) -> Launch {
    // A relative folder would leave the file wherever the app was started from.
    let record = settings.filter(|folder| folder.is_absolute()).map(|folder| folder.join("graphics.log"));
    Launch::new(APP).probe_opengl(opengl).automated(automated).record_in(record)
}

/// Whether a person without a console gets a message box: only Windows has a program without one, `stderr_lost`, and
/// a program that drives the app (`automated`) reads the exit code.
fn in_a_box(windows: bool, stderr_lost: bool, automated: bool) -> bool {
    windows && stderr_lost && !automated
}

/// Whether nobody can read standard error: no handle at all, or the null device. A terminal, a file and a pipe have
/// somebody at the other end. (`craft_platform` tells the same way, and keeps it to itself.)
#[cfg(windows)]
fn stderr_lost() -> bool {
    use std::io::IsTerminal as _;
    if std::io::stderr().is_terminal() {
        return false;
    }
    winapi_util::file::typ(winapi_util::HandleRef::stderr()).map_or(true, |kind| kind.is_unknown() || kind.is_char())
}

#[cfg(not(windows))]
fn stderr_lost() -> bool {
    false
}

/// Who hears of a start that failed.
#[derive(Clone, Debug, Default)]
pub(crate) struct Audience {
    /// A program drives the app: nobody would close a box.
    pub(crate) automated: bool,
    /// The log file of this start, when it has one.
    pub(crate) log: Option<PathBuf>,
}

impl Audience {
    /// The app refuses to start. The caller says `why` on standard error and in the log; it never holds what may be a
    /// token.
    pub(crate) fn refused(&self, why: &str) {
        self.tell(|| (format!("{APP} could not start"), sentence(why)));
    }

    /// The window stopped with an error, or never opened for a reason that is not the graphics (those, [`Launch`]
    /// tells itself). `logger` is this app's, when it could be installed.
    pub(crate) fn ended(&self, logger: Option<&AppLogger>, opened: bool, why: &str) {
        let what = if opened { "stopped" } else { "could not start" };
        if log::log_enabled!(log::Level::Error) {
            // On standard error and in the log file.
            log::error!("{APP} {what}: {why}");
        } else {
            // `RUST_LOG=off` quiets the log, not the reason the app isn't there.
            if let Some(logger) = logger {
                logger.error_in_file(&format!("{APP} {what}: {why}"));
            }
            // Not `eprintln!`, which panics when standard error is a closed pipe.
            let _ = writeln!(std::io::stderr(), "{APP} {what}: {why}");
        }
        self.tell(|| (format!("{APP} {what}"), with_log(&sentence(why), self.log.as_deref())));
    }

    fn tell(&self, message: impl FnOnce() -> (String, String)) {
        if in_a_box(cfg!(windows), stderr_lost(), self.automated) {
            show(message());
        }
    }
}

/// `why` with its first letter in upper case, as a message begins.
fn sentence(why: &str) -> String {
    let mut letters = why.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

fn with_log(body: &str, log: Option<&Path>) -> String {
    log.map_or_else(|| body.to_owned(), |log| format!("{body}\n\nThe details are in this file:\n{}", log.display()))
}

#[cfg(windows)]
fn show((title, body): (String, String)) {
    // The one button closes it: there is no answer to look at.
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title)
        .set_description(body)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

/// Never reached: [`in_a_box`] gives the box to Windows alone.
#[cfg(not(windows))]
fn show((title, body): (String, String)) {
    log::error!("{title}: {body}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_platform::graphics::{Dx12Adapter, Platform, answer_opengl_probe, configure_for, main_answers_first};
    use eframe::egui_wgpu::WgpuSetup;
    use eframe::wgpu::{Backends, DeviceType, Dx12Compiler};

    #[test]
    fn main_answers_the_opengl_probe_first() {
        assert_eq!(main_answers_first(include_str!("main.rs")), Ok(()));
    }

    #[test]
    fn the_window_opens_with_the_probe_the_record_and_who_reads_the_failure() {
        let settings = std::env::current_dir().unwrap().join("settings");
        let shown = |settings: Option<&Path>, automated| format!("{:?}", opening(answer_opengl_probe(), settings, automated));
        let person = shown(Some(&settings), false);
        for part in ["Local Sound", "graphics.log", "opengl: Some(OpenGlProbe", "automated: false"] {
            assert!(person.contains(part), "{part}: {person}");
        }
        assert!(shown(Some(&settings), true).contains("automated: true"));
        for nowhere in [None, Some(Path::new("settings"))] {
            assert!(shown(nowhere, false).contains("record: None"), "a record left wherever the app was started from");
        }
    }

    /// What Windows gets from the choice of the person and the DirectX 12 adapters found. Nothing is opened.
    fn windows(asked: Option<Backends>, compiler: Option<Dx12Compiler>, found: &[(DeviceType, bool)]) -> (Backends, Dx12Compiler) {
        let mut options = eframe::NativeOptions::default();
        if let WgpuSetup::CreateNew(create) = &mut options.wgpu_options.wgpu_setup {
            // Auto can find an unrelated DXC without its matching DXIL runtime (issue #185).
            create.instance_descriptor.backend_options.dx12.shader_compiler = Dx12Compiler::Auto;
            assert!(create.instance_descriptor.backends.contains(Backends::GL), "eframe's own default loads OpenGL as well");
        }
        let found = found.iter().map(|&(device_type, meets_limits)| Dx12Adapter { device_type, meets_limits }).collect();
        configure_for(&mut options, Platform::Windows { dx12_graphics: true }, asked, compiler, |_| found);
        let WgpuSetup::CreateNew(create) = options.wgpu_options.wgpu_setup else { panic!("default options create an instance") };
        (create.instance_descriptor.backends, create.instance_descriptor.backend_options.dx12.shader_compiler)
    }

    #[test]
    fn windows_draws_with_directx_12_and_fxc_without_loading_opengl() {
        for gpu in [DeviceType::IntegratedGpu, DeviceType::DiscreteGpu] {
            let (backends, compiler) = windows(None, None, &[(gpu, true), (DeviceType::Cpu, true)]);
            assert_eq!(backends, Backends::DX12);
            assert!(matches!(compiler, Dx12Compiler::Fxc), "{compiler:?}");
        }
        assert!(windows(None, None, &[(DeviceType::Cpu, true)]).0.contains(Backends::GL), "without a GPU for DirectX 12, OpenGL's");
    }

    #[test]
    fn the_persons_choice_of_graphics_is_kept() {
        let gpu = [(DeviceType::DiscreteGpu, true)];
        for backends in [Backends::VULKAN, Backends::GL, Backends::DX12, Backends::VULKAN | Backends::DX12] {
            assert_eq!(windows(Some(backends), None, &gpu).0, backends);
        }
        assert!(matches!(windows(None, Some(Dx12Compiler::Auto), &gpu).1, Dx12Compiler::Auto));
        let own = Dx12Compiler::DynamicDxc { dxc_path: "custom/dxcompiler.dll".into() };
        let Dx12Compiler::DynamicDxc { dxc_path } = windows(None, Some(own), &gpu).1 else { panic!("the compiler was replaced") };
        assert_eq!(dxc_path, "custom/dxcompiler.dll");
    }

    #[test]
    fn only_a_person_without_a_console_gets_the_box() {
        assert!(in_a_box(true, true, false));
        assert!(!in_a_box(true, false, false), "a terminal, a file or a pipe shows it");
        assert!(!in_a_box(true, true, true), "nobody would close it");
        assert!(!in_a_box(false, true, false));
    }

    #[test]
    fn the_message_is_a_sentence_and_says_where_the_rest_is() {
        assert_eq!(sentence("unexpected argument '--x' found"), "Unexpected argument '--x' found");
        assert_eq!(sentence(""), "");
        assert_eq!(with_log("Why.", None), "Why.");
        assert_eq!(with_log("Why.", Some(Path::new("a.log"))), "Why.\n\nThe details are in this file:\na.log");
    }
}
