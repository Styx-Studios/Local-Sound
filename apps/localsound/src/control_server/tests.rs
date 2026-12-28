//! The control server's tests: the channel behind the suite's gate, and the lines after the token.
//! Every token lives in a `TestTokenDir`, removed when the test ends, never in the user's profile; no
//! test reads `LOCALSOUND_CONTROL_TOKEN` or the default port, and every wait has a deadline.

#[cfg(windows)]
use std::net::Shutdown;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use craft_mcp::control_auth::testing::TestTokenDir;
use craft_mcp::control_auth::{BUSY_CONNECTIONS, ConnectError, MAX_AUTH_LINE, REFUSED, TokenDir, TokenSource};
use craft_mcp::remote::Remote;
use localsound_automation::channel_name;

use super::*;

/// How long a test waits for what must happen. It only ends a test where it never does.
const WAIT: Duration = Duration::from_secs(20);

/// The gate's limits for a test: a refusal drains for 50 ms.
fn short_limits() -> AuthLimits {
    AuthLimits { refused_grace: Duration::from_millis(50), ..auth_limits() }
}

/// The channel on a free port before the window, its token generated in `tokens`.
fn listen_in(tokens: &TokenDir, limits: AuthLimits) -> (Control, Requests) {
    let control = Control::default();
    let requests = control.serve(bind(0).unwrap(), limits, |l| ServerToken::establish_with(l, None, Some(tokens))).unwrap();
    (control, requests)
}

/// [`listen_in`] `tmp`, with a window attached; and the port.
fn open_in(tmp: &TestTokenDir, limits: AuthLimits) -> (Control, Receiver<ControlRequest>, u16) {
    let (control, requests) = listen_in(&tmp.tokens(), limits);
    let port = requests.port;
    (control, requests.attach(&egui::Context::default()), port)
}

/// What `mcp --connect` sends, read from `tmp`'s folder only.
fn lookup_in(tmp: &TestTokenDir) -> TokenSource {
    TestTokenDir::lookup(&channel_name().unwrap(), tmp.tokens())
}

fn connect_to(port: u16, tmp: &TestTokenDir) -> Result<Remote, ConnectError> {
    Remote::connect_authenticated(&format!("127.0.0.1:{port}"), lookup_in(tmp))
}

/// [`connect_to`], again while the channel says it is full.
fn connect_when_free(port: u16, tmp: &TestTokenDir) -> Remote {
    let deadline = Instant::now() + WAIT;
    loop {
        match connect_to(port, tmp) {
            Ok(remote) => return remote,
            Err(ConnectError::Busy(_)) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => panic!("no place was freed for the next client: {e}"),
        }
    }
}

/// A connection of its own that has sent `bytes` in one write.
fn dial(port: u16, bytes: &[u8]) -> TcpStream {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_nodelay(true).unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    stream.set_write_timeout(Some(WAIT)).unwrap();
    stream.write_all(bytes).unwrap();
    stream
}

