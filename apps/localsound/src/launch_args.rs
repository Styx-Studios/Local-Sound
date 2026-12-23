//! The desktop app's command line, as clap types: `localsound --help` comes from these doc
//! comments, so the help and the parser can't disagree. Anything they don't declare is a usage
//! error naming it (exit status 2), as is a bad `--control` or `LOCALSOUND_CONTROL_PORT`. A file
//! whose name starts with `-` goes after `--`. Another host's `host:port` is a usage error from
//! `--control` and ignored from the variable ([`control_port`]).
//!
//! The control flag is `localsound-automation`'s, shared with `localsound-cli`.

use std::ffi::OsString;
use std::path::PathBuf;

use clap::builder::StyledStr;
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::parser::ValueSource;
use clap::{Command, CommandFactory, FromArgMatches, Parser};
use localsound_automation::ControlTarget;
use localsound_automation::args::{ControlServerArgs, blank_env_is_unset, name_env_vars};

/// Opens Local Sound with the given files
#[derive(Parser)]
#[command(name = "localsound", version = localsound_automation::args::long_version(), after_help = crate::env::help())]
pub(crate) struct LaunchArgs {
    /// Sessions, audio and MIDI files to open. Put `--` before a name that starts with `-`
    pub(crate) files: Vec<PathBuf>,
    /// Start with the demo session
    #[arg(long, visible_alias = "sample")]
    pub(crate) demo: bool,
    /// Don't open an audio device
    #[arg(long)]
    pub(crate) no_audio: bool,
    #[command(flatten)]
    control: ControlServerArgs,
    /// The port the control server starts on, from `control` ([`control_port`]).
    #[arg(skip)]
    pub(crate) control_port: Option<u16>,
}

/// The command line, where an empty or blank variable counts as unset.
pub(crate) fn command() -> Command {
    LaunchArgs::command().mut_args(blank_env_is_unset)
}

/// Parses the launch arguments (without the program name) with `cmd`, from [`command`]. macOS
/// passes a process serial number (`-psn_…`) when an app is started from Finder on old versions:
/// it is dropped first, unless it comes after `--`. A bad value from a variable is a usage error
/// naming the variable.
pub(crate) fn parse(mut cmd: Command, args: impl IntoIterator<Item = OsString>) -> Result<LaunchArgs, clap::Error> {
    let mut options = true;
    let args: Vec<OsString> = args
        .into_iter()
        .filter(|a| {
            options &= a != "--";
            !(options && a.to_str().is_some_and(|s| s.starts_with("-psn_")))
        })
        .collect();
    let argv = std::iter::once(OsString::from("localsound")).chain(args.iter().cloned());
    let matches = cmd.try_get_matches_from_mut(argv).map_err(|e| name_env_vars(e, &cmd, &args))?;
    let mut launch = LaunchArgs::from_arg_matches(&matches)?;
    launch.control_port = control_port(launch.control.control.take(), matches.value_source("control")).map_err(|e| e.into_clap(&mut cmd))?;
    Ok(launch)
}

/// The port the control server starts on, from `--control` or `LOCALSOUND_CONTROL_PORT`
/// (`source`). The server listens on 127.0.0.1 only, so it can't serve another host's
/// `host:port`. From the flag that is a usage error. The variable is `localsound-cli app`'s too and
/// may point it at another machine, so from there it is ignored with a warning and the app opens
/// without a control server.
fn control_port(value: Option<ControlTarget>, source: Option<ValueSource>) -> Result<Option<u16>, RemoteHost> {
    match value {
        None => Ok(None),
        Some(target) if target.is_loopback() => Ok(Some(target.port)),
        Some(target) if source == Some(ValueSource::EnvVariable) => {
            log::warn!("LOCALSOUND_CONTROL_PORT={target} names another host, so no control server starts: it listens on 127.0.0.1 only");
            Ok(None)
        }
        Some(target) => Err(RemoteHost(target)),
    }
}

/// A `--control` `host:port` naming another host.
#[derive(Debug, PartialEq)]
struct RemoteHost(ControlTarget);

