//! `localsound-cli mcp --connect` and `app` against an app behind the suite's gate, with the built
//! binary: where the token comes from, what happens when it isn't accepted, and that no output
//! repeats one.
//!
//! Every child runs with its user folders inside a `TestTokenDir`, without
//! `LOCALSOUND_CONTROL_TOKEN`, and is killed when it doesn't end: nothing reads the user's profile,
//! and nothing dials the default port.

use std::io::{BufRead, Read, Write};
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use craft_mcp::control_auth::testing::TestTokenDir;
use craft_mcp::control_auth::{AcceptLoop, AuthLimits, ChannelName, Gate, Token};
use serde_json::{Value, json};

const CHOSEN: &str = "a-token-the-user-chose-0123456789";
/// Well formed, and not the token of any app here.
const WRONG: &str = "not-the-token-of-this-app-0123456789";

fn channel() -> ChannelName {
    ChannelName::new("localsound").unwrap()
}

/// An app that answers every authenticated request with its method, and notes the methods. The gate
/// gives a silent client 5 s; the threads end with the test's process.
struct StandIn {
    port: String,
    methods: Arc<Mutex<Vec<String>>>,
    _accepting: AcceptLoop,
}

impl StandIn {
    fn start(listener: TcpListener, token: Token) -> Self {
        let port = listener.local_addr().unwrap().port().to_string();
        let methods = Arc::new(Mutex::new(vec![]));
        let seen = Arc::clone(&methods);
        let limits = AuthLimits { timeout: Duration::from_secs(5), refused_grace: Duration::from_millis(50), ..AuthLimits::default() };
        let accepting = Gate::with_limits(token, limits)
            .spawn(listener, move |mut reader, mut writer| {
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
                    let msg: Value = serde_json::from_str(&line).unwrap();
                    let method = msg["method"].as_str().unwrap();
                    seen.lock().unwrap().push(method.to_owned());
                    let reply = if method == "app.quit" {
                        json!({"id": msg["id"], "ok": false, "error": "not now"})
                    } else {
                        json!({"id": msg["id"], "ok": true, "result": {"reached": method, "params": msg["params"]}})
                    };
                    if writeln!(writer, "{reply}").is_err() {
                        return;
                    }
                    line.clear();
                }
            })
            .unwrap();
        Self { port, methods, _accepting: accepting }
    }

    /// An app whose generated token is in the file it wrote for its port in `tmp`'s user folder.
    fn with_file(tmp: &TestTokenDir) -> Self {
        let listener = free_listener();
        let token = Token::generate().unwrap();
        tmp.child_tokens(&channel()).write_for(&listener, &token).unwrap();
        Self::start(listener, token)
    }

    fn with_chosen() -> Self {
        Self::start(free_listener(), Token::parse(CHOSEN).unwrap())
    }

    fn methods(&self) -> Vec<String> {
        self.methods.lock().unwrap().clone()
    }
}

fn free_listener() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").unwrap()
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

/// How long a child has to end, or to say what a test waits for. It only ends a test where it never does.
const WAIT: Duration = Duration::from_secs(60);

/// What a child that ended said.
struct Ended {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// A child of a test, killed if the test ends before it does.
struct Running(Child);

impl Running {
    fn start(cmd: &mut Command) -> Self {
        Self(cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap())
    }