/// Every line the server answers to `text`, sent in one write, until it closes.
fn exchange(port: u16, text: &str) -> Vec<Value> {
    let mut all = String::new();
    // A timeout here means the server kept the connection open.
    dial(port, text.as_bytes()).read_to_string(&mut all).expect("the server answers and closes");
    all.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

/// The next line `client` reads, as JSON.
fn reply(client: &mut BufReader<TcpStream>) -> Value {
    let mut line = String::new();
    client.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

/// The handshake line with `token`.
fn auth(token: &str) -> String {
    json!({"id": 1, "method": "auth", "params": {"token": token}}).to_string()
}

/// The handshake line with the token `tmp` holds for `port`.
fn auth_for(port: u16, tmp: &TestTokenDir) -> String {
    auth(tmp.tokens().read_port(port).expect("the token file of the port").as_str())
}

/// The server's answer to [`auth`].
fn authenticated() -> Value {
    json!({"id": 1, "ok": true, "result": {"authenticated": true}})
}

fn refused() -> Value {
    json!({"ok": false, "error": REFUSED})
}

/// A stand-in window: it answers every request with its own method, until dropped.
struct Window {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Window {
    fn answering(requests: Receiver<ControlRequest>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            while !stopped.load(Ordering::SeqCst) {
                if let Ok(req) = requests.recv_timeout(Duration::from_millis(10)) {
                    // The client may be gone.
                    let _ = req.reply.send(json!({"ok": true, "result": req.method}));
                }
            }
        });
        Self { stop, thread: Some(thread) }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

const RUN: &str = r#"{"id":2,"method":"engine.execute","params":{"command":"track.new","params":{}}}"#;

/// Nothing reached the window, also not a little later.
fn assert_nothing_ran(requests: &Receiver<ControlRequest>) {
    if let Ok(req) = requests.recv_timeout(Duration::from_millis(300)) {
        panic!("`{}` reached the window", req.method);
    }
}

// The channel behind the gate.

#[test]
fn a_request_before_the_token_never_runs() {
    let tmp = TestTokenDir::new("no-auth").unwrap();
    let (_control, requests, port) = open_in(&tmp, short_limits());
    // A command as the first line and another behind it; then what
    // `fetch("http://127.0.0.1:PORT", {method: "POST", body})` puts on the wire.
    let http = format!("POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: text/plain\r\n\r\n{RUN}\n");
    for sent in [format!("{RUN}\n{RUN}\n"), http] {
        assert_eq!(exchange(port, &sent), [refused()]);
    }
    assert_nothing_ran(&requests);
}

#[test]
fn a_wrong_token_is_refused_and_the_request_behind_it_never_runs() {
    let tmp = TestTokenDir::new("wrong").unwrap();
    let (_control, requests, port) = open_in(&tmp, short_limits());
    assert_eq!(exchange(port, &format!("{}\n{RUN}\n", auth("not-the-token-of-this-run-0123456789"))), [refused()]);
    assert_nothing_ran(&requests);
}

#[test]
fn the_right_token_is_served_with_the_request_sent_alongside_it() {
    let tmp = TestTokenDir::new("right").unwrap();
    let (_control, requests, port) = open_in(&tmp, short_limits());
    let _window = Window::answering(requests);
    // The junk behind the request ends the connection, with the reason; what follows it never runs.
    let lines = exchange(port, &format!("{}\n{RUN}\nhello\n{RUN}\n", auth_for(port, &tmp)));
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(lines[0], authenticated());
    assert_eq!(lines[1], json!({"id": 2, "ok": true, "result": "engine.execute"}));
    assert!(lines[2]["error"].as_str().unwrap().contains("bad JSON"), "{lines:?}");
    // And the suite's bridge finds the token by itself.
    let mut remote = connect_to(port, &tmp).unwrap();
    assert_eq!(remote.call("ui.inspect", json!({})), Ok(json!("ui.inspect")));
}

/// The room for a plugin's state ([`MAX_LINE`]) is only for who has proved the token: before it, a
/// line past the handshake's own limit is refused without waiting for its end.
#[test]
fn a_long_line_is_accepted_only_after_the_token() {
    let tmp = TestTokenDir::new("long").unwrap();
    let (_control, requests, port) = open_in(&tmp, short_limits());
    // The right token, in a line that is too long and never ends.
    let padded = auth_for(port, &tmp).replacen('{', &format!("{{{}", " ".repeat(MAX_AUTH_LINE + 1)), 1);
    assert_eq!(exchange(port, &padded), [refused()]);
    assert_nothing_ran(&requests);

    let _window = Window::answering(requests);
    let long = json!({"id": 2, "method": "engine.execute", "params": {"state": "A".repeat(1 << 20)}});
    let mut client = BufReader::new(dial(port, format!("{}\n{long}\n", auth_for(port, &tmp)).as_bytes()));
    assert_eq!(reply(&mut client), authenticated());
    assert_eq!(reply(&mut client), json!({"id": 2, "ok": true, "result": "engine.execute"}));
}

/// With all of [`MAX_CONNECTIONS`] taken, a client with the right token is told `busy`, and the
/// request it sent along never runs.
#[test]
fn a_connection_past_the_limit_is_busy_and_runs_nothing() {
    let tmp = TestTokenDir::new("busy").unwrap();
    let (_control, requests, port) = open_in(&tmp, short_limits());
    assert_eq!(auth_limits().max_authenticated, MAX_CONNECTIONS);
    let held: Vec<Remote> = (0..MAX_CONNECTIONS).map(|n| connect_to(port, &tmp).unwrap_or_else(|e| panic!("connection {n}: {e}"))).collect();
    assert_eq!(exchange(port, &format!("{}\n{RUN}\n", auth_for(port, &tmp))), [json!({"ok": false, "error": BUSY_CONNECTIONS})]);
    assert_nothing_ran(&requests);
    drop(held);
}

#[test]
fn an_idle_connection_gives_its_place_back() {
    let tmp = TestTokenDir::new("idle").unwrap();
    let limits = AuthLimits { max_authenticated: 1, idle_timeout: Some(Duration::from_millis(100)), ..short_limits() };
    let (_control, requests, port) = open_in(&tmp, limits);
    let lines = exchange(port, &format!("{}\n{{\"method\":\"engine.execute\"", auth_for(port, &tmp)));
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[1]["error"].as_str().unwrap().contains("idle"), "{lines:?}");
    assert_nothing_ran(&requests);
    drop(connect_when_free(port, &tmp));
}

/// What the handshake read past its line is not lost, wherever the packet ended.
#[test]
fn a_request_split_after_the_token_is_put_together() {
    let tmp = TestTokenDir::new("split").unwrap();
    let (_control, requests, port) = open_in(&tmp, short_limits());
    let _window = Window::answering(requests);
    let (first, second) = RUN.split_at(20);
    let mut client = BufReader::new(dial(port, format!("{}\n{first}", auth_for(port, &tmp)).as_bytes()));
    assert_eq!(reply(&mut client), authenticated());
    client.get_mut().write_all(format!("{second}\n").as_bytes()).unwrap();
    assert_eq!(reply(&mut client), json!({"id": 2, "ok": true, "result": "engine.execute"}));
}

#[test]
fn the_token_file_lives_as_long_as_the_channel() {
    let tmp = TestTokenDir::new("file").unwrap();
    let (control, _requests, port) = open_in(&tmp, short_limits());
    let file = tmp.tokens().file_for_port(port);
    assert!(file.is_file(), "{}", file.display());
    drop(control);
    assert!(!file.exists(), "the file goes with the channel");
    assert!(bind(port).is_ok(), "the port was closed");

    // The same through the handle, as the window's exit does; closing twice is harmless.
    let (control, _requests, port) = open_in(&tmp, short_limits());
    let file = tmp.tokens().file_for_port(port);
    assert!(file.is_file());
    let handle = control.handle();
    std::thread::spawn(move || handle.close()).join().unwrap();
    assert!(!file.exists());
    drop(control);
}

/// The token file goes while the port is still held: nobody can take the port and be sent the token
/// that a client reads in the file. Closed over and over, with another thread waiting for the port.
#[test]
fn the_token_file_is_gone_before_the_port_is_free() {
    let tmp = TestTokenDir::new("order").unwrap();
    for _ in 0..30 {
        let (control, _requests, port) = open_in(&tmp, short_limits());
        let file = tmp.tokens().file_for_port(port);
        let (looking, started) = sync_channel(0);
        let next = std::thread::spawn(move || {
            looking.send(()).unwrap();
            let deadline = Instant::now() + WAIT;
            while Instant::now() < deadline {
                if let Ok(_mine) = TcpListener::bind(("127.0.0.1", port)) {
                    return Some(file.exists());
                }
            }
            None
        });
        started.recv().unwrap();
        drop(control);
        assert_eq!(next.join().unwrap(), Some(false), "the port was free (`None`: never) with the token still in its file");
    }
}

/// The system Quit ends the process from inside the event loop, so `main` never drops its [`Control`]:
/// the window's `on_exit` closes the channel. (No window and no audio: `on_exit` needs neither.)
#[test]
fn the_windows_exit_closes_the_channel() {
    let tmp = TestTokenDir::new("on-exit").unwrap();
    let (control, _requests, port) = open_in(&tmp, short_limits());
    let file = tmp.tokens().file_for_port(port);
    assert!(file.is_file());
    let mut app = crate::App {
        sound: localsound_ui_egui::SoundApp::new(localsound_engine::Engine::default(), None, Default::default()),
        logger: None,
        env: crate::env::Env { no_prefs: crate::switch::Switch::On, ..Default::default() },
        frame: craft_window::Frame::Desktop,
        control: control.handle(),
        saved_theme: crate::ThemeMode::Dark,
        #[cfg(target_os = "macos")]
        menu: None,
    };
    eframe::App::on_exit(&mut app);
    assert!(!file.exists(), "the token file is left behind");
    assert!(bind(port).is_ok(), "the port is still open");
    drop(control);
}

#[test]
fn a_taken_port_is_not_opened() {
    let held = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = held.local_addr().unwrap().port();
    let e = bind(port).unwrap_err();
    assert!(e.contains(&format!("failed to bind 127.0.0.1:{port}")), "{e}");
}

/// A bad token in the variable is said before the port is looked at, and never repeated.
#[test]
fn a_bad_variable_keeps_the_channel_closed() {
    let held = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = held.local_addr().unwrap().port();
    let Err(e) = Control::default().open(port, None, Some("bad-value".into())) else { panic!("the channel opened") };
    assert!(e.contains("LOCALSOUND_CONTROL_TOKEN") && e.contains("stays closed"), "{e}");
    assert!(!e.contains("bad-value"), "the value is repeated");
}

/// Scripts read the port from this line; a closed standard output is not an error.
#[test]
fn the_port_is_announced_on_one_line() {
    let mut out = Vec::new();
    announce(&mut out, 50494);
    assert_eq!(String::from_utf8(out).unwrap(), "LOCALSOUND_CONTROL_PORT=50494\n");
    struct Closed;
    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
    }
    announce(&mut Closed, 50494);
}

/// The programs other crates start (the update helper, the system's file dialogs and openers) go
/// without the variable: it is gone from the environment before `main` does anything else.
#[test]
fn main_takes_the_token_variable_away_first() {
    let src = include_str!("../main.rs");
    let main = src.split("\nfn main() ").nth(1).unwrap();
    let removed = main.find("std::env::remove_var(name.env_var())").expect("`main` leaves the variable in the environment");
    for later in ["self_update::finish(", "logging::install(", "std::env::args_os()", "Env::read()"] {
        assert!(removed < main.find(later).unwrap(), "`{later}` runs before the variable is gone");
    }
}

/// The app's own crate starts no program. One that is added must take the variable out of the
/// child's environment (`env_remove`), whatever `main` did, and change this test.
#[test]
fn the_app_starts_no_program_of_its_own() {
    let mut folders = vec![std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")];
    let mut seen = 0;
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("control_server/tests.rs") {
                seen += 1;
                let src = std::fs::read_to_string(&path).unwrap();
                assert!(!src.contains("process::Command") && !src.contains("Command::new("), "{} starts a program", path.display());
            }
        }
    }
    assert!(seen > 5, "the sources were not found");
}

