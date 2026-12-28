//! No test reaches what belongs to the person at the computer: the speakers and the microphone, the update folders
//! and their window lock, the settings, the log, the token files, the clipboard, the system's dialogs and browser.
//! The app is born without them and only `main` turns them on; the sources are read here, so that a test, or a
//! constructor, that starts to reach one fails.

use std::path::{Path, PathBuf};

const MAIN: &str = "apps/localsound/src/main.rs";

/// A source file of the workspace's own crates: its path from the root, with `/`, and its text.
struct Source {
    path: String,
    text: String,
}

impl Source {
    /// The parts only tests compile: the whole file in a test folder or a test module's file, else what follows the
    /// first `#[cfg(test)]` that opens a module.
    fn tests(&self) -> &str {
        let name = self.path.rsplit('/').next().unwrap_or_default();
        if self.path.contains("/tests/") || name == "tests.rs" || name.ends_with("_tests.rs") {
            return &self.text;
        }
        let inline = self.text.match_indices("#[cfg(").find(|(at, _)| {
            let mut lines = self.text[*at..].lines();
            let test = lines.next().is_some_and(|l| l.contains("test"));
            test && lines.find(|l| !l.starts_with("#[")).is_some_and(|l| l.starts_with("mod ") && l.ends_with('{'))
        });
        inline.map_or("", |(at, _)| &self.text[at..])
    }
}

fn sources() -> Vec<Source> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut folders: Vec<PathBuf> = ["apps", "crates"].iter().map(|d| root.join(d)).collect();
    let mut found = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
                let path = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                // This file names everything it looks for.
                if !path.ends_with("/system_tests.rs") {
                    found.push(Source { path, text });
                }
            }
        }
    }
    assert!(found.len() > 200, "only {} sources read", found.len());
    found
}

/// The lines of code (not comments) of `text` with `what` in them.
fn lines_with<'a>(text: &'a str, what: &str) -> Vec<&'a str> {
    text.lines().map(str::trim).filter(|l| !l.starts_with("//") && l.contains(what)).collect()
}

/// The files with `what` in their code, once each.
fn files_with(sources: &[Source], what: &str) -> Vec<String> {
    let mut files: Vec<String> = sources.iter().filter(|s| !lines_with(&s.text, what).is_empty()).map(|s| s.path.clone()).collect();
    files.sort();
    files
}

/// What the app is born without is on in the real one, and nowhere else.
#[test]
fn only_main_turns_on_what_the_app_asks_of_the_system() {
    let all = sources();
    for on in [".connect_updater()", ".set_system_fonts(", "ask_the_desktop();", "craft_desktop_theme::follow(", "home_dir()", "services()"] {
        assert_eq!(files_with(&all, on), [MAIN], "{on}");
    }
    assert_eq!(files_with(&all, "Updater::new("), ["crates/ui-egui/src/updates_ui.rs"]);
}

/// Sound in and out: a test's player is a silent clock and its recorder is fed by the test.
#[test]
fn no_test_opens_a_sound_device() {
    let all = sources();
    let devices = "crates/playback/src/devices.rs";
    let playback = ["crates/playback/src/lib.rs", "crates/playback/src/record.rs"];
    assert_eq!(files_with(&all, "Devices::System"), [MAIN, devices, playback[0], playback[1]]);
    // Another name for it would get past the line above.
    let renamed: Vec<String> = ["Devices::*", "Devices::{", "Devices as ", "System as "].iter().flat_map(|what| files_with(&all, what)).collect();
    assert!(renamed.is_empty(), "the devices under another name in {renamed:?}");
    for path in playback {
        let source = all.iter().find(|s| s.path == path).unwrap();
        assert!(lines_with(source.tests(), "Devices::System").is_empty(), "{path}");
    }
    // The tests that do ask the drivers wait for someone who runs them on purpose.
    let source = all.iter().find(|s| s.path == devices).unwrap();
    for test in source.tests().split("\n    #[test]\n").skip(1) {
        let asks = ["Devices::System", "default_host()", "host(&"].iter().any(|what| !lines_with(test, what).is_empty());
        assert!(!asks || test.contains("#[ignore = "), "a test asks the audio drivers:\n{test}");
    }
    let mut hosts = files_with(&all, "cpal::default_host()").into_iter().chain(files_with(&all, "cpal::host_from_id("));
    assert!(hosts.all(|f| f == devices), "only {devices} opens an audio system");
}

