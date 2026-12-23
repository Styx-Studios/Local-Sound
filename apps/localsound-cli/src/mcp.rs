use super::app_target::{self, Reached};
use super::args::McpArgs;
use super::error::CliError;
use localsound_automation::{Headless, Remote, mcp::Server};
use localsound_engine::Engine;
use localsound_engine::file_access::{self, AutomationRoots};
use std::ffi::OsString;
use std::io::Write;

/// Open the roots before the server starts: a folder that can't be opened must not leave the
/// server running unconfined.
fn roots(args: &McpArgs) -> Result<Option<std::sync::Arc<AutomationRoots>>, CliError> {
    let read: Vec<&std::path::Path> = args.automation.automation_read_root.iter().map(std::path::PathBuf::as_path).collect();
    let write: Vec<&std::path::Path> = args.automation.automation_write_root.iter().map(std::path::PathBuf::as_path).collect();
    Ok(AutomationRoots::new(&read, &write)?)
}

/// Serves on the process's real stdin and stdout; only the notes go to `err`. `variable` is the value
/// of LOCALSOUND_CONTROL_TOKEN, used only with `--connect`.
pub(crate) fn mcp(args: &McpArgs, variable: Option<OsString>, err: &mut dyn Write) -> Result<(), CliError> {
    let roots = roots(args)?;
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let served = if let Some(target) = &args.connect {
        let Reached { app, waiting } = app_target::connect_or_wait(target, &args.token, variable)?;
        if let Some(why) = waiting {
            outln!(err, "localsound-cli: Local Sound is not reachable at {target} yet: {why}; will retry on each call");
        }
        let mut s = Server::new(Remote(app));
        s.serve(stdin.lock(), stdout.lock())
    } else {
        // `--demo` is the operator's own choice, made before the roots come into force.
        let e = if args.demo { localsound_engine::demo::demo_engine() } else { Engine::default() };
        let mut h = Headless::new(e);
        if let Some(roots) = roots {
            // Every thread of this process, not only the server's: nothing reaches past the roots.
            file_access::confine_process(roots.clone());
            outln!(err, "localsound-cli: files confined: {}", roots.describe());
            h = h.with_automation_roots(Some(roots));
        }
        let mut s = Server::new(h);
        s.serve(stdin.lock(), stdout.lock())
    };
    served.map_err(CliError::Serve)
}