    /// Give it `stdin` as the rest of its standard input and wait for its end.
    fn ends(mut self, stdin: &str) -> Ended {
        // One that refuses to start has closed the pipe: not this helper's error.
        let _ = self.0.stdin.take().unwrap().write_all(stdin.as_bytes());
        let (stdout, stderr) = (all_of(self.0.stdout.take()), all_of(self.0.stderr.take()));
        let deadline = Instant::now() + WAIT;
        let status = loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "still running after {WAIT:?}");
            std::thread::sleep(Duration::from_millis(10));
        };
        Ended { code: status.code(), stdout: stdout.join().unwrap(), stderr: stderr.join().unwrap() }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Ended already, in a test that went well.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Read a pipe to its end on a thread of its own, so a full one never holds the child back.
fn all_of(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut bytes = vec![];
        if let Some(mut pipe) = pipe {
            pipe.read_to_end(&mut bytes).unwrap();
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// `localsound-cli` with `args`, as a user inside `tmp` with `variables`.
fn cli(tmp: &TestTokenDir, variables: &[(&str, &str)], args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_localsound-cli"));
    tmp.isolate(&mut cmd, &channel());
    cmd.env_remove(PORT).env("LOCALSOUND_NO_PREFS", "1").envs(variables.iter().copied()).args(args).current_dir(tmp.path());
    cmd
}

const PORT: &str = "LOCALSOUND_CONTROL_PORT";
const TOKEN: &str = "LOCALSOUND_CONTROL_TOKEN";

/// One `ui_inspect`, as an MCP client sends it.
fn inspect() -> String {
    format!("{}\n", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "ui_inspect", "arguments": {}}}))
}

/// `mcp args`, sent one `ui_inspect`.
fn bridge(tmp: &TestTokenDir, variables: &[(&str, &str)], args: &[&str]) -> Ended {
    Running::start(&mut cli(tmp, variables, &[&["mcp"], args].concat())).ends(&inspect())
}

/// `app args`, to its end.
fn app(tmp: &TestTokenDir, variables: &[(&str, &str)], args: &[&str]) -> Ended {
    Running::start(&mut cli(tmp, variables, &[&["app"], args].concat())).ends("")
}

#[track_caller]
fn assert_bridged(app: &StandIn, got: &Ended) {
    assert_eq!(got.code, Some(0), "{} {}", got.stdout, got.stderr);
    let reply: Value = serde_json::from_str(got.stdout.lines().next().unwrap_or_default()).unwrap();
    assert!(reply["result"].is_object() && reply["result"]["isError"] != true, "{reply} {}", got.stderr);
    assert_eq!(app.methods(), ["ui.inspect"]);
}

#[test]
fn the_token_comes_from_the_apps_file_or_the_flags() {
    let tmp = TestTokenDir::new("connect").unwrap();
    // The file the app writes for its port, found by itself.
    let app = StandIn::with_file(&tmp);
    assert_bridged(&app, &bridge(&tmp, &[], &["--connect", &app.port]));

    let app = StandIn::with_chosen();
    assert_bridged(&app, &bridge(&tmp, &[], &["--connect", &app.port, "--control-token", CHOSEN]));

    let listener = free_listener();
    let token = Token::generate().unwrap();
    let file = tmp.tokens().write_for(&listener, &token).unwrap();
    let app = StandIn::start(listener, token);
    assert_bridged(&app, &bridge(&tmp, &[], &["--connect", &format!("localhost:{}", app.port), "--control-token-file", file.to_str().unwrap()]));
}

/// `main` takes the variable out of the environment first thing; its value still reaches the bridge,
/// and wins over the app's file.
#[test]
fn the_token_comes_from_the_variable() {
    let tmp = TestTokenDir::new("variable").unwrap();
    let listener = free_listener();
    tmp.child_tokens(&channel()).write_for(&listener, &Token::generate().unwrap()).unwrap();
    let app = StandIn::start(listener, Token::parse(CHOSEN).unwrap());
    assert_bridged(&app, &bridge(&tmp, &[(TOKEN, CHOSEN)], &["--connect", &app.port]));
}

/// No process this one starts, in any crate, inherits the variable: it is gone before `main` does
/// anything else.
#[test]
fn main_takes_the_token_variable_away_first() {
    let src = include_str!("../../src/main.rs");
    let main = src.split("\nfn main() ").nth(1).unwrap();
    let removed = main.find("std::env::remove_var(name.env_var())").expect("`main` leaves the variable in the environment");
    assert!(removed < main.find("std::env::args_os()").unwrap(), "the arguments are read before the variable is gone");
}

