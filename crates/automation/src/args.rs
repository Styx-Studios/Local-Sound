//! The control and automation launch options, as clap types, so each flag and its environment
//! variable are declared once for `localsound-cli` and the desktop app. A flag wins over its
//! variable.
//!
//! Parse with [`blank_env_is_unset`] applied to the arguments, so an empty variable counts as unset,
//! and pass a parse error through [`usage_error`], so a bad value names the variable it came from and
//! nothing that may be a token is repeated.
//! [`conflict`] reports two arguments that can't go together, each named as it was given, for a
//! conflict that depends on the mode, which clap's `conflicts_with` can't express.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::OnceLock;

use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::parser::ValueSource;
use clap::{Arg, ArgAction, ArgMatches, Args, Command};

use craft_mcp::control_auth::{ClientTokenFlags, TOKEN_FILE_FLAG, TOKEN_FLAG};

use crate::ControlTarget;

/// The running app a client calls (`localsound-cli app`).
#[derive(Args)]
pub struct ControlClientArgs {
    /// The app's control port, or host:port with a loopback host
    #[arg(long, value_name = "P", env = "LOCALSOUND_CONTROL_PORT", hide_env_values = true, default_value = "7979", value_parser = client_target)]
    pub port: ControlTarget,
}

/// The token a client sends to the app it calls. The variable is not declared here: `main` takes it out
/// of the environment before anything else, and clap would show its value in the help.
#[derive(Args)]
pub struct ClientTokenArgs {
    /// The app's control token, when one was chosen for it. Other programs can read a command line:
    /// prefer LOCALSOUND_CONTROL_TOKEN or a file. Without any of them, the file the app wrote for the
    /// port is used
    // allow_hyphen_values: a token that begins with a dash is a token, not an unknown option to print.
    #[arg(long, value_name = "TOKEN", allow_hyphen_values = true, conflicts_with = "control_token_file")]
    pub control_token: Option<String>,
    /// A file holding the app's control token
    #[arg(long, value_name = "FILE")]
    pub control_token_file: Option<String>,
}

impl ClientTokenArgs {
    /// The suite's reading of the two flags. The error never repeats a token.
    pub fn flags(&self) -> Result<ClientTokenFlags, String> {
        let given = [(TOKEN_FLAG, &self.control_token), (TOKEN_FILE_FLAG, &self.control_token_file)];
        let args = given.into_iter().filter_map(|(flag, value)| Some([flag.to_owned(), value.clone()?])).flatten().collect();
        ClientTokenFlags::take(args).map(|(flags, _)| flags)
    }

    /// Whether either flag was given.
    pub fn chosen(&self) -> bool {
        self.control_token.is_some() || self.control_token_file.is_some()
    }
}

/// The control server the desktop app starts. The same variable as [`ControlClientArgs`], so one
/// export connects the two.
#[derive(Args)]
pub struct ControlServerArgs {
    /// Start the localhost JSON-lines control server on this port (0 picks a free port and prints
    /// it)
    // allow_negative_numbers makes `--control -1` a bad port rather than an unexpected argument.
    #[arg(
        long,
        value_name = "PORT",
        env = "LOCALSOUND_CONTROL_PORT",
        hide_env_values = true,
        value_parser = control_target,
        allow_negative_numbers = true
    )]
    pub control: Option<ControlTarget>,
    /// The token the control server's clients must send, at least 16 bytes. Other programs can read a
    /// command line: prefer LOCALSOUND_CONTROL_TOKEN. Without either, each run generates one and
    /// writes it to a file in your own folder
    // allow_hyphen_values: see `ClientTokenArgs`.
    #[arg(long, value_name = "TOKEN", allow_hyphen_values = true)]
    pub control_token: Option<String>,
}

/// The folders automation may touch. Once any root is given, files are confined to the roots, and
/// a kind left out grants none of its access. No variable stands in for them: one left exported
/// must not change what an agent may read or write.
#[derive(Args)]
pub struct AutomationArgs {
    /// A folder the agent's commands may read from; repeat for several
    #[arg(long, value_name = "DIR", action = ArgAction::Append)]
    pub automation_read_root: Vec<PathBuf>,
    /// A folder the agent's commands may write to; repeat for several
    #[arg(long, value_name = "DIR", action = ArgAction::Append)]
    pub automation_write_root: Vec<PathBuf>,
}