impl RemoteHost {
    /// clap's invalid-value error for `--control`, with the reason as a tip.
    fn into_clap(self, cmd: &mut Command) -> clap::Error {
        let flag = cmd.get_arguments().find(|a| a.get_id() == "control").map_or_else(|| "--control".to_owned(), ToString::to_string);
        let tip =
            StyledStr::from("the control server listens on 127.0.0.1 only: give a port, or host:port with a loopback host (127.0.0.1, localhost)");
        let mut error = clap::Error::new(ErrorKind::ValueValidation).with_cmd(cmd);
        error.insert(ContextKind::InvalidArg, ContextValue::String(flag));
        error.insert(ContextKind::InvalidValue, ContextValue::String(self.0.to_string()));
        error.insert(ContextKind::Suggested, ContextValue::StyledStrs(vec![tip]));
        error.insert(ContextKind::Usage, ContextValue::StyledStr(cmd.render_usage()));
        error
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::error::ErrorKind;

    /// Parse without the variable, so one exported where the tests run can't change them (the
    /// process tests in `tests/launch_flags.rs` cover it).
    fn parse_args(args: &[&str]) -> Result<LaunchArgs, clap::Error> {
        parse(command().mut_args(|a| a.env(None::<&str>)), args.iter().map(OsString::from))
    }

    fn usage_error(args: &[&str]) -> String {
        let Err(e) = parse_args(args) else { panic!("{args:?} parsed") };
        assert_eq!(e.exit_code(), 2, "{args:?}: {e}");
        e.to_string()
    }

    #[test]
    fn command_is_consistent() {
        command().debug_assert();
    }

    #[test]
    fn flags_and_files_are_parsed() {
        let a = parse_args(&["--demo", "--no-audio", "--control", "50494", "a.localsound", "b.wav"]).unwrap();
        assert!(a.demo && a.no_audio);
        assert_eq!(a.control_port, Some(50494));
        assert_eq!(a.files, [PathBuf::from("a.localsound"), PathBuf::from("b.wav")]);
        assert!(parse_args(&["--sample"]).unwrap().demo);
        let none = parse_args(&[]).unwrap();
        assert!(!none.demo && !none.no_audio && none.control_port.is_none() && none.files.is_empty());
    }

    #[test]
    fn version_and_help_stop_parsing() {
        for flag in ["--version", "-V"] {
            let e = parse_args(&[flag, "--control"]).err().unwrap();
            assert_eq!((e.kind(), e.exit_code()), (ErrorKind::DisplayVersion, 0));
            assert_eq!(e.to_string(), format!("localsound {}\n", localsound_automation::args::long_version()));
        }
        let e = parse_args(&["-h", "--bogus"]).err().unwrap();
        assert_eq!((e.kind(), e.exit_code()), (ErrorKind::DisplayHelp, 0));
        let help = e.to_string();
        for text in ["--demo", "--sample", "--no-audio", "--control <PORT>", "--control-token <TOKEN>"] {
            assert!(help.contains(text), "{text}: {help}");
        }
        let help = command().render_help().to_string();
        assert!(help.contains("[env: LOCALSOUND_CONTROL_PORT]"), "the variable's name, never its value: {help}");
        for var in [
            "LOCALSOUND_CONTROL_TOKEN",
            "LOCALSOUND_CONFIG_DIR",
            "LOCALSOUND_NO_PREFS",
            "LOCALSOUND_NO_SYSTEM_FONTS",
            "LOCALSOUND_WAYLAND",
            "RUST_LOG",
        ] {
            assert!(help.contains(&format!("\n  {var} ")), "{var}: {help}");
        }
    }

    #[test]
    fn help_and_version_win_over_a_mistake_before_them() {
        for mistake in [&["--bogus"][..], &["--control", "nope"], &["--control-token", "short"], &["--control-token"], &["--control-token-file", "f"]]
        {
            for (flag, kind) in [("--help", ErrorKind::DisplayHelp), ("-V", ErrorKind::DisplayVersion)] {
                let e = parse_args(&[mistake, &[flag]].concat()).err().unwrap();
                assert_eq!((e.kind(), e.exit_code()), (kind, 0), "{mistake:?} {flag}");
            }
        }
        // After `--` it is a file.
        assert!(usage_error(&["--bogus", "--", "--help"]).contains("--bogus"));
    }

    /// What stands in the port's place may be a token given to the wrong flag: the error names the flag
    /// and what it takes, never the value.
    #[test]
    fn a_bad_control_port_is_a_usage_error_naming_the_flag_and_not_the_value() {
        for bad in ["78787", "nope", "-1", "::1:7979", "10.0.0.5:7979", "[::1]:50494", CHOSEN] {
            for args in [&["--control", bad][..], &[&format!("--control={bad}")]] {
                let e = usage_error(args);
                assert!(e.starts_with("error: invalid value for '--control <PORT>': "), "{e}");
                assert!(!e.contains(bad), "the value is repeated");
                assert!(e.contains("\nUsage: localsound "), "{e}");
            }
        }
        assert!(usage_error(&["--control", "nope"]).contains("expected a port, 0-65535, or host:port"));
        // The control server binds 127.0.0.1, so `[::1]` is another host.
        for remote in ["10.0.0.5:7979", "[::1]:50494"] {
            assert!(usage_error(&["--control", remote]).contains("the control server listens on 127.0.0.1 only"), "{remote}");
        }
        assert!(usage_error(&["--control"]).contains("a value is required for '--control <PORT>'"));
        assert!(usage_error(&["--control", "--demo"]).contains("a value is required for '--control <PORT>'"));
    }

    const CHOSEN: &str = "a-token-the-user-chose-0123456789";

    #[test]
    fn the_control_token_is_taken_in_both_spellings() {
        let token = |args: &[&str]| parse_args(args).unwrap().control_token;
        let chosen = craft_mcp::control_auth::Token::parse(CHOSEN).ok();
        assert_eq!(token(&["--control", "0", "--control-token", CHOSEN]), chosen);
        assert_eq!(token(&[&format!("--control-token={CHOSEN}"), "--control", "0"]), chosen);
        // A token may begin with a dash: it is the value, not an option to complain about.
        assert!(token(&["--control", "0", "--control-token", "-token-that-begins-with-a-dash"]).is_some());
        assert_eq!(token(&["--control", "0"]), None);
    }

    #[test]
    fn a_control_token_that_cannot_be_used_is_a_usage_error_without_it() {
        for bad in ["bad-value", "bad\nvalue-with-a-control-character", "--bad-value-like-a-flag"] {
            let e = usage_error(&["--control", "0", "--control-token", bad]);
            assert!(e.contains("--control-token"), "{e}");
            assert!(!e.contains(bad) && !e.contains("bad-value"), "the value is repeated");
        }
        let twice = usage_error(&["--control", "0", "--control-token", CHOSEN, "--control-token", CHOSEN]);
        assert!(twice.contains("'--control-token <TOKEN>' cannot be used multiple times") && !twice.contains(CHOSEN), "{twice}");
        // Without a channel there is nothing the token could protect.
        let alone = usage_error(&["--control-token", CHOSEN]);
        assert!(alone.contains("--control-token needs --control") && !alone.contains(CHOSEN), "{alone}");
    }

    /// The token file is the client's option: the app says which are its own.
    #[test]
    fn the_token_file_option_is_the_clients() {
        for args in [&["--control-token-file", CHOSEN][..], &[&format!("--control-token-file={CHOSEN}")]] {
            let e = usage_error(args);
            for says in ["--control-token-file", "localsound-cli", "--control-token or LOCALSOUND_CONTROL_TOKEN"] {
                assert!(e.contains(says), "{e}");
            }
            assert!(!e.contains(CHOSEN), "the value is repeated");
        }
    }

    /// Text that isn't valid Unicode may be a token too: refused without being repeated. (A file name
    /// is kept as it is.)
    #[test]
    fn an_option_that_is_not_text_is_refused_without_its_value() {
        for (before, prefix) in [(Some("--control-token"), ""), (Some("--control"), ""), (None, "--control-token="), (None, "--control-tokn=")] {
            let args = before.into_iter().map(OsString::from).chain([not_text(&format!("{prefix}{CHOSEN}"))]);
            let Err(e) = parse(command().mut_args(|a| a.env(None::<&str>)), args) else { panic!("parsed") };
            assert_eq!(e.exit_code(), 2, "{before:?} {prefix}");
            assert!(!e.to_string().contains(CHOSEN), "the value is repeated");
        }
        // An option whose name isn't text.
        let Err(e) = parse(command().mut_args(|a| a.env(None::<&str>)), [not_text(&format!("--{CHOSEN}"))]) else { panic!("parsed") };
        assert!(!e.to_string().contains(CHOSEN), "the value is repeated");
        assert!(e.to_string().contains("argument 1 is not valid Unicode text"), "{e}");
    }

    /// `text` followed by what is not valid Unicode.
    fn not_text(text: &str) -> OsString {
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt as _;
            OsString::from_wide(&text.encode_utf16().chain([0xd800]).collect::<Vec<_>>())
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::ffi::OsStringExt as _;
            OsString::from_vec([text.as_bytes(), &[0xff]].concat())
        }
    }