/// A request that comes before the window waits for it: attaching the window's context asks for the
/// frame that answers it.
#[test]
fn a_request_before_the_window_is_answered_after_attach() {
    let tmp = TestTokenDir::new("early").unwrap();
    let (_control, early) = listen_in(&tmp.tokens(), short_limits());
    let mut remote = connect_to(early.port, &tmp).unwrap();
    let client = std::thread::spawn(move || remote.call("ui.inspect", json!({})));
    // It is in the queue before there is a window: taken out to see that, and put back.
    let req = early.requests.recv_timeout(WAIT).unwrap();
    let (queue, requests) = sync_channel(1);
    queue.send(req).unwrap();
    let early = Requests { requests, ..early };

    let ctx = egui::Context::default();
    let (woken, frames) = std::sync::mpsc::channel();
    ctx.set_request_repaint_callback(move |_| {
        // The test may be over.
        let _ = woken.send(());
    });
    assert!(frames.try_recv().is_err());
    let requests = early.attach(&ctx);
    assert!(frames.try_recv().is_ok(), "no frame was asked for: the request would wait for an unrelated one");
    // What that frame does.
    let req = requests.try_recv().unwrap();
    req.reply.send(json!({"ok": true, "result": 7})).unwrap();
    assert_eq!(client.join().unwrap(), Ok(json!(7)));
}

