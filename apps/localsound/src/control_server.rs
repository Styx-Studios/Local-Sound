//! Loopback JSON-lines control server: one request per line, one reply per line.
//! This is the transport the MCP server (`localsound-cli mcp --connect PORT`) wraps.
//!
//! Reaching the port is not enough to drive the app: every connection goes through the suite's gate
//! (`craft_mcp::control_auth::Gate`), and its first line must be
//! `{"id":…,"method":"auth","params":{"token":"…"}}` with the run's token. One that doesn't send it is
//! answered `authentication required` (or `busy`, when the places are taken) and closed before anything
//! it sent runs. The token is `--control-token`'s, else `LOCALSOUND_CONTROL_TOKEN`'s, else a random one
//! written to `control-<port>.token` in the user's folder ([`Control::open`]); without a token the
//! channel does not open. The accept loop and the handshake are the suite's; what follows the token is
//! this file's.
//!
//! Lines are bounded ([`MAX_LINE`], and far less before the token): a longer one is refused and the
//! connection closed, without buffering the rest. So is the number of connections served at once
//! ([`MAX_CONNECTIONS`]). A line that isn't a JSON object ends the connection after one error reply.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use craft_mcp::control_auth::{AcceptLoop, AuthLimits, Gate, GateEvent, ServerToken, Token};
use localsound_automation::channel_name;
use localsound_ui_egui::ControlRequest;
use serde_json::{Value, json};

/// Longest accepted request line (bytes, without the newline), once the token is proved. The largest
/// payload a request carries is a plugin state for `mix.insert_state`: base64 of at most
/// `b64::MAX_DECODED_BYTES` (64 MiB, so about 85 MiB of text). Room for that and 1 MiB of JSON around
/// it; replies (screenshots) aren't bounded by this.
const MAX_LINE: usize = localsound_engine::model::b64::MAX_DECODED_BYTES.div_ceil(3) * 4 + (1 << 20);
// With MAX_CONNECTIONS, at most 1.5 GiB of request lines are buffered at once.
const _: () = assert!(MAX_LINE <= 96 << 20);
/// Authenticated connections served at once; a further one is told `busy` and closed.
const MAX_CONNECTIONS: usize = 16;
/// Requests that may wait for the UI thread. Each connection handles one request at a time, so
/// this matches [`MAX_CONNECTIONS`] and makes the transport's bound explicit instead of relying
/// on an unbounded channel.
const MAX_QUEUED_REQUESTS: usize = MAX_CONNECTIONS;
/// How long a request waits for its reply: less than the 90 s the suite's client waits, so the client
/// reads `timeout` rather than losing the connection.
const REPLY_TIMEOUT: Duration = Duration::from_secs(80);

/// The gate's limits: the suite's own (10 s to send the token, 10 min idle), with this server's
/// [`MAX_CONNECTIONS`].
fn auth_limits() -> AuthLimits {
    AuthLimits { max_authenticated: MAX_CONNECTIONS, ..AuthLimits::default() }
}

/// The open channel: the run's token and the accept loop. Field order is drop order: the token file goes
/// while the port is still held, so nobody can take the port and be sent the token by a client that
/// reads the file. A client that comes in between finds no token, or, with the one it read before, is
/// served as any other that is connected when the app ends.
struct Open {
    _token: ServerToken,
    _accepting: AcceptLoop,
}

/// The app's control channel, open or not. `main` keeps it: dropping it closes the channel, which
/// removes the token file, stops the accept loop and closes the port. A path that ends the process
/// without coming back to `main` closes it through a [`Handle`]. When the process is killed, or the
/// session ends under it, the file stays until the next run on the same port replaces it.
#[derive(Default)]
pub struct Control(Handle);

/// Closes the channel from wherever the process is about to end.
#[derive(Clone, Default)]
pub struct Handle(Arc<Mutex<Option<Open>>>);