    /// The variable may be exported for something else: the app then opens without a control server.
    #[test]
    fn another_host_is_ignored_only_from_the_variable() {
        let remote = || ControlTarget { host: Some("10.0.0.5".to_owned()), port: 7979 };
        assert_eq!(control_port(Some(remote()), Some(ValueSource::EnvVariable)), Ok(None));
        assert_eq!(control_port(Some(remote()), Some(ValueSource::CommandLine)), Err(RemoteHost));
        let local = ControlTarget { host: None, port: 7979 };
        assert_eq!(control_port(Some(local), Some(ValueSource::EnvVariable)), Ok(Some(7979)));
        assert_eq!(control_port(None, None), Ok(None));
    }

    /// The variable `localsound-cli app` reads may hold `host:port`: a loopback one gives its port.
    #[test]
    fn a_loopback_host_and_port_gives_its_port() {
        for value in ["127.0.0.1:50494", "localhost:50494"] {
            assert_eq!(parse_args(&["--control", value]).unwrap().control_port, Some(50494), "{value}");
        }
    }

    #[test]
    fn unknown_flags_and_repeats_are_usage_errors() {
        assert!(usage_error(&["--bogus"]).contains("unexpected argument '--bogus'"));
        assert!(usage_error(&["-x"]).contains("unexpected argument '-x'"));
        assert!(usage_error(&["--demo", "--demo"]).contains("cannot be used multiple times"));
    }

