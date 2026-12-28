//! The running app that `mcp --connect` and `app` reach, through its authenticated control channel with
//! the suite's client (`craft_mcp::remote::reach_app_within`).
//!
//! The token is `--control-token`'s or the one in `--control-token-file`'s file, else
//! `LOCALSOUND_CONTROL_TOKEN`'s, else the one the app wrote for the port in the user's folder. The
//! first two go only to a port the user named. No error repeats a token. One about the token file names
//! the file, so what was given to `--control-token-file` is shown, also a token put there by mistake.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use craft_mcp::control_auth::{ChannelName, ClientTokenFlags, ConnectError, Lookup, TokenSource};
use craft_mcp::remote::{Remote, Target, reach_app_within};
use localsound_automation::args::ClientTokenArgs;
use localsound_automation::{ControlTarget, channel_name};

use super::error::CliError;

/// How long the app has to answer the token on the first connection of a command that needs it now.
const FIRST_ANSWER: Duration = Duration::from_secs(30);
/// [`FIRST_ANSWER`] for the MCP server, whose client waits for it to start: a port held by a program that takes the
/// connection and says nothing must not hold it. Every call tries again, with 30 s.
const MCP_FIRST_ANSWER: Duration = Duration::from_secs(3);

/// An app that may not be running yet.
pub(crate) struct Reached {
    pub(crate) app: Remote,
    /// Why it isn't connected; every call tries again.
    pub(crate) waiting: Option<String>,
}

/// The app at `target`, connected and authenticated. `variable` is the value of
/// LOCALSOUND_CONTROL_TOKEN.
pub(crate) fn connect(target: &ControlTarget, token: &ClientTokenArgs, variable: Option<OsString>) -> Result<Remote, CliError> {
    let failed = |why: String| unreachable(target, why);
    let name = channel_name().map_err(failed)?;
    reach(&name, target, token.flags().map_err(failed)?, variable, FIRST_ANSWER).map_err(|e| failed(format!("{e}{}", hint(&e, target))))
}

/// The app at the default port, which nobody named and every app of the suite shares: only the token
/// this app wrote for it is sent, never the variable's, and without one nothing is dialed.
pub(crate) fn connect_default(target: &ControlTarget, variable_set: bool) -> Result<Remote, CliError> {
    let name = channel_name().map_err(|why| unreachable(target, why))?;
    reach(&name, target, ClientTokenFlags::default(), None, FIRST_ANSWER).map_err(|e| {
        let unused = if variable_set {
            format!("; {} is only sent to a port given with --port or LOCALSOUND_CONTROL_PORT", name.env_var())
        } else {
            String::new()
        };
        unreachable(target, format!("{e}{unused}{}", hint(&e, target)))
    })
}

/// [`connect`], or the app once it runs: a server that starts before it catches up. An error that
/// waiting doesn't mend (a token refused or unusable, an address that isn't loopback, another program
/// at the port) ends it.
pub(crate) fn connect_or_wait(target: &ControlTarget, token: &ClientTokenArgs, variable: Option<OsString>) -> Result<Reached, CliError> {
    let failed = |why: String| unreachable(target, why);
    let name = channel_name().map_err(failed)?;
    let flags = || token.flags().map_err(failed);
    match reach(&name, target, flags()?, variable.clone(), MCP_FIRST_ANSWER) {
        Ok(app) => Ok(Reached { app, waiting: None }),
        Err(e @ (ConnectError::Address(_) | ConnectError::BadToken(_) | ConnectError::Refused | ConnectError::Foreign(_))) => {
            Err(failed(e.to_string()))
        }
        Err(e) => {
            let variable = if token.chosen() { None } else { name.token_from_variable(variable).map_err(failed)? };
            let source = match variable {
                Some(token) => TokenSource::Fixed(token),
                None if token.control_token.is_some() => flags()?.source(&name),
                // Files only, read again on every connection. `ClientTokenFlags::source` would look for
                // the variable in the environment, where it isn't, or isn't this caller's to use.
                None => TokenSource::Lookup(Lookup::port_files(&name).with_file(token.control_token_file.as_ref().map(PathBuf::from))),
            };
            Ok(Reached { app: Remote::lazy_authenticated(&target.to_string(), source), waiting: Some(format!("{e}{}", hint(&e, target))) })
        }
    }
}

fn unreachable(target: &ControlTarget, why: String) -> CliError {
    CliError::Unreachable { addr: target.to_string(), why }
}

fn reach(
    name: &ChannelName,
    target: &ControlTarget,
    flags: ClientTokenFlags,
    variable: Option<OsString>,
    first_answer: Duration,
) -> Result<Remote, ConnectError> {
    match reach_app_within(name, Some(&target.to_string()), flags, variable, first_answer)? {
        Target::App(app) => Ok(app),
        // Never with an address given.
        Target::Headless { why } => Err(ConnectError::Address(why)),
    }
}

/// How to start the app, when it may not be running: nothing listens, or it left no token (a running
/// app whose token was chosen leaves none either).
fn hint(e: &ConnectError, target: &ControlTarget) -> String {
    let port = target.port;
    match e {
        ConnectError::NotListening(_) => format!("; start it with `localsound --control {port}`"),
        ConnectError::NoToken(_) => format!("; if it is not running, start it with `localsound --control {port}`"),
        _ => String::new(),
    }
}