impl Handle {
    /// Remove the token file and stop the accept loop. Nothing to do when it is closed already.
    pub fn close(&self) {
        let open = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        // Outside the lock: the stop waits for the loop's thread.
        drop(open);
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl Control {
    pub fn handle(&self) -> Handle {
        self.0.clone()
    }

    /// Listen on `127.0.0.1:port` (0 picks a free one) with the run's token: `flag`
    /// (`--control-token`), else `variable` (what `LOCALSOUND_CONTROL_TOKEN` held; an invalid one is an
    /// error naming it), else a generated one written to the user's folder. The port is printed on
    /// standard output. Connections are authenticated from now on; their requests wait for the window
    /// ([`Requests::attach`]). Fails when the port is taken, and when no token can be set up: the
    /// channel never opens without one.
    pub fn open(&self, port: u16, flag: Option<Token>, variable: Option<OsString>) -> Result<Requests, String> {
        let name = channel_name()?;
        if flag.is_none() {
            // Before the port is taken; `establish` reads it the same way.
            name.token_from_variable(variable.clone()).map_err(|e| no_token(port, &e))?;
        }
        let requests = self.serve(bind(port)?, auth_limits(), |listener| ServerToken::establish_with_variable(&name, listener, flag, variable))?;
        announce(&mut std::io::stdout(), requests.port);
        Ok(requests)
    }

    /// [`Control::open`] on a bound `listener`, with the token set up by `establish` (tests: short
    /// limits, and a temporary folder instead of the user's own).
    fn serve(
        &self,
        listener: TcpListener,
        limits: AuthLimits,
        establish: impl FnOnce(&TcpListener) -> std::io::Result<ServerToken>,
    ) -> Result<Requests, String> {
        let port = listener.local_addr().map_err(|e| format!("control listener: {e}"))?.port();
        // The listener is dropped (the port closed) when this fails.
        let token = establish(&listener).map_err(|e| no_token(port, &e))?;
        for stale in token.stale_files() {
            // A file an earlier run left, which a client may still read; never a token.
            log::warn!("{stale}");
        }
        let (tx, requests) = sync_channel::<ControlRequest>(MAX_QUEUED_REQUESTS);
        let ui: Arc<OnceLock<egui::Context>> = Arc::default();
        let idle = limits.idle_timeout;
        let gate = Gate::with_limits(token.token().clone(), limits).on_event(reporter());
        let (refusing, window) = (gate.clone(), Arc::clone(&ui));
        let accepting = gate
            .spawn(listener, move |reader, stream| {
                serve_connection(&refusing, reader, stream, idle, |method, params| ask(&tx, &window, method, params, REPLY_TIMEOUT));
            })
            .map_err(|e| format!("cannot start the control listener: {e}"))?;
        // The log says where the token is, never the token.
        log::info!("control server listening on 127.0.0.1:{port}");
        match token.file() {
            Some(file) => log::info!("control token in {}", file.display()),
            None => log::info!("control token chosen with --control-token or LOCALSOUND_CONTROL_TOKEN"),
        }
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(Open { _token: token, _accepting: accepting });
        Ok(Requests { requests, ui, port })
    }
}

/// The requests of an open channel, before the window exists to answer them.
pub struct Requests {
    requests: Receiver<ControlRequest>,
    ui: Arc<OnceLock<egui::Context>>,
    /// The port it listens on.
    port: u16,
}

impl Requests {
    /// Wake `ctx` for every request from now on, and once now for those that came earlier; the
    /// window's frames answer what the receiver holds.
    pub fn attach(self, ctx: &egui::Context) -> Receiver<ControlRequest> {
        // Set once: `attach` consumes the only `Requests` of the channel.
        let _ = self.ui.set(ctx.clone());
        ctx.request_repaint();
        self.requests
    }
}

/// Say the real port on `out`, for the scripts that start the app with port 0. Never the token. (Not
/// `println!`, which panics when standard output is closed.)
fn announce(out: &mut impl Write, port: u16) {
    let _ = writeln!(out, "LOCALSOUND_CONTROL_PORT={port}").and_then(|()| out.flush());
}

/// Why the channel has no token for `port`: it stays closed.
fn no_token(port: u16, why: &dyn std::fmt::Display) -> String {
    format!("cannot set up the control token for 127.0.0.1:{port}: {why} (the control channel stays closed)")
}

fn bind(port: u16) -> Result<TcpListener, String> {
    TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("control server failed to bind 127.0.0.1:{port}: {e} (choose another port)"))
}

/// The gate's callback: what the user needs to hear (the listener failing, the machine out of
/// threads), handed to a thread of its own that logs it. The callback runs on the gate's threads,
/// the accepting one included, and the log writes to standard error, which blocks when that is a
/// full pipe: so it only `try_send`s to a bounded channel, dropping the line when it is full, and
/// never panics. Floods and handshakes are routine and not logged. The thread ends with the gate.
fn reporter() -> impl Fn(GateEvent) + Send + Sync + 'static {
    let (report, reports) = sync_channel::<String>(64);
    let logging = std::thread::Builder::new().name("control-log".into()).spawn(move || {
        for line in reports {
            log::warn!("control server: {line}");
        }
    });
    // No thread: the receiver is gone and every `try_send` fails; nothing is logged.
    drop(logging);
    move |event| {
        let worth_saying = match &event {
            GateEvent::AcceptFailed { retry_in, .. } => !retry_in.is_zero(),
            GateEvent::NoThread { .. } => true,
            _ => false,
        };
        if worth_saying {
            // Full or closed: the line is dropped rather than waited for.
            let _ = report.try_send(format!("{event:?}"));
        }
    }
}