#[test]
fn app_calls_with_the_token_of_the_named_port() {
    let tmp = TestTokenDir::new("app").unwrap();
    let app_ = StandIn::with_chosen();
    let port = app_.port.as_str();
    for (variables, args) in [
        (&[(TOKEN, CHOSEN)][..], &["--port", port, "ui.inspect", "--compact"][..]),
        (&[], &["--port", port, "--control-token", CHOSEN, "ui.inspect", "--compact"]),
        // One export connects the two: the port's variable names the port as well as the flag does.
        (&[(PORT, port), (TOKEN, CHOSEN)], &["ui.inspect", "--compact"]),
    ] {
        let got = app(&tmp, variables, args);
        assert_eq!(got.code, Some(0), "{} {}", got.stdout, got.stderr);
        assert_eq!(serde_json::from_str::<Value>(&got.stdout).unwrap(), json!({"reached": "ui.inspect", "params": {}}));
        assert_eq!(got.stderr, "");
    }
    // The app's file, and a command id as shorthand.
    let file = StandIn::with_file(&tmp);
    let got = app(&tmp, &[], &["--port", &file.port, "track.new", "{\"count\":2}"]);
    assert_eq!(serde_json::from_str::<Value>(&got.stdout).unwrap()["params"], json!({"command": "track.new", "params": {"count": 2}}));
    // The app's own error is passed on as it is.
    let got = app(&tmp, &[], &["--port", &file.port, "app.quit"]);
    assert_eq!((got.code, got.stdout.as_str(), got.stderr.as_str()), (Some(1), "", "error: not now\n"));
}

/// Port 7979 is every Local app's default: a chosen token never goes there unless the port is named.
/// Nothing is dialed here: the user of this test has no token file.
#[test]
fn a_chosen_token_needs_a_named_port() {
    let tmp = TestTokenDir::new("unnamed").unwrap();
    let got = app(&tmp, &[(TOKEN, CHOSEN)], &["ui.inspect"]);
    assert_eq!((got.code, got.stdout.as_str()), (Some(1), ""));
    assert!(got.stderr.starts_with("error: cannot reach Local Sound at 127.0.0.1:7979: no control token"), "{}", got.stderr);
    assert!(got.stderr.contains("LOCALSOUND_CONTROL_TOKEN is only sent to a port given with --port or LOCALSOUND_CONTROL_PORT"), "{}", got.stderr);
    assert!(!got.stderr.contains(CHOSEN), "the token is printed");
    for flag in [["--control-token", CHOSEN], ["--control-token-file", "token.txt"]] {
        for (command, needs) in [(&["app", "ui.inspect"][..], "--port"), (&["mcp"], "--connect")] {
            let got = Running::start(&mut cli(&tmp, &[], &[command, &flag].concat())).ends("");
            assert_eq!((got.code, got.stdout.as_str()), (Some(2), ""), "{}", got.stderr);
            assert!(got.stderr.starts_with(&format!("error: --control-token and --control-token-file need {needs}")), "{}", got.stderr);
            assert!(!got.stderr.contains(CHOSEN), "the token is printed");
        }
    }
}

/// The app may start after the MCP server: the calls fail until it does, with the reason, and the
/// variable's token, gone from the environment, is still the one sent.
#[test]
fn mcp_waits_for_an_app_that_is_not_running_yet() {
    let tmp = TestTokenDir::new("later").unwrap();
    // Nobody listens there until the server says it is waiting.
    let port = free_listener().local_addr().unwrap().port();
    let mut server = Running::start(&mut cli(&tmp, &[(TOKEN, CHOSEN)], &["mcp", "--connect", &port.to_string()]));
    let said = std::io::BufReader::new(server.0.stderr.take().unwrap());
    let (say, lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in said.lines().map_while(Result::ok) {
            // The test may be over.
            let _ = say.send(line);
        }
    });
    let line = lines.recv_timeout(WAIT).expect("it ended, or said nothing, instead of waiting for the app");
    assert!(!line.contains(CHOSEN), "the token is printed");
    assert!(line.contains("will retry on each call") && line.contains(&format!("localsound --control {port}")), "{line}");
    let app = StandIn::start(TcpListener::bind(("127.0.0.1", port)).unwrap(), Token::parse(CHOSEN).unwrap());
    assert_bridged(&app, &server.ends(&inspect()));
}

