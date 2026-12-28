//! What stops `localsound` before a window exists: an unknown option, a port or a token that can't be
//! used, a port another program has. The window itself is never opened here; a regression that got
//! that far is killed. Every run that would otherwise go on names a port the test holds: an app that
//! let the error pass would stop there, not open its window. (On Linux a launch that passes parsing
//! also ends by itself: it is given no display.)
//!
//! The binary runs with its user folders and its settings inside a `TestTokenDir`, and without the
//! user's `LOCALSOUND_*` variables.

use std::net::TcpListener;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use craft_mcp::control_auth::ChannelName;
use craft_mcp::control_auth::testing::TestTokenDir;

const PORT: &str = "LOCALSOUND_CONTROL_PORT";
const TOKEN: &str = "LOCALSOUND_CONTROL_TOKEN";

/// A token as a user would choose one: no output may repeat it.
const CHOSEN: &str = "a-token-the-user-chose-0123456789";

fn channel() -> ChannelName {
    ChannelName::new("localsound").unwrap()
}

/// The app with `args`, its user folders and settings inside `tmp`, and no audio device.
fn app(tmp: &TestTokenDir, env: &[(&str, &str)], args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_localsound"));
    tmp.isolate(&mut cmd, &channel());
    for folder in ["APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME"] {
        cmd.env(folder, tmp.path().join("home").join(folder));
    }
    for variable in [PORT, "RUST_LOG", "DISPLAY", "WAYLAND_DISPLAY"] {
        cmd.env_remove(variable);
    }
    cmd.arg("--no-audio")
        .args(args)
        .current_dir(tmp.path())
        .env("LOCALSOUND_NO_PREFS", "1")
        .env("LOCALSOUND_CONFIG_DIR", tmp.path().join("config"))
        .envs(env.iter().copied());
    cmd
}

/// Run `cmd`, which must end by itself, before the window, within 20 s.
fn ends(cmd: &mut Command) -> Output {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("still running: it went on towards the window");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}

/// Run `cmd`, which must end with an error before the window; its standard error.
fn fails(cmd: &mut Command) -> String {
    let Output { status, stdout, stderr } = ends(cmd);
    let stderr = String::from_utf8_lossy(&stderr).into_owned();
    assert_eq!(status.code(), Some(2), "{stderr}");
    assert!(stdout.is_empty(), "{stdout:?}");
    stderr
}

/// [`fails`] with preferences, and so with a log file, in `tmp`; what the log says at the end.
fn fails_with_log(tmp: &TestTokenDir, cmd: &mut Command) -> (String, String) {
    let stderr = fails(cmd.env_remove("LOCALSOUND_NO_PREFS"));
    (stderr, std::fs::read_to_string(tmp.path().join("config/logs/localsound.log")).unwrap_or_default())
}

/// A port of the test's, held so that the app can't open its channel there (and so never gets to
/// the window).
fn held_port() -> (TcpListener, String) {
    let held = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port().to_string();
    (held, port)
}

/// `text` followed by what is not valid Unicode: an argument `std::env::args` would panic on, printing it.
fn not_text(text: &str) -> std::ffi::OsString {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        std::ffi::OsString::from_wide(&text.encode_utf16().chain([0xd800]).collect::<Vec<_>>())
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec([text.as_bytes(), &[0xff]].concat())
    }
}

#[test]
fn a_bad_variable_is_a_usage_error_naming_it_and_not_its_value() {
    let tmp = TestTokenDir::new("bad-variable").unwrap();
    let stderr = fails(&mut app(&tmp, &[(PORT, CHOSEN)], &[]));
    assert!(!stderr.contains(CHOSEN), "the value is repeated");
    assert!(stderr.starts_with("error: invalid value for 'LOCALSOUND_CONTROL_PORT': expected a port, 0-65535, or host:port"), "{stderr}");
}

#[test]
fn a_taken_port_stops_the_app_before_the_window() {
    let tmp = TestTokenDir::new("taken").unwrap();
    let (held, port) = held_port();
    let failed = format!("failed to bind 127.0.0.1:{port}");
    let stderr = fails(&mut app(&tmp, &[], &["--control", &port]));
    assert!(stderr.contains(&failed), "{stderr}");
    let file = tmp.child_tokens(&channel()).file_for_port(held.local_addr().unwrap().port());
    assert!(!file.exists(), "no token is written for a port it doesn't have");
    // The same for a port from the variable, which may name this machine.
    for value in [port.clone(), format!("127.0.0.1:{port}"), format!("localhost:{port}")] {
        let stderr = fails(&mut app(&tmp, &[(PORT, &value)], &[]));
        assert!(stderr.contains(&failed), "{stderr}");
    }
}