/// The Windows build has no standard error: the log says where the token is, and never the token.
#[test]
fn opening_the_channel_logs_the_token_file() {
    let tmp = TestTokenDir::new("log").unwrap();
    // The only test of this binary that installs the app's logger; not with the user's own filter.
    let logger = crate::logging::install(None).unwrap();
    let log = logger.attach_dir(&tmp.path().join("logs")).unwrap();
    let (_control, _requests, port) = open_in(&tmp, short_limits());
    let text = std::fs::read_to_string(log).unwrap();
    // Lets go of the file, so that the folder can be removed.
    logger.no_file();
    let file = tmp.tokens().file_for_port(port);
    assert!(text.contains(&format!("listening on 127.0.0.1:{port}")), "{text}");
    assert!(text.contains(&file.display().to_string()), "{text}");
    let token = tmp.tokens().read_port(port).unwrap();
    assert!(!text.contains(token.as_str()), "the token is in the log");
}

/// `findstr` echoing its standard input: a program that lives until the test closes that pipe.
#[cfg(windows)]
fn long_lived() -> std::process::Command {
    let mut command = std::process::Command::new("findstr");
    command.arg("^");
    command
}

/// A program started while a client is connected doesn't keep the connection open: when the server
/// closes it, the client sees that at once, not when the program exits.
#[cfg(windows)]
#[test]
fn a_program_started_meanwhile_does_not_hold_the_connection_open() {
    use std::process::Stdio;
    let tmp = TestTokenDir::new("inherit").unwrap();
    let (_control, requests, port) = open_in(&tmp, short_limits());
    let _window = Window::answering(requests);
    let mut client = BufReader::new(dial(port, format!("{}\n{RUN}\n", auth_for(port, &tmp)).as_bytes()));
    client.get_ref().set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    assert_eq!(reply(&mut client), authenticated());
    // Answered: the connection is past the handshake, in the hands of the server's loop.
    assert_eq!(reply(&mut client)["id"], 2);
    let mut program = long_lived().stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    // Junk makes the server answer once and close.
    client.get_mut().write_all(b"hello\n").unwrap();
    let t0 = Instant::now();
    let mut text = String::new();
    let read = client.read_to_string(&mut text);
    let waited = t0.elapsed();
    let alive = program.try_wait().unwrap().is_none();
    drop(program.stdin.take());
    program.wait().unwrap();
    assert!(alive, "the program had ended: nothing was tested");
    assert!(read.is_ok(), "the close must be clean, not a reset or a wait: {read:?}");
    assert!(text.contains("closing the connection"), "{text}");
    assert!(waited < Duration::from_secs(4), "the client saw the close only after {waited:?}");
}