/// A port held by a program that takes the connection and says nothing doesn't hold the server's start: it says so and
/// goes on, well before the 30 s the app has to answer later.
#[test]
fn mcp_starts_beside_a_port_whose_program_says_nothing() {
    let tmp = TestTokenDir::new("silent").unwrap();
    // Never accepted: the system takes the connection and keeps it.
    let silent = free_listener();
    let port = silent.local_addr().unwrap().port().to_string();
    let started = Instant::now();
    let got = Running::start(&mut cli(&tmp, &[(TOKEN, CHOSEN)], &["mcp", "--connect", &port])).ends("");
    assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
    assert_eq!((got.code, got.stdout.as_str()), (Some(0), ""), "{}", got.stderr);
    assert!(got.stderr.contains("will retry on each call") && !got.stderr.contains(CHOSEN), "{}", got.stderr);
}

#[test]
fn a_token_that_cannot_be_used_ends_it_with_the_reason_on_standard_error_only() {
    let tmp = TestTokenDir::new("refused").unwrap();
    let running = StandIn::start(free_listener(), Token::generate().unwrap());
    let port = running.port.as_str();
    for command in [&["mcp", "--connect", port][..], &["app", "ui.inspect", "--port", port]] {
        for (variables, args, says) in [
            (&[][..], &["--control-token", WRONG][..], "refused the control token"),
            (&[(TOKEN, WRONG)], &[], "refused the control token"),
            (&[(TOKEN, "bad-value")], &[], "LOCALSOUND_CONTROL_TOKEN"),
            (&[], &["--control-token", "bad-value"], "--control-token"),
            (&[], &["--control-token-file", "missing.token"], "missing.token"),
        ] {
            let got = Running::start(&mut cli(&tmp, variables, &[command, args].concat())).ends("");
            assert!(!got.stderr.contains(WRONG) && !got.stderr.contains("bad-value"), "a token is printed");
            assert_ne!(got.code, Some(0), "{command:?} {says}");
            assert!(got.stdout.is_empty() && got.stderr.contains(says), "{command:?}: {says}: {} {}", got.stdout, got.stderr);
            assert!(!got.stderr.contains("start it with"), "the app is running: {}", got.stderr);
        }
    }
    // No token anywhere: `app` names where it looked. (`mcp` waits: the app may not be running yet.)
    let got = app(&tmp, &[], &["--port", port, "ui.inspect"]);
    assert!(got.code == Some(1) && got.stderr.contains(&format!("control-{port}.token")), "{}", got.stderr);
    assert_eq!(running.methods(), Vec::<String>::new());
}

/// Nothing listens there: exit 1 with the address and how to start the app.
#[test]
fn app_reports_a_refused_connection_wherever_the_port_stands() {
    let tmp = TestTokenDir::new("nobody").unwrap();
    for args in [
        &["--port", "1", "session.inspect"][..],
        &["--port=1", "session.inspect"],
        &["session.inspect", "--port", "1"],
        &["--port", "1", "session.inspect", "{}"],
    ] {
        let got = app(&tmp, &[(TOKEN, CHOSEN)], args);
        assert_eq!((got.code, got.stdout.as_str()), (Some(1), ""), "{}", got.stderr);
        assert!(got.stderr.starts_with("error: cannot reach Local Sound at 127.0.0.1:1: "), "{}", got.stderr);
        assert!(got.stderr.ends_with("start it with `localsound --control 1`\n"), "{}", got.stderr);
    }
}