#[test]
fn a_taken_port_is_said_once_on_standard_error_and_once_in_the_log() {
    let tmp = TestTokenDir::new("once").unwrap();
    let (_held, port) = held_port();
    let failed = format!("failed to bind 127.0.0.1:{port}");
    let (stderr, log) = fails_with_log(&tmp, &mut app(&tmp, &[], &["--control", &port]));
    assert_eq!(stderr.matches(&failed).count(), 1, "{stderr}");
    assert_eq!(log.matches(&failed).count(), 1, "{log}");
}

/// An option the app doesn't know stops it before the channel and the window. Only its name is said,
/// however the value is stuck to it: that may be a token.
#[test]
fn an_unknown_option_stops_the_app_naming_only_the_option() {
    let (_held, port) = held_port();
    let stuck = |option: &str, by: &str| [format!("{option}{by}{CHOSEN}")];
    let options = [
        (stuck("--control-tokn", "=").to_vec(), "--control-tokn"),
        (vec!["--control-tokn".into(), CHOSEN.into()], "--control-tokn"),
        // One argument, as a shell or a client's `args` list makes of a quoted pair.
        (stuck("--control-token", " ").to_vec(), "--control-token"),
        (stuck("--control-token", ":").to_vec(), "--control-token"),
        (stuck("--control-token", "\t").to_vec(), "--control-token"),
        (stuck("--control-token", "\n").to_vec(), "--control-token"),
        (stuck("-control-token", " ").to_vec(), "-c"),
    ];
    let (by_flag, by_variable) = (["--control", port.as_str()], [(PORT, port.as_str())]);
    for (before, env) in [(&by_flag[..], &[][..]), (&[], &by_variable)] {
        for (option, named) in &options {
            let tmp = TestTokenDir::new("unknown").unwrap();
            let (stderr, log) = fails_with_log(&tmp, app(&tmp, env, before).args(option));
            for said in [&stderr, &log] {
                assert!(!said.contains(CHOSEN), "the value is repeated");
                assert_eq!(said.matches(&format!("unexpected argument '{named}' found")).count(), 1, "{said}");
                assert!(!said.contains("failed to bind"), "{said}");
            }
        }
    }
}

#[test]
fn help_and_version_win_over_a_mistake_and_leave_no_log() {
    let tmp = TestTokenDir::new("help").unwrap();
    for (last, says) in [("--help", "Usage: localsound"), ("--version", "localsound ")] {
        let mut cmd = app(&tmp, &[], &["--control-tokn", CHOSEN, "--control-token", "short", last]);
        let out = ends(cmd.env_remove("LOCALSOUND_NO_PREFS"));
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(out.status.success() && out.stderr.is_empty(), "{last}");
        assert!(stdout.contains(says) && !stdout.contains(CHOSEN), "{stdout}");
    }
    assert!(!tmp.path().join("config").exists());
}

/// The help never shows what a variable holds.
#[test]
fn help_names_the_variables_without_their_values() {
    let tmp = TestTokenDir::new("help-values").unwrap();
    let out = ends(&mut app(&tmp, &[(PORT, CHOSEN), (TOKEN, CHOSEN)], &["--help"]));
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains(PORT) && stdout.contains(TOKEN), "{stdout}");
    assert!(!stdout.contains(CHOSEN) && out.stderr.is_empty(), "a value is shown");
}

/// It may be a token: the app stops before anything opens, without repeating it.
#[test]
fn a_token_that_is_not_text_stops_the_app_without_being_repeated() {
    let tmp = TestTokenDir::new("not-text").unwrap();
    let (_held, port) = held_port();
    let (stderr, log) = fails_with_log(&tmp, app(&tmp, &[], &["--control", &port, "--control-token"]).arg(not_text(CHOSEN)));
    for said in [&stderr, &log] {
        assert!(!said.contains(CHOSEN), "the value is repeated");
        assert!(said.contains("invalid UTF-8") && !said.contains("failed to bind"), "{said}");
    }
}

#[test]
fn the_token_file_option_is_the_clients() {
    let tmp = TestTokenDir::new("token-file").unwrap();
    let (_held, port) = held_port();
    let stderr = fails(&mut app(&tmp, &[], &["--control", &port, "--control-token-file", CHOSEN]));
    assert!(stderr.contains("localsound-cli") && !stderr.contains(CHOSEN), "{stderr}");
}