/// The same for a program started during the handshake, while the server waits for the token.
#[cfg(windows)]
#[test]
fn a_program_started_before_the_token_does_not_hold_the_connection_open() {
    use std::process::Stdio;
    let tmp = TestTokenDir::new("inherit-early").unwrap();
    let (_control, requests, port) = open_in(&tmp, short_limits());
    let _window = Window::answering(requests);
    let mut client = BufReader::new(dial(port, b""));
    client.get_ref().set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    // Taken by the server, and waiting for its token.
    std::thread::sleep(Duration::from_millis(300));
    let mut program = long_lived().stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    client.get_mut().write_all(format!("{}\n{RUN}\n", auth_for(port, &tmp)).as_bytes()).unwrap();
    assert_eq!(reply(&mut client), authenticated());
    assert_eq!(reply(&mut client)["id"], 2);
    // Nothing more to ask: the server has no reason to refuse, and closes.
    client.get_ref().shutdown(Shutdown::Write).unwrap();
    let t0 = Instant::now();
    let mut text = String::new();
    let read = client.read_to_string(&mut text);
    let waited = t0.elapsed();
    let alive = program.try_wait().unwrap().is_none();
    drop(program.stdin.take());
    program.wait().unwrap();
    assert!(alive, "the program had ended: nothing was tested");
    assert!(read.is_ok() && text.is_empty(), "{read:?} {text}");
    assert!(waited < Duration::from_secs(4), "the client saw the close only after {waited:?}");
}

