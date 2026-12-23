//! Agent control for Local Sound.
//!
//! - [`Backend`]: something that answers control-protocol methods (`engine.execute`,
//!   `session.inspect`, `ui.*`…). [`Headless`] runs an in-process engine; [`Remote`] talks to a
//!   running app's `--control` port, through the suite's client (`craft_mcp::remote`).
//! - [`mcp::Server`]: a Model Context Protocol server over stdio (newline-delimited JSON-RPC 2.0)
//!   exposing Local Sound as tools and resources.
//! - [`args`]: the control and automation launch flags and their environment variables, as clap
//!   types.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod args;
pub mod mcp;

use craft_mcp::control_auth::ChannelName;
use localsound_engine::Engine;
use localsound_engine::file_access::{self, AutomationRoots};
use serde_json::{Value, json};
use std::fmt;
use std::sync::Arc;

/// The control channel's name in the suite's scheme, one for the app and its clients: it names the
/// folder the app's token files are in (`.localsound`, `localsound`) and the variable a chosen token
/// may come from (`LOCALSOUND_CONTROL_TOKEN`).
pub fn channel_name() -> Result<ChannelName, String> {
    ChannelName::new("localsound")
}

/// Answers control-protocol methods.
pub trait Backend {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String>;
    /// True when a UI is attached (screenshots, clicks).
    fn has_ui(&self) -> bool;
    fn describe(&self) -> String;
}

/// An in-process engine (no UI).
pub struct Headless {
    pub engine: Engine,
    roots: Option<Arc<AutomationRoots>>,
}

impl Headless {
    pub fn new(engine: Engine) -> Self {
        Headless { engine, roots: None }
    }

    /// Confine every file the session's commands read and write to `roots`
    /// (`localsound-cli mcp --automation-read-root … --automation-write-root …`).
    pub fn with_automation_roots(mut self, roots: Option<Arc<AutomationRoots>>) -> Self {
        self.roots = roots;
        self
    }

    fn answer(&mut self, method: &str, params: Value) -> Result<Value, String> {
        match method {
            "engine.execute" | "command" => {
                let id = params.get("command").or_else(|| params.get("id")).and_then(Value::as_str).ok_or("`command` required")?;
                let p = params.get("params").cloned().unwrap_or(json!({}));
                let r = self.engine.execute(id, &p).map_err(|e| e.to_string());
                // Headless has no audio engine: drop transport requests but keep the playhead.
                self.engine.transport_requests.clear();
                r
            }
            "engine.commands" => self.engine.execute("engine.commands", &params).map_err(|e| e.to_string()),
            "engine.parity" => Ok(localsound_engine::catalog::parity_json()),
            "session.inspect" | "document.inspect" => {
                Ok(localsound_engine::inspect::session(&self.engine, params.get("detail").and_then(Value::as_str) == Some("full")))
            }
            m if m.starts_with("ui.") => {
                Err(format!("`{m}` needs the desktop app: start `localsound --control 0` and use `localsound-cli mcp --connect PORT`"))
            }
            other => Err(format!("unknown method `{other}`")),
        }
    }
}

impl Backend for Headless {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let roots = self.roots.clone();
        file_access::confine(roots.as_ref(), || self.answer(method, params))
    }
    fn has_ui(&self) -> bool {
        false
    }
    fn describe(&self) -> String {
        format!("headless engine, session `{}`", self.engine.session().name)
    }
}

/// Where a running app's control channel listens: what `localsound-cli app --port`,
/// `localsound-cli mcp --connect`, `localsound --control` and LOCALSOUND_CONTROL_PORT give, parsed
/// once (`args::control_target`, and for the clients `args::client_target`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControlTarget {
    /// As given: a name, an IPv4 address, or an IPv6 address in brackets (`[::1]`). `None`:
    /// 127.0.0.1.
    pub host: Option<String>,
    pub port: u16,
}

impl ControlTarget {
    /// Can the desktop app's control server, which listens on 127.0.0.1 only, serve this target?
    /// True for no host, `127.0.0.1` and `localhost`; `[::1]` is another address.
    pub fn is_loopback(&self) -> bool {
        self.host.as_deref().is_none_or(|host| ["127.0.0.1", "localhost"].contains(&host))
    }
}

/// `host:port`, as a socket address is written.
impl fmt::Display for ControlTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.host.as_deref().unwrap_or("127.0.0.1"), self.port)
    }
}

/// A running app, reached through its control channel with the suite's client: it sends the token
/// first on every connection, checks before each call that the connection is alive and connects again
/// when it isn't, and never sends a call twice. A call whose reply is lost says that it may have run.
pub struct Remote(pub craft_mcp::remote::Remote);

impl Backend for Remote {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.0.call(method, params)
    }
    fn has_ui(&self) -> bool {
        true
    }
    fn describe(&self) -> String {
        format!("Local Sound app at {}", self.0.addr())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_executes_and_inspects() {
        let mut h = Headless::new(Engine::default());
        let r = h.call("engine.execute", json!({"command": "track.new", "params": {"count": 2, "format": "stereo"}}));
        assert!(r.is_ok(), "{r:?}");
        let s = h.call("session.inspect", json!({})).unwrap();
        assert_eq!(s["tracks"].as_array().map(Vec::len), Some(2));
        assert!(h.call("ui.click", json!({})).is_err());
        assert!(h.call("nope", json!({})).is_err());
    }

    /// One connection of a stand-in app, given up after 20 s: `answer` gets the request it reads.
    fn one_request(answer: impl FnOnce(Value) -> Value + Send + 'static) -> (String, std::thread::JoinHandle<()>) {
        use std::io::{BufRead, BufReader, Write};
        use std::time::{Duration, Instant};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let app = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(20);
            let mut sock = loop {
                match listener.accept() {
                    Ok((sock, _)) => break sock,
                    Err(e) => assert!(e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline, "nobody called: {e}"),
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            sock.set_nonblocking(false).unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            let mut line = String::new();
            BufReader::new(sock.try_clone().unwrap()).read_line(&mut line).unwrap();
            writeln!(sock, "{}", answer(serde_json::from_str(&line).unwrap())).unwrap();
        });
        (addr, app)
    }

    #[test]
    fn a_remote_app_answers_through_the_suites_client() {
        let (addr, app) = one_request(|req| json!({"id": req["id"], "ok": true, "result": {"method": req["method"], "params": req["params"]}}));
        let mut r = Remote(craft_mcp::remote::Remote::connect(&addr).unwrap());
        assert!(r.has_ui());
        assert_eq!(r.describe(), format!("Local Sound app at {addr}"));
        assert_eq!(r.call("ui.inspect", json!({"a": 1})), Ok(json!({"method": "ui.inspect", "params": {"a": 1}})));
        app.join().unwrap();
    }

    #[test]
    fn remote_returns_an_app_error_unchanged() {
        let (addr, app) = one_request(|req| json!({"id": req["id"], "ok": false, "error": "transport.locate: nothing to reset"}));
        let mut r = Remote(craft_mcp::remote::Remote::connect(&addr).unwrap());
        assert_eq!(r.call("engine.execute", json!({"command": "transport.locate"})).unwrap_err(), "transport.locate: nothing to reset");
        app.join().unwrap();
    }

    /// The channel, the token's variable and its folder carry the app's own name.
    #[test]
    fn the_channel_is_localsounds() {
        assert_eq!(channel_name().unwrap().env_var(), "LOCALSOUND_CONTROL_TOKEN");
    }
}