#[test]
fn the_tests_leave_the_users_folders_and_desktop_alone() {
    /// What only the running app may call.
    const REACHES: [&str; 12] = [
        "Env::read()",
        "load_prefs(",
        "save_prefs(",
        "open_log(",
        "refuse_start(",
        "refuse_arguments(",
        "TokenDir::for_user(",
        "TokenSource::for_user(",
        "Clipboard::new(",
        "FileDialog::new(",
        "MessageDialog::new(",
        "remote::reach_app(",
    ];
    let mut reached = Vec::new();
    for source in sources() {
        for what in REACHES {
            // A test that reads `main.rs` as text names these inside quotes.
            let calls = lines_with(source.tests(), what).into_iter().filter(|l| !l.contains(&format!("\"{what}")));
            reached.extend(calls.map(|l| format!("{}: {l}", source.path)));
        }
    }
    assert!(reached.is_empty(), "{}", reached.join("\n"));
}

#[test]
fn the_systems_dialogs_stay_in_the_app() {
    let all = sources();
    // The message of a start that failed, too.
    assert_eq!(files_with(&all, "rfd::"), [MAIN, "apps/localsound/src/startup.rs"]);
    for other in ["arboard::", "webbrowser::", "open::that"] {
        assert_eq!(files_with(&all, other), [""; 0], "{other}");
    }
}

/// Each test that starts a program says what it must not see, in one place for each program.
#[test]
fn the_programs_are_started_without_the_users_settings() {
    let all = sources();
    let cli = "apps/localsound-cli/tests/it/";
    let helpers = [
        ("CARGO_BIN_EXE_localsound\"", ["launch_flags.rs", "opengl_probe_copy.rs"].map(|f| format!("apps/localsound/tests/{f}")).to_vec()),
        ("CARGO_BIN_EXE_localsound-cli\"", ["behaviour.rs", "connect.rs", "program.rs"].map(|f| format!("{cli}{f}")).to_vec()),
    ];
    for (program, files) in helpers {
        assert_eq!(files_with(&all, program), files, "start it with that file's function");
        for file in files {
            let source = all.iter().find(|s| s.path == file).unwrap();
            assert_eq!(lines_with(&source.text, program).len(), 1, "{file}: one function starts the program");
            let no_settings = ["LOCALSOUND_NO_PREFS", "LOCALSOUND_CONFIG_DIR"].iter().any(|v| source.text.contains(v));
            assert!(no_settings, "{file}: without the settings");
            assert!(source.text.contains(".isolate(") || source.text.contains("\"USERPROFILE\""), "{file}: with a user folder of its own");
        }
    }
}

/// A name in the system's temporary folder is shared by every run, or stays there after it.
#[test]
fn the_tests_write_only_in_folders_of_their_own() {
    // The last only compares the path as text: nothing is made there.
    let may = ["crates/testkit/src/lib.rs", "crates/engine/src/io/session.rs"];
    let shared: Vec<String> = sources()
        .iter()
        .filter(|s| !may.contains(&s.path.as_str()))
        .flat_map(|s| lines_with(s.tests(), "temp_dir()").into_iter().map(|l| format!("{}: {l}", s.path)).collect::<Vec<_>>())
        .collect();
    assert!(shared.is_empty(), "use `localsound_testkit::scratch`:\n{}", shared.join("\n"));
}