/// The same for an app that closes: the program it started runs on, and the client sees the end of
/// the connection when the app ends. (This test binary again is the app; its program echoes the
/// test's pipe, so it is alive while the client looks and ends with the test, also a failed one.)
#[cfg(windows)]
#[test]
fn the_connection_ends_with_the_app_while_a_program_it_started_runs() {
    use std::process::{Command, Stdio};
    const APP: &str = "LOCALSOUND_TEST_APP_ENDS";
    if let Some(tokens) = std::env::var_os(APP).map(std::path::PathBuf::from) {
        let (control, requests) = listen_in(&TokenDir::at(tokens), short_limits());
        println!("port {}", requests.port);
        let requests = requests.attach(&egui::Context::default());
        // Never answered: the app ends with the request in hand.
        let _req = requests.recv_timeout(WAIT).unwrap();
        drop(long_lived().spawn().unwrap());
        control.handle().close();
        std::process::exit(0);
    }
    let tmp = TestTokenDir::new("app-ends").unwrap();
    let tokens = tmp.path().join("tokens");
    let mut app = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "control_server::tests::the_connection_ends_with_the_app_while_a_program_it_started_runs", "--nocapture"])
        .env(APP, &tokens)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut echo = app.stdin.take().unwrap();
    let mut said = BufReader::new(app.stdout.take().unwrap());
    // Bounded by the child's own deadline: without a request it ends after `WAIT`.
    let port: u16 = loop {
        let mut line = String::new();
        assert!(said.read_line(&mut line).unwrap() > 0, "the app ended without a channel");
        if let Some((_, port)) = line.split_once("port ") {
            break port.trim().parse().unwrap();
        }
    };
    let token = TokenDir::at(tokens).read_port(port).unwrap();
    let mut client = BufReader::new(dial(port, format!("{}\n{RUN}\n", auth(token.as_str())).as_bytes()));
    client.get_ref().set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    assert_eq!(reply(&mut client), authenticated());
    assert!(app.wait().unwrap().success());
    let t0 = Instant::now();
    let mut rest = String::new();
    let end = client.read_to_string(&mut rest);
    let waited = t0.elapsed();
    writeln!(echo, "still running").unwrap();
    drop(echo);
    let mut echoed = String::new();
    said.read_to_string(&mut echoed).unwrap();
    assert!(echoed.contains("still running"), "the program had ended: nothing was tested");
    assert!(waited < Duration::from_secs(4), "the app was gone, and the client was still waiting after {waited:?} ({end:?})");
    assert!(rest.is_empty(), "{rest}");
}

// The requests that wait for the window.

/// The queue is bounded: a request that finds it full is refused, never waited for, and a window that
/// is gone ends the connection.
#[test]
fn a_full_queue_refuses_and_a_closed_one_ends_the_connection() {
    let (tx, requests) = sync_channel(1);
    let (waiting, _reply) = ControlRequest::new("first", json!({}));
    tx.try_send(waiting).unwrap();
    let full = ask(&tx, &OnceLock::new(), "second".into(), json!({}), WAIT).unwrap();
    assert_eq!(full, json!({"ok": false, "error": "control queue full"}));
    assert_eq!(requests.try_recv().unwrap().method, "first");
    let late = ask(&tx, &OnceLock::new(), "third".into(), json!({}), Duration::from_millis(20)).unwrap();
    assert_eq!(late, json!({"ok": false, "error": "timeout"}));
    drop(requests);
    assert_eq!(ask(&tx, &OnceLock::new(), "fourth".into(), json!({}), WAIT), None);
}

/// A request the app lets go of without an answer (it is closing) is not one it was too slow for.
#[test]
fn a_dropped_request_is_not_a_timeout() {
    let (tx, requests) = sync_channel(1);
    let app = std::thread::spawn(move || {
        drop(requests.recv_timeout(WAIT).unwrap());
        requests
    });
    let reply = ask(&tx, &OnceLock::new(), "ui.inspect".into(), json!({}), WAIT).unwrap();
    assert_eq!(reply, json!({"ok": false, "error": "the app dropped the request"}));
    drop(app.join().unwrap());
}