    /// Only the name of an unknown option is said, in every spelling: its value may be a token.
    #[test]
    fn an_unknown_flag_is_named_without_its_value() {
        let inline = |option: &str| format!("{option}={CHOSEN}");
        for (args, named) in [
            (&[inline("--control-tokn").as_str()][..], "'--control-tokn'"),
            (&["--control-tokn", CHOSEN], "'--control-tokn'"),
            (&[inline("--Control-Token").as_str()], "'--Control-Token'"),
            (&[inline("-control-token").as_str()], "'-c"),
            (&["-control-token", CHOSEN], "'-c"),
        ] {
            let e = usage_error(args);
            assert!(e.contains(&format!("unexpected argument {named}")), "{e}");
            assert!(!e.contains(CHOSEN), "the value is repeated");
        }
    }

    #[test]
    fn double_dash_ends_options() {
        let a = parse_args(&["a.wav", "--", "--demo", "-x"]).unwrap();
        assert!(!a.demo);
        assert_eq!(a.files, [PathBuf::from("a.wav"), PathBuf::from("--demo"), PathBuf::from("-x")]);
    }

    #[test]
    fn a_finder_process_serial_number_is_dropped() {
        assert_eq!(parse_args(&["-psn_0_12345", "a.wav"]).unwrap().files, [PathBuf::from("a.wav")]);
        assert_eq!(parse_args(&["--", "-psn_x.wav"]).unwrap().files, [PathBuf::from("-psn_x.wav")]);
    }

    /// A file name that isn't valid Unicode reaches `files` as it is.
    #[cfg(unix)]
    #[test]
    fn non_unicode_file_names_are_kept() {
        use std::os::unix::ffi::OsStringExt as _;
        let latin1 = OsString::from_vec(b"caf\xe9.wav".to_vec());
        let a = parse(command().mut_args(|a| a.env(None::<&str>)), [latin1.clone()]).unwrap();
        assert_eq!(a.files, [PathBuf::from(latin1)]);
    }
}