/// A [`ControlTarget`], for clap's `value_parser`: `localsound --control` and
/// LOCALSOUND_CONTROL_PORT, which may carry spaces.
pub fn control_target(s: &str) -> Result<ControlTarget, NotATarget> {
    let (host, port) = host_and_port(s.trim())?;
    Ok(ControlTarget { host: host.map(str::to_owned), port })
}

/// [`control_target`] for a client (`localsound-cli app --port`, `mcp --connect`): an app on this
/// machine, since a token is only ever sent to a loopback address.
pub fn client_target(s: &str) -> Result<ControlTarget, NotAnApp> {
    let target = control_target(s).map_err(|_| NotAnApp)?;
    let loopback = target.is_loopback() || target.host.as_deref() == Some("[::1]");
    if loopback && target.port != 0 { Ok(target) } else { Err(NotAnApp) }
}

/// `PORT` or `HOST:PORT`, split. An IPv6 host goes in brackets (`[::1]:7979`), as a socket address
/// is written: in `::1:7979` the host and port can't be told apart.
fn host_and_port(s: &str) -> Result<(Option<&str>, u16), NotATarget> {
    let (host, port) = match s.rsplit_once(':') {
        Some(("", _)) => return Err(NotATarget),
        Some((host, _)) if host.contains(':') && !(host.starts_with('[') && host.ends_with(']')) => return Err(NotATarget),
        Some((host, port)) => (Some(host), port),
        None => (None, s),
    };
    Ok((host, port.parse().map_err(|_| NotATarget)?))
}

/// A [`control_target`] value that is neither a port nor `host:port`.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("expected a port, 0-65535, or host:port")]
pub struct NotATarget;

/// A [`client_target`] value that can't be a running app's port on this machine.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("expected a port, 1-65535, or host:port with a loopback host (127.0.0.1, localhost, [::1])")]
pub struct NotAnApp;

