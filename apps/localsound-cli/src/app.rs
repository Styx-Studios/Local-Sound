use super::app_target;
use super::args::AppArgs;
use super::error::CliError;
use super::output::print_json;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::io::Write;

/// Control-channel methods, all that `localsound_ui_egui::control` dispatches (a test compares the
/// two). Every other dotted id is an engine command.
const CONTROL_METHODS: &[&str] = &[
    "engine.execute",
    "command",
    "engine.commands",
    "engine.parity",
    "session.inspect",
    "document.inspect",
    "ui.inspect",
    "ui.menu.list",
    "ui.menu.invoke",
    "ui.set",
    "ui.move",
    "ui.click",
    "ui.drag",
    "ui.scroll",
    "ui.zoom",
    "ui.key",
    "ui.text",
    "ui.screenshot",
    "app.quit",
];

fn is_control_method(method: &str) -> bool {
    CONTROL_METHODS.contains(&method)
}

/// A command id is shorthand for `engine.execute`. Documented control methods stay methods.
fn app_request(method: &str, params: Value) -> (String, Value) {
    if is_control_method(method) || !method.contains('.') {
        (method.to_string(), params)
    } else {
        ("engine.execute".to_string(), json!({"command": method, "params": params}))
    }
}

/// `variable` is the value of LOCALSOUND_CONTROL_TOKEN.
pub(crate) fn app(args: &AppArgs, variable: Option<OsString>, out: &mut dyn Write) -> Result<(), CliError> {
    let method = &args.method;
    let params = args.json.clone().unwrap_or_else(|| json!({}));
    let port = &args.control.port;
    let mut r =
        if args.port_named { app_target::connect(port, &args.token, variable)? } else { app_target::connect_default(port, variable.is_some())? };
    // A bare command id is shorthand for engine.execute. Control-channel methods stay methods.
    let (m, p) = app_request(method, params);
    let v = r.call(&m, p).map_err(CliError::App)?;
    print_json(out, &v, args.compact);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every method the app's control channel dispatches, read from its source: the interface is not
    /// a dependency of this crate.
    fn dispatched() -> Vec<&'static str> {
        let src = include_str!("../../../crates/ui-egui/src/control.rs");
        let arms = src.split_once("match req.method.as_str() {\n").unwrap().1.split_once("\n        other => ").unwrap().0;
        // The arms of that `match`, and not of the ones inside them, by their indentation.
        let patterns = arms.lines().filter(|line| line.starts_with("        \"")).map(|line| line.split_once("=>").unwrap().0);
        patterns.flat_map(|pattern| pattern.split('"').skip(1).step_by(2)).collect()
    }

    #[test]
    fn every_method_of_the_channel_is_sent_as_one() {
        let methods = dispatched();
        assert!(methods.contains(&"engine.execute") && methods.contains(&"app.quit"), "{methods:?}");
        let commands: Vec<_> = methods.into_iter().filter(|method| app_request(method, json!({})).0 != *method).collect();
        assert!(commands.is_empty(), "sent as engine commands: {commands:?}");
        let mut listed = CONTROL_METHODS.to_vec();
        let mut dispatched = dispatched();
        listed.sort_unstable();
        dispatched.sort_unstable();
        assert_eq!(listed, dispatched, "the list has a method the channel doesn't know");
    }

    #[test]
    fn command_ids_are_execute_shorthand_and_control_methods_stay_methods() {
        let (m, p) = app_request("engine.history", json!({}));
        assert_eq!(m, "engine.execute");
        assert_eq!(p["command"], "engine.history");
        let (m, p) = app_request("ui.theme", json!({"mode": "light"}));
        assert_eq!(m, "engine.execute");
        assert_eq!(p["params"]["mode"], "light");
        let (m, _) = app_request("session.new", json!({"name": "Session A"}));
        assert_eq!(m, "engine.execute");
        let (m, _) = app_request("track.new", json!({}));
        assert_eq!(m, "engine.execute");
        for method in ["session.inspect", "engine.commands", "engine.parity", "ui.screenshot", "app.quit"] {
            assert_eq!(app_request(method, json!({})).0, method);
        }
    }
}