/// Queue a request for the UI thread, wake `window` when there is one, and wait for the reply. `None`
/// when the app no longer takes requests.
fn ask(tx: &SyncSender<ControlRequest>, window: &OnceLock<egui::Context>, method: String, params: Value, timeout: Duration) -> Option<Value> {
    let (req, reply) = ControlRequest::new(method, params);
    match tx.try_send(req) {
        Ok(()) => {
            // A window attached after this look asks for a frame itself, with the request in the queue.
            if let Some(ctx) = window.get() {
                ctx.request_repaint();
            }
            Some(reply.recv_timeout(timeout).unwrap_or_else(|e| {
                let why = match e {
                    RecvTimeoutError::Timeout => "timeout",
                    // Its window is closing.
                    RecvTimeoutError::Disconnected => "the app dropped the request",
                };
                json!({"ok": false, "error": why})
            }))
        }
        // Refuse rather than grow or block: the UI drains a bounded batch each tick.
        Err(TrySendError::Full(_)) => Some(json!({"ok": false, "error": "control queue full"})),
        Err(TrySendError::Disconnected(_)) => None,
    }
}

/// Read one `\n`-terminated line of at most `max` bytes into `buf` (newline stripped).
/// `Ok(false)` at end of stream; `Err` when the line is too long or the read fails.
fn read_bounded_line(reader: &mut impl BufRead, buf: &mut Vec<u8>, max: usize) -> Result<bool, String> {
    buf.clear();
    // `take` bounds the bytes buffered for one line: a peer can't make us allocate more than `max`.
    let limit = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
    let n = reader.take(limit).read_until(b'\n', buf).map_err(|e| match e.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => "control connection idle for too long; closing the connection".to_string(),
        _ => e.to_string(),
    })?;
    if n == 0 {
        return Ok(false);
    }
    if buf.last() == Some(&b'\n') {
        buf.pop();
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
        return Ok(true);
    }
    if buf.len() > max {
        return Err(format!("request line longer than {max} bytes; closing the connection"));
    }
    // Last line without a newline, then end of stream.
    Ok(true)
}

/// Serve one authenticated client until it leaves, the app does, or it sends what is not a request.
///
/// Reads and writes go through the one `stream` (`&TcpStream` is `Read` and `Write`), not the pair
/// the gate hands over: on Windows `reader`'s socket, a `try_clone`, is an inheritable handle, so
/// every program the app starts while a client is connected (the browser, the update helper) would
/// keep a copy of the connection, and the client would see the app close only when that program exits.
fn serve_connection(
    gate: &Gate,
    reader: BufReader<TcpStream>,
    mut stream: TcpStream,
    idle: Option<Duration>,
    handle: impl FnMut(String, Value) -> Option<Value>,
) {
    // What came with the handshake and is already out of the socket.
    let early = reader.buffer().to_vec();
    drop(reader);
    // The gate set it on `reader`'s handle; on Windows the two don't share it.
    if let Err(e) = stream.set_read_timeout(idle) {
        log::warn!("control connection closed: could not set its idle timeout: {e}");
        return;
    }
    let refused = serve_lines(&mut BufReader::new(early.as_slice().chain(&stream)), &mut &stream, handle);
    if let Some(why) = refused
        && let Ok(copy) = stream.try_clone()
    {
        // A copy again, for the moment it takes to say why and let the client read it.
        gate.refuse_and_close(&mut BufReader::new(copy), &mut stream, &why);
    }
    // Ends the connection itself, not just this handle: a program started during the handshake has
    // a copy too. Fails when the client is gone.
    let _ = stream.shutdown(Shutdown::Write);
}

/// Answer newline-delimited JSON requests from `reader` on `out`: `handle` gets `(method, params)` and
/// returns the reply object (the request's `id` is added here). Stops at end of stream, invalid UTF-8,
/// when `handle` returns `None` (the app is gone), and at the first line that isn't a JSON object or
/// is too long: then the reason to refuse it with comes back, and nothing after it is read.
fn serve_lines(reader: &mut impl BufRead, out: &mut impl Write, mut handle: impl FnMut(String, Value) -> Option<Value>) -> Option<String> {
    let mut buf = Vec::new();
    loop {
        match read_bounded_line(reader, &mut buf, MAX_LINE) {
            Ok(true) => {}
            Ok(false) => return None,
            Err(e) => return Some(e),
        }
        // Bytes that aren't UTF-8 end the connection, as `BufRead::lines` did.
        let line = std::str::from_utf8(&buf).ok()?;
        if line.trim().is_empty() {
            continue;
        }
        let msg = match serde_json::from_str::<Value>(line) {
            Ok(msg) if msg.is_object() => msg,
            Ok(_) => return Some("request is not a JSON object; closing the connection".into()),
            Err(e) => return Some(format!("bad JSON: {e}; closing the connection")),
        };
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("").to_string();
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let mut reply = handle(method, params)?;
        if let Some(o) = reply.as_object_mut() {
            o.insert("id".into(), id);
        }
        if writeln!(out, "{reply}").and_then(|()| out.flush()).is_err() {
            return None;
        }
    }
}

#[cfg(test)]
mod tests;