/// The token is looked at before the port: a regression would stop at the port, never open the
/// window.
#[test]
fn a_bad_token_in_the_variable_stops_the_app_before_the_window() {
    let tmp = TestTokenDir::new("bad-token-variable").unwrap();
    let (_held, port) = held_port();
    let (stderr, log) = fails_with_log(&tmp, &mut app(&tmp, &[(TOKEN, "bad-value")], &["--control", &port]));
    for said in [&stderr, &log] {
        assert!(!said.contains("bad-value"), "the value is repeated");
        assert_eq!(said.matches("LOCALSOUND_CONTROL_TOKEN").count(), 1, "{said}");
        assert!(said.contains("stays closed"), "{said}");
    }
}

#[test]
fn a_bad_token_in_the_flag_stops_the_app_before_the_window() {
    let tmp = TestTokenDir::new("bad-token-flag").unwrap();
    let (_held, port) = held_port();
    let stderr = fails(&mut app(&tmp, &[], &["--control", &port, "--control-token", "bad-value"]));
    assert!(!stderr.contains("bad-value"), "the value is repeated");
    assert!(stderr.contains("--control-token: the control token must have"), "{stderr}");
}

/// A variable that names another machine opens no channel, with a warning; a token given for the
/// channel then has none to protect, and the app says so instead of opening.
#[test]
fn a_token_without_a_channel_stops_the_app() {
    let tmp = TestTokenDir::new("no-channel").unwrap();
    let stderr = fails(&mut app(&tmp, &[(PORT, "10.0.0.5:7979")], &["--control-token", CHOSEN]));
    assert!(stderr.contains("LOCALSOUND_CONTROL_PORT names another host, so no control server starts"), "{stderr}");
    assert!(stderr.contains("--control-token needs --control"), "{stderr}");
    assert!(!stderr.contains("10.0.0.5") && !stderr.contains(CHOSEN), "a value is repeated");
}

/// Without a display the window can't open, so these launches pass parsing and then end.
#[cfg(all(unix, not(target_os = "macos")))]
mod without_a_display {
    use super::*;

    #[test]
    fn a_blank_variable_is_unset() {
        let tmp = TestTokenDir::new("blank").unwrap();
        let out = ends(&mut app(&tmp, &[(PORT, "  ")], &[]));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_ne!(out.status.code(), Some(2), "{stderr}");
        assert!(!stderr.contains(PORT) && out.stdout.is_empty(), "{stderr}");
    }

    /// The channel opens before the window, says its real port on standard output, and is gone, file
    /// included, when the app ends.
    #[test]
    fn a_free_port_is_announced_and_its_token_goes_with_the_app() {
        let tmp = TestTokenDir::new("free").unwrap();
        let out = ends(&mut app(&tmp, &[(PORT, "127.0.0.1:0")], &[]));
        let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert_ne!(out.status.code(), Some(2), "{stderr}");
        let port: u16 = stdout.trim().strip_prefix("LOCALSOUND_CONTROL_PORT=").unwrap().parse().unwrap();
        let file = tmp.child_tokens(&channel()).file_for_port(port);
        assert!(stderr.contains(&file.display().to_string()), "{stderr}");
        assert!(!file.exists());
    }

    /// The app opens, with a warning and no control server.
    /// Not a failure of the graphics, which `Launch` tells by itself: the app says it, whatever the log is set to.
    #[test]
    fn why_the_window_did_not_open_is_said_once_even_with_the_log_off() {
        for filter in ["", "off", "localsound=off", "warn"] {
            let tmp = TestTokenDir::new("no-display").unwrap();
            let out = ends(app(&tmp, &[("RUST_LOG", filter)], &[]).env_remove("LOCALSOUND_NO_PREFS"));
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(1), "{filter:?}: {stderr}");
            let log = std::fs::read_to_string(tmp.path().join("config/logs/localsound.log")).unwrap();
            for said in [&*stderr, &*log] {
                assert_eq!(said.matches("Local Sound could not start: ").count(), 1, "{filter:?}: {said}");
            }
        }
    }

    #[test]
    fn another_host_in_the_variable_is_ignored() {
        let tmp = TestTokenDir::new("another-host").unwrap();
        let out = ends(&mut app(&tmp, &[(PORT, "10.0.0.5:7979")], &[]));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_ne!(out.status.code(), Some(2), "{stderr}");
        assert!(stderr.contains("LOCALSOUND_CONTROL_PORT names another host, so no control server starts"), "{stderr}");
        assert!(!stderr.contains("10.0.0.5"), "the value is repeated");
    }
}