/// The suite's bridge gives a reply up after 90 s: the server says `timeout` before that, so the
/// client hears why instead of losing the connection.
#[test]
fn the_server_gives_up_before_its_client_does() {
    assert!(REPLY_TIMEOUT + Duration::from_secs(5) <= Duration::from_secs(90));
}

// The lines after the token.

/// [`serve_lines`] on `input`, the refusal written as a line of its own; and the methods that ran.
fn run(input: &[u8]) -> (Vec<Value>, Vec<String>) {
    let (mut out, mut calls) = (Vec::new(), Vec::new());
    let refused = serve_lines(&mut BufReader::new(input), &mut out, |method, _params| {
        calls.push(method);
        Some(json!({"ok": true}))
    });
    if let Some(why) = refused {
        writeln!(out, "{}", json!({"ok": false, "error": why})).unwrap();
    }
    (String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect(), calls)
}

#[test]
fn requests_are_answered_in_order_with_their_ids() {
    let (replies, calls) = run(b"{\"id\":3,\"method\":\"ping\"}\r\n\n{\"id\":\"b\",\"method\":\"pong\"}\n{\"params\":{}}");
    // A request without a method reaches the app, which answers that it doesn't know it.
    assert_eq!(calls, ["ping", "pong", ""]);
    let ids: Vec<&Value> = replies.iter().map(|r| &r["id"]).collect();
    assert_eq!(ids, [&json!(3), &json!("b"), &Value::Null], "{replies:?}");
}

#[test]
fn a_line_that_is_not_a_request_ends_the_connection() {
    for (junk, says) in [
        (&b"POST / HTTP/1.1\r\n\r\n{\"id\":1,\"method\":\"ping\"}\n"[..], Some("bad JSON")),
        (b"\"ping\"\n{\"id\":1,\"method\":\"ping\"}\n", Some("not a JSON object")),
        // Bytes that aren't UTF-8 end it without a word.
        (b"\xff\xfe\n{\"id\":1,\"method\":\"ping\"}\n", None),
    ] {
        let (replies, calls) = run(junk);
        assert!(calls.is_empty(), "nothing may run: {calls:?}");
        match says {
            Some(says) => assert!(replies.len() == 1 && replies[0]["error"].as_str().unwrap().contains(says), "{replies:?}"),
            None => assert!(replies.is_empty(), "{replies:?}"),
        }
    }
}

#[test]
fn lines_are_read_up_to_the_limit() {
    let mut buf = Vec::new();
    let mut input: &[u8] = b"aaaaaaaaaa\nbb\r\ncc";
    assert_eq!(read_bounded_line(&mut input, &mut buf, 10), Ok(true));
    assert_eq!(buf, b"aaaaaaaaaa", "a line exactly at the limit is accepted");
    assert_eq!(read_bounded_line(&mut input, &mut buf, 10), Ok(true));
    assert_eq!(buf, b"bb", "CRLF is stripped");
    assert_eq!(read_bounded_line(&mut input, &mut buf, 10), Ok(true));
    assert_eq!(buf, b"cc", "a last line without a newline is still read");
    assert_eq!(read_bounded_line(&mut input, &mut buf, 10), Ok(false), "then end of stream");
}

#[test]
fn an_overlong_line_is_refused_without_reading_the_rest() {
    let mut buf = Vec::new();
    let long = [b'x'; 100];
    let mut input: &[u8] = &long;
    assert!(read_bounded_line(&mut input, &mut buf, 10).is_err());
    assert!(buf.len() <= 11, "at most limit + 1 bytes are buffered, got {}", buf.len());
    assert_eq!(input.len(), 100 - 11, "the rest of the line is left unread");
}

#[test]
fn the_largest_plugin_state_fits_in_a_line() {
    let state = localsound_engine::model::b64::MAX_DECODED_BYTES.div_ceil(3) * 4;
    let request = json!({"id": 1, "method": "engine.execute", "params": {"command": "mix.insert_state", "params": {"track": "Audio 1", "slot": 0, "state": ""}}});
    assert!(state + request.to_string().len() <= MAX_LINE);
}