/// It may be a token: the error says which argument it is, and never repeats it.
#[test]
fn an_argument_that_is_not_text_is_refused_without_being_repeated() {
    let tmp = TestTokenDir::new("not-text").unwrap();
    for (args, says) in [
        (&["mcp", "--connect", "1", "--control-token"][..], "invalid UTF-8"),
        (&["app", "--port"], "invalid UTF-8"),
        (&["mcp"], "argument 2 is not valid Unicode text"),
        (&[], "argument 1 is not valid Unicode text"),
    ] {
        let got = Running::start(cli(&tmp, &[], args).arg(not_text(CHOSEN))).ends("");
        assert!(!got.stderr.contains(CHOSEN), "the value is repeated");
        assert_eq!((got.code, got.stdout.as_str()), (Some(2), ""), "{}", got.stderr);
        assert!(got.stderr.contains(says), "{args:?}: {}", got.stderr);
    }
}

/// A subcommand that doesn't take an option names it, never what follows its `=`: that may be a token.
#[test]
fn an_unknown_option_is_named_without_its_value() {
    let tmp = TestTokenDir::new("unknown").unwrap();
    let option = format!("--control-token={CHOSEN}");
    let mistyped = format!("--control-tokn={CHOSEN}");
    let one_dash = format!("-control-token={CHOSEN}");
    // One argument, as a shell or an MCP client's `args` list makes of a quoted pair.
    let [space, colon, tab, line, nothing, dash_space] =
        [("-", " "), ("-", ":"), ("-", "\t"), ("-", "\n"), ("-", ""), ("", " ")].map(|(dash, by)| format!("-{dash}control-token{by}{CHOSEN}"));
    let file = format!("--control-token-file {CHOSEN}");
    for (args, named) in [
        (&[option.as_str()][..], "'--control-token'"),
        (&["info", "a.wav", &option], "'--control-token'"),
        (&["convert", "a.wav", "b.wav", &option], "'--control-token'"),
        (&["run", &option], "'--control-token'"),
        (&["script", "s.txt", &option], "'--control-token'"),
        (&["commands", &option], "'--control-token'"),
        (&["describe", "track.new", &option], "'--control-token'"),
        (&["parity", &option], "'--control-token'"),
        (&["plugins", &option], "'--control-token'"),
        (&["mcp", &mistyped], "'--control-tokn'"),
        (&["mcp", "--control-tokn", CHOSEN], "'--control-tokn'"),
        (&["app", &mistyped, "ui.inspect"], "'--control-tokn'"),
        (&["app", &one_dash, "ui.inspect"], "'-c"),
        // After `--` it is an argument too many, which clap shows whole.
        (&["plugins", "--", &option], "'--control-token'"),
        (&["app", "ui.inspect", "{}", "--", &option], "'--control-token'"),
        (&["mcp", "--connect", "1", &space], "'--control-token'"),
        (&["mcp", "--connect", "1", &colon], "'--control-token'"),
        (&["mcp", "--connect", "1", &tab], "'--control-token'"),
        (&["mcp", "--connect", "1", &line], "'--control-token'"),
        (&["mcp", "--connect", "1", &nothing], "'--control-token'"),
        (&["mcp", "--connect", "1", &file], "'--control-token-file'"),
        (&["mcp", "--connect", "1", &dash_space], "'-c'"),
        (&["app", "--port", "1", &space, "ui.inspect"], "'--control-token'"),
        (&["app", "--port", "1", &colon, "ui.inspect"], "'--control-token'"),
        (&["app", "--port", "1", &dash_space, "ui.inspect"], "'-c'"),
        (&["plugins", "--", &space], "'--control-token'"),
        // No subcommand to show the help of: the error, still without the value.
        (&[&space, "--help"], "'--control-token'"),
    ] {
        let got = Running::start(&mut cli(&tmp, &[], args)).ends("");
        assert!(!got.stderr.contains(CHOSEN), "`{}` repeated the value", args[0]);
        assert_eq!((got.code, got.stdout.as_str()), (Some(2), ""), "`{}`", args[0]);
        assert!(got.stderr.contains(&format!("unexpected argument {named}")), "`{}` doesn't name the option: {}", args[0], got.stderr);
    }
}

