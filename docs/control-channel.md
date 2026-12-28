# Control channel

`localsound --control 7979` (or `LOCALSOUND_CONTROL_PORT=7979`) lets a program on this computer drive the running
app: every command, the windows, a screenshot. It is a JSON-lines server on `127.0.0.1`, off unless you ask for
it. `--control 0` picks a free port. The app prints the port it listens on as its only line on standard output,
`LOCALSOUND_CONTROL_PORT=<port>`, before the window opens.

After the [handshake](#authentication), one request per line and one reply per line, in order:

```text
→ {"id": 2, "method": "engine.execute", "params": {"command": "track.new", "params": {"count": 2}}}
← {"id": 2, "ok": true, "result": …}
← {"id": 3, "ok": false, "error": "unknown command `nope`"}
```

The methods are listed at the top of `crates/ui-egui/src/control.rs`; the transport is
`apps/localsound/src/control_server.rs`, and the handshake and the accept loop are the suite's
(`craft_mcp::control_auth`, `libs/craft-libs/crates/mcp`).

## Authentication

Any program on the computer can reach a loopback port, so the first line of every connection must prove the run's
token. Nothing else runs before it:

```json
{"id": 1, "method": "auth", "params": {"token": "<token>"}}
```

The answer is `{"id": 1, "ok": true, "result": {"authenticated": true}}`, and requests follow on the same
connection; they may be sent in the same write as the handshake. Any other first line, one longer than 4 KiB and a
wrong token get `{"ok": false, "error": "authentication required"}` and the connection is closed: what was sent
after it never runs. That also stops a web page, whose request to the port starts with an HTTP line.

The token is the first of these that is there:

1. `--control-token <token>`, at least 16 bytes. Other programs can read a command line, so prefer the next two;
2. the variable `LOCALSOUND_CONTROL_TOKEN`, read only without the flag. Both programs take it out of their
   environment as they start, so nothing they open inherits it;
3. a random one for this run, written to `control-<port>.token` in your own folder: `%USERPROFILE%\.localsound` on
   Windows, `$XDG_RUNTIME_DIR/localsound`, else `~/.cache/localsound`, elsewhere. On Linux and macOS only you can
   read the file; on Windows it has the permissions of your profile, which the computer's administrators and
   `SYSTEM` can read too.

The log (standard error and `logs/localsound.log` in the settings folder) says where the token is, never the
token. The file is removed when the app closes. It stays when the process is killed or the Windows session ends with
the app open; the next run on that port replaces it. The token is the same for every client and gives the whole channel, which
reads and writes the files your account can: give it only to programs you trust with that.

**After an update** installs itself, the app starts again with the same session, `--no-audio` and `--control <port>`
when it had them, but never with a token you chose: any program can read a command line, and the token of
`LOCALSOUND_CONTROL_TOKEN` left the environment as the app started. The channel comes back on that port with a new
generated token, in the file. With `--control 0` the port is a new one too. A client that keeps a token must read the
file again; start the app yourself after an update to have your own token back.

An update that is accepted waits while the app has open work: unsaved changes, playback, a take, a bounce, an import, a
dialog, a field in use, and a request of this channel still being carried out.

## What stops the app

These stop the app before the channel and the window open, with exit status 2 and the reason on standard error
and in the log file:

- a port that is already taken, also when it comes from the variable: with `LOCALSOUND_CONTROL_PORT` always set, a
  second window doesn't open;
- a port or a token that can't be used, and `--control-token` without a control port;
- an option the app doesn't know. The message names the option without what is stuck to it (`=`, a colon, a
  space), which may be a token.
  `--control-token-file` is an option of `localsound-cli`, not of the app. A file whose name starts with `-` goes
  after `--`.

No message repeats what was typed where a port or a token goes. `--help` and `--version` are answered even beside
a mistake. A `LOCALSOUND_CONTROL_PORT` that names another host only leaves a warning in the log: the app opens
without a channel.

## Limits

- 16 authenticated connections at once. A further one, with the right token, gets
  `{"ok": false, "error": "busy: too many control connections"}` and is closed; nothing it sent ran. Up to 16 more
  may be proving their token, each within 10 seconds.
- A connection that sends nothing for 10 minutes is closed.
- A request line holds up to about 86 MiB, room for a plugin's state. A longer line, and one that isn't a JSON
  object, get one error reply and end the connection; nothing after it runs.
- While the card of an update or a bounce is on the screen, the keys and the text that `ui.key` and `ui.text` send
  are the card's or nobody's, as from the keyboard.
- While the app records, `session.new`, `session.open`, `session.close`, `session.revert` and the command `app.quit`
  are refused with `stop recording first`: send `transport.stop`, which acts in the next frame, and then the command.
  Without a recording they run at once, without asking to save. `ui.menu.invoke` does what the menu does instead: it
  stops the recording, keeps the take and asks to save. The method `app.quit` closes the app with the take in the
  recovery copy. A bounce refuses the four `session.` commands too, until it ends.
- Requests are answered by the window, between frames. One that comes before the window is there waits for it. After
  80 seconds the reply is `timeout`; the app may still run that request later, so look at the session before you
  send it again. An app that closes with a request in hand answers `the app dropped the request`, or just closes the
  connection.

## From `localsound-cli`

`localsound-cli mcp --connect <port>` serves the running app over MCP, and `localsound-cli app --port <port>
<method>` makes one call. Both do the handshake themselves and take a port, or `host:port` with a loopback host: a
token is never sent to another machine. They look for the token in this order: `--control-token <token>` or
`--control-token-file <file>`, `LOCALSOUND_CONTROL_TOKEN`, the file the app wrote for that port.

A token flag that holds no token is a usage error (exit status 2), before anything is dialed. No message repeats a
token, nor an argument too many beside one. A message about the token file names the file, so a token given to
`--control-token-file` by mistake is shown.

`app` without a port uses 7979, the default of every Local app, and sends only the token this app wrote for it. A
token you chose needs the port named, by `--port` or `LOCALSOUND_CONTROL_PORT`.

`mcp --connect` may start before the app: it says so on standard error, and every call fails with the reason until
the app runs. A refused token, a token file or a variable that can't be used, or another program answering at the port, ends it. A program that takes
the connection and never answers holds the start back for 3 seconds before the server goes on to wait; each call then
gives it 30.

A call is sent once. The client looks before each one whether the connection is still open, and connects again,
reading the app's file again, when it isn't. If the connection is lost after a request was sent, the error says that
it may have run. It is not repeated, not even when it only reads.

By hand:

```sh
token=$(cat "$HOME/.cache/localsound/control-7979.token")   # or $XDG_RUNTIME_DIR/localsound/control-7979.token
printf '%s\n' "{\"id\":1,\"method\":\"auth\",\"params\":{\"token\":\"$token\"}}" '{"id":2,"method":"ui.inspect"}' | nc 127.0.0.1 7979
```