/// `0.1.0 (linux x86_64)`: the workspace version and the platform the binary was built for. Every
/// crate takes its version from the workspace, so the value is the same in both binaries. A
/// `const` can't build it: `concat!` accepts only literals, not `std::env::consts`.
pub fn long_version() -> &'static str {
    static LONG: OnceLock<String> = OnceLock::new();
    LONG.get_or_init(|| format!("{} ({} {})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH))
}

/// For `Command::mut_args`: an empty or blank variable counts as unset, so `LOCALSOUND_CONTROL_PORT=`
/// turns a fallback off without `unset`. clap would pass the empty value to the parser.
pub fn blank_env_is_unset(arg: Arg) -> Arg {
    let blank = arg.get_env().and_then(std::env::var_os).is_some_and(|v| v.to_str().is_some_and(|v| v.trim().is_empty()));
    if blank { arg.env(None::<&str>) } else { arg }
}

/// The arguments whose value no message repeats: a token, or what stands where a port should, which
/// may be a token given to the wrong flag.
const UNREPEATED: [&str; 5] = ["control", "port", "connect", "control_token", "control_token_file"];

/// The name of an option in `shown`, an argument as it was typed: up to the first character no option's
/// name has, whatever stands between the name and its value (`=`, `:`, a space, a tab, a line's end).
/// With nothing between them, only the token flags can be told from what follows.
pub fn option_name(shown: &str) -> &str {
    let end = shown.find(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_').unwrap_or(shown.len());
    let name = shown.get(..end).unwrap_or_default();
    // The longer flag first: it begins with the other one.
    let stuck = |flag: &&str| name.strip_prefix(*flag).is_some_and(|rest| rest.starts_with(|c: char| c != '-'));
    [TOKEN_FILE_FLAG, TOKEN_FLAG].into_iter().find(stuck).unwrap_or(name)
}

/// clap's `error` as the user sees it: a value's variable is named ([`name_env_vars`]), and nothing
/// that may be a token is repeated. That is the value of the [`UNREPEATED`] arguments, what an unknown
/// option has after its name ([`option_name`]), an argument too many where a token is taken, and an
/// argument that isn't text. `args` is the command line without the binary name.
pub fn usage_error(error: clap::Error, cmd: &mut Command, args: &[OsString]) -> clap::Error {
    let sub_name = args.first().and_then(|name| cmd.find_subcommand(name)).map(|sub| sub.get_name().to_owned());
    let sub = sub_name.as_deref().and_then(|name| cmd.find_subcommand(name)).unwrap_or(cmd);
    let shown_arg = |error: &clap::Error| match error.get(ContextKind::InvalidArg) {
        Some(ContextValue::String(shown)) => Some(shown.clone()),
        _ => None,
    };
    let arg = shown_arg(&error);
    let unrepeated = sub.get_arguments().any(|a| UNREPEATED.contains(&a.get_id().as_str()) && Some(a.to_string()) == arg);
    let mut error = name_env_vars(error, cmd, args);
    let sub = match sub_name {
        Some(name) => match cmd.find_subcommand_mut(&name) {
            Some(sub) => sub,
            // Never: it was found above.
            None => return error,
        },
        None => cmd,
    };
    let said = error.to_string();
    if let Some(n) = args.iter().position(|a| a.to_str().is_none() && said.contains(&*a.to_string_lossy())) {
        return sub.error(ErrorKind::InvalidUtf8, format!("argument {} is not valid Unicode text", n.saturating_add(1)));
    }
    match error.kind() {
        ErrorKind::ValueValidation if unrepeated => {
            let named = shown_arg(&error).unwrap_or_default();
            let why = std::error::Error::source(&error).map_or_else(|| "it can't be used".to_owned(), ToString::to_string);
            sub.error(ErrorKind::ValueValidation, format!("invalid value for '{named}': {why}"))
        }
        ErrorKind::UnknownArgument => {
            let Some(shown) = arg else { return error };
            if !shown.starts_with('-') {
                // The flag forgotten before its token.
                return if sub.get_arguments().any(|a| a.get_id() == "control_token") {
                    let why = format!("unexpected argument, not shown because it may be a token: a token goes after {TOKEN_FLAG}");
                    sub.error(ErrorKind::UnknownArgument, why)
                } else {
                    error
                };
            }
            let name = option_name(&shown);
            if let Some(value) = shown.strip_prefix(name).filter(|rest| !rest.is_empty()) {
                error.insert(ContextKind::InvalidArg, ContextValue::String(name.to_owned()));
                // clap's tip shows the argument as it was typed.
                error.remove(ContextKind::Suggested);
                let known = sub.get_arguments().find(|a| a.get_long().is_some_and(|long| name.strip_prefix("--") == Some(long)));
                if known.is_some_and(|a| a.get_action().takes_values()) && !value.starts_with('=') {
                    // The one clap found similar is the option itself.
                    error.remove(ContextKind::SuggestedArg);
                    let tip = format!("'{name}' takes its value as the next argument, or after '='");
                    error.insert(ContextKind::Suggested, ContextValue::StyledStrs(vec![tip.into()]));
                }
            }
            error
        }
        _ => error,
    }
}

/// clap names the flag when a value from its variable is bad or conflicts with another, as if the
/// flag had been given: name the variable instead when the flag isn't among `args` (without the
/// binary name; a first one naming a subcommand selects whose arguments to look in).
pub fn name_env_vars(mut error: clap::Error, cmd: &Command, args: &[OsString]) -> clap::Error {
    // `--flag value` or `--flag=value`.
    let given =
        |long: &str| args.iter().filter_map(|a| a.to_str()?.strip_prefix("--")?.strip_prefix(long)).any(|r| r.is_empty() || r.starts_with('='));
    let sub = args.first().and_then(|name| cmd.find_subcommand(name)).unwrap_or(cmd);
    for kind in [ContextKind::InvalidArg, ContextKind::PriorArg] {
        let Some(ContextValue::String(shown)) = error.get(kind) else { continue };
        let Some(arg) = sub.get_arguments().find(|a| a.to_string() == *shown) else { continue };
        let (Some(long), Some(var)) = (arg.get_long(), arg.get_env()) else { continue };
        if !given(long) {
            error.insert(kind, ContextValue::String(var.to_string_lossy().into_owned()));
        }
    }
    error
}

/// clap's own conflict error when `m`, parsed by `cmd`, has both `a` and `b`, each named as it was
/// given: the flag, or its variable.
pub fn conflict(cmd: &mut Command, m: &ArgMatches, a: &str, b: &str) -> Result<(), clap::Error> {
    if m.value_source(a).is_none() || m.value_source(b).is_none() {
        return Ok(());
    }
    let shown = |id: &str| {
        let arg = cmd.get_arguments().find(|arg| arg.get_id() == id);
        match (m.value_source(id), arg.and_then(Arg::get_env)) {
            (Some(ValueSource::EnvVariable), Some(var)) => var.to_string_lossy().into_owned(),
            _ => arg.map_or_else(|| id.to_owned(), |arg| arg.to_string()),
        }
    };
    let (shown_a, shown_b) = (shown(a), shown(b));
    let mut error = clap::Error::new(ErrorKind::ArgumentConflict).with_cmd(cmd);
    error.insert(ContextKind::InvalidArg, ContextValue::String(shown_a));
    error.insert(ContextKind::PriorArg, ContextValue::String(shown_b));
    error.insert(ContextKind::Usage, ContextValue::StyledStr(cmd.render_usage()));
    Err(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_target_is_a_port_or_host_and_port() {
        let target = |host: Option<&str>, port| Ok(ControlTarget { host: host.map(str::to_owned), port });
        assert_eq!(control_target("7979"), target(None, 7979));
        assert_eq!(control_target(" 0 "), target(None, 0));
        assert_eq!(control_target("localhost:7979 "), target(Some("localhost"), 7979));
        assert_eq!(control_target("10.0.0.5:1"), target(Some("10.0.0.5"), 1));
        assert_eq!(control_target("[::1]:7979"), target(Some("[::1]"), 7979));
        for bad in ["", "x", "78787", ":7979", "host:", "host:x", "-1", "::1:7979", "[::1:7979"] {
            assert_eq!(control_target(bad), Err(NotATarget), "{bad:?}");
        }
    }

    /// The control server listens on 127.0.0.1 only: `[::1]` is another address.
    #[test]
    fn a_loopback_target_is_a_port_127_0_0_1_or_localhost() {
        for loopback in ["50494", "127.0.0.1:7979", "localhost:7979"] {
            assert!(control_target(loopback).is_ok_and(|t| t.is_loopback()), "{loopback:?}");
        }
        for remote in ["10.0.0.5:7979", "example.com:7979", "[::1]:7979"] {
            assert!(control_target(remote).is_ok_and(|t| !t.is_loopback()), "{remote:?}");
        }
    }

    #[test]
    fn a_control_target_displays_as_a_socket_address() {
        for (given, shown) in [("7979", "127.0.0.1:7979"), ("localhost:1", "localhost:1"), ("[::1]:7979", "[::1]:7979")] {
            assert_eq!(control_target(given).map(|t| t.to_string()), Ok(shown.to_owned()), "{given:?}");
        }
    }

    /// A client reaches an app on this machine only, and an app never listens on port 0.
    #[test]
    fn a_client_target_is_a_loopback_port() {
        for good in ["7979", " 7979 ", "127.0.0.1:7979", "localhost:7979", "[::1]:7979"] {
            assert!(client_target(good).is_ok_and(|t| t.port == 7979), "{good:?}");
        }
        for bad in ["", "x", "0", "127.0.0.1:0", "78787", ":7979", "10.0.0.5:7979", "example.com:7979", "::1:7979"] {
            assert_eq!(client_target(bad), Err(NotAnApp), "{bad:?}");
        }
    }

    /// The token flags as a client declares them.
    #[derive(clap::Parser)]
    struct Client {
        #[command(flatten)]
        token: ClientTokenArgs,
    }

    #[test]
    fn the_token_flags_become_the_suites() {
        use clap::Parser as _;
        let flags = |args: &[&str]| Client::try_parse_from([&["t"], args].concat()).map_err(|e| e.to_string())?.token.flags();
        assert!(!flags(&[]).unwrap().chosen());
        for args in [
            &["--control-token", "a-token-the-user-chose"][..],
            &["--control-token=a-token-the-user-chose"],
            &["--control-token", "-token-that-begins-with-a-dash"],
            &["--control-token-file", "token.txt"],
        ] {
            assert!(flags(args).unwrap().chosen(), "{args:?}");
        }
        for args in [
            &["--control-token", "bad-value"][..],
            &["--control-token-file="],
            &["--control-token", "bad-value", "--control-token-file", "bad-value"],
        ] {
            let e = flags(args).unwrap_err();
            assert!(e.contains("--control-token") && !e.contains("bad-value"), "{e}");
        }
    }

    /// A command with one port flag backed by a variable no test sets.
    fn port_command() -> Command {
        Command::new("t").arg(Arg::new("port").long("port").env("LOCALSOUND_TEST_UNSET_PORT").value_parser(control_target))
    }

    #[test]
    fn name_env_vars_names_the_variable_only_when_the_flag_was_not_given() {
        let mut cmd = port_command();
        let e = cmd.try_get_matches_from_mut(["t", "--port", "x"]).unwrap_err();
        let flag = name_env_vars(e, &cmd, &["--port".into(), "x".into()]);
        assert_eq!(flag.get(ContextKind::InvalidArg), Some(&ContextValue::String("--port <port>".into())));
        let e = cmd.try_get_matches_from_mut(["t", "--port=x"]).unwrap_err();
        // As the error from the variable would read: the flag is not among the arguments.
        let var = name_env_vars(e, &cmd, &[]);
        assert_eq!(var.get(ContextKind::InvalidArg), Some(&ContextValue::String("LOCALSOUND_TEST_UNSET_PORT".into())));
    }

    /// What was typed for a port or a token is never repeated, whichever way it came; what was typed
    /// elsewhere is.
    #[test]
    fn usage_error_hides_what_may_be_a_token() {
        let mut cmd = port_command().arg(Arg::new("rate").long("rate").value_parser(clap::value_parser!(u8)));
        let mut refuse = |given: &[&str], args: &[&str]| {
            let e = cmd.try_get_matches_from_mut([&["t"], given].concat()).unwrap_err();
            let args: Vec<OsString> = args.iter().map(OsString::from).collect();
            let shown = usage_error(e, &mut cmd, &args);
            assert_eq!(shown.exit_code(), 2);
            shown.to_string()
        };
        let flag = refuse(&["--port", "secret"], &["--port", "secret"]);
        assert!(flag.starts_with("error: invalid value for '--port <port>': expected a port, 0-65535, or host:port\n\nUsage: t"), "{flag}");
        assert!(flag.ends_with("\n\nFor more information, try '--help'.\n"), "{flag}");
        // As the error from the variable would read: the flag is not among the arguments.
        let var = refuse(&["--port=secret"], &[]);
        assert!(var.starts_with("error: invalid value for 'LOCALSOUND_TEST_UNSET_PORT': expected"), "{var}");
        let unknown = refuse(&["--prot=secret"], &["--prot=secret"]);
        assert!(unknown.starts_with("error: unexpected argument '--prot' found"), "{unknown}");
        // Stuck to the name in one argument; the tip says how it is given when the option exists.
        for stuck in ["--port secret", "--port:secret", "--port\tsecret", "--port\nsecret"] {
            let e = refuse(&[stuck], &[stuck]);
            assert!(e.starts_with("error: unexpected argument '--port' found\n\n  tip: '--port' takes its value"), "{e}");
            assert!(!e.contains("secret"), "{e}");
        }
        for said in [flag, var, unknown] {
            assert!(!said.contains("secret"), "{said}");
        }
        let rate = refuse(&["--rate", "fast"], &["--rate", "fast"]);
        assert!(rate.starts_with("error: invalid value 'fast' for '--rate <rate>'"), "{rate}");
    }

    #[test]
    fn blank_env_is_unset_keeps_an_unset_variable() {
        let arg = blank_env_is_unset(Arg::new("port").env("LOCALSOUND_TEST_UNSET_PORT"));
        assert_eq!(arg.get_env(), Some(std::ffi::OsStr::new("LOCALSOUND_TEST_UNSET_PORT")));
    }

    #[test]
    fn conflict_is_a_clap_usage_error_naming_both_flags() {
        let mut cmd = port_command().arg(Arg::new("connect").long("connect"));
        let m = cmd.try_get_matches_from_mut(["t", "--port", "1", "--connect", "2"]).unwrap();
        let e = conflict(&mut cmd, &m, "port", "connect").unwrap_err();
        assert_eq!((e.kind(), e.exit_code()), (ErrorKind::ArgumentConflict, 2));
        assert!(e.to_string().starts_with("error: the argument '--port <port>' cannot be used with '--connect <connect>'\n\nUsage: t"), "{e}");
        let m = cmd.try_get_matches_from_mut(["t", "--port", "1"]).unwrap();
        assert!(conflict(&mut cmd, &m, "port", "connect").is_ok());
    }
}