/// The flag forgotten before the token: an argument too many is not repeated where a token is taken.
#[test]
fn an_argument_too_many_is_not_repeated_beside_a_token() {
    let tmp = TestTokenDir::new("forgotten").unwrap();
    for args in [&["mcp", "--connect", "1", CHOSEN][..], &["app", "--port", "1", "ui.inspect", "{}", CHOSEN]] {
        let got = Running::start(&mut cli(&tmp, &[], args)).ends("");
        assert!(!got.stderr.contains(CHOSEN), "`{}` repeated it", args[0]);
        assert_eq!((got.code, got.stdout.as_str()), (Some(2), ""), "{}", got.stderr);
        assert!(got.stderr.starts_with("error: unexpected argument") && got.stderr.contains("--control-token"), "{}", got.stderr);
    }
}

/// Seen before anything is dialed: the command line is wrong, not the app.
#[test]
fn a_bad_token_in_a_flag_is_a_usage_error() {
    let tmp = TestTokenDir::new("bad-flag").unwrap();
    for command in [&["mcp", "--connect", "1"][..], &["app", "ui.inspect", "--port", "1"]] {
        for (args, says) in [
            (&["--control-token", "bad-value"][..], "error: --control-token: the control token must have"),
            (&["--control-token", "--bad-value"], "error: --control-token needs a value"),
            (&["--control-token="], "error: --control-token: the control token is empty"),
            (&["--control-token-file="], "error: --control-token-file needs a file"),
        ] {
            let got = Running::start(&mut cli(&tmp, &[], &[command, args].concat())).ends("");
            assert!(!got.stderr.contains("bad-value"), "the value is repeated");
            assert_eq!((got.code, got.stdout.as_str()), (Some(2), ""), "{}", got.stderr);
            assert!(got.stderr.starts_with(says) && got.stderr.contains("\nUsage: "), "{}", got.stderr);
        }
        // The help was asked for, not a token spelled like it.
        for help in ["--help", "-h"] {
            let got = Running::start(&mut cli(&tmp, &[], &[command, &["--control-token", help]].concat())).ends("");
            assert_eq!((got.code, got.stderr.as_str()), (Some(0), ""), "{help}");
            assert!(got.stdout.contains(&format!("Usage: localsound-cli {}", command[0])), "{}", got.stdout);
        }
    }
}

/// `localsound_cli::run` is as if the variable were not set, whatever the environment holds, also for
/// the calls made later by a server that waits for the app. (This test binary again runs it, with the
/// variable that `main` would have taken away.)
#[test]
fn run_ignores_the_variable_of_the_environment() {
    const RUN: &str = "LOCALSOUND_TEST_RUN";
    if let Ok(port) = std::env::var(RUN) {
        std::process::exit(localsound_cli::run(["mcp", "--connect", &port], &mut std::io::stdout(), &mut std::io::stderr()));
    }
    let tmp = TestTokenDir::new("run").unwrap();
    let app = StandIn::with_chosen();
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    tmp.isolate(&mut cmd, &channel());
    cmd.env_remove(PORT).env(TOKEN, CHOSEN).env(RUN, &app.port).current_dir(tmp.path());
    let got = Running::start(cmd.args(["--exact", "connect::run_ignores_the_variable_of_the_environment", "--nocapture"])).ends(&inspect());
    assert!(got.stderr.contains("will retry on each call"), "{}", got.stderr);
    assert_eq!(app.methods(), Vec::<String>::new(), "the variable's token was sent");
    assert!(got.stdout.contains("no control token"), "{}", got.stdout);
}
