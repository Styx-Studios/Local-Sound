//! What a close would lose, and what is written when there is no time to ask.
//!
//! An update closes the app through the normal path, whose question covers the session alone, so it waits while
//! anything else would go too ([`SoundApp::holds_open_work`]). The end of the Windows session asks nothing at all:
//! what can be written then is written ([`SoundApp::save_for_session_end`]).

use super::SoundApp;
use crate::UiState;
use localsound_playback::record::Recorder;
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long background work that reports nothing new still holds an update. It should end by itself; a file on a
/// network that never answers must not hold every update from then on.
const STUCK: Duration = Duration::from_secs(10 * 60);

/// How long one phase of the end of the session waits for the copy and the takes, counted from its start: the
/// preferences, written meanwhile with no limit of their own, use up the same time. There are two phases, and the
/// system gives about five seconds for everything; what takes longer goes on being written for as long as the process
/// lives.
const SESSION_END_WAIT: Duration = if cfg!(test) { Duration::from_secs(30) } else { Duration::from_millis(1500) };

/// What the recovery copy of the end of the session holds: with the same again, there is nothing to write.
#[derive(Debug, PartialEq)]
pub(crate) struct LastCopy {
    revision: u64,
    typed: Vec<(String, Value)>,
    recording: bool,
}

/// The background work as it was last seen, and since when it has said the same.
#[derive(Default)]
pub(crate) struct Progress(Option<(String, Instant)>);

impl Progress {
    /// Takes what the work says at `now`, nothing when there is none. Whether it is still worth waiting for.
    fn moving(&mut self, says: Option<String>, now: Instant) -> bool {
        let Some(says) = says else {
            self.0 = None;
            return false;
        };
        match &self.0 {
            Some((last, since)) if *last == says => now.saturating_duration_since(*since) < STUCK,
            _ => {
                self.0 = Some((says, now));
                true
            }
        }
    }
}

impl SoundApp {
    /// Whether closing the app now would lose something the person started. Each part ends by itself in a bounded time
    /// or is on the screen for the person to end: what can stay for good out of sight is not here, or an update would
    /// never install and nobody would know why. Nor is the sound playing, which loses nothing and which the person
    /// couldn't stop: the card that asks them to finish their work covers Stop and has the keys. What a close loses all
    /// the same is in `AGENTS.md`.
    pub(crate) fn holds_open_work(&mut self, ctx: &egui::Context, now: Instant) -> bool {
        let importing = self.importing.moving(self.imports.says(), now);
        // A drag, a slider, a fader; text in a field, which the click on the card takes the keyboard from.
        let hands = ctx.input(|i| i.pointer.any_down()) || ctx.text_edit_focused();
        // A request of the control channel still being carried out.
        let controlled = crate::control::gesture_pending(self) || !self.pending_shots.is_empty();
        self.has_unsaved_changes() || self.typed.is_some() || self.engine.transport.recording || importing || hands || controlled || self.is_asking()
    }

    /// Whether something of the app's own waits for the person: a dialog, or the bounce's window with its Cancel.
    pub(crate) fn is_asking(&self) -> bool {
        self.dialogs.open.is_some() || self.bounce.is_some()
    }

    /// The session of the computer ends and nobody will answer a question: a modified session goes to its autosave
    /// folder, with the name being typed in it, the takes being recorded are made whole on the disk, and
    /// `save_preferences` writes the preferences. The next start offers the copy. Runs inside the system's message:
    /// no dialog, no wait without an end, and nothing the app couldn't go on from, the recording included. Called for
    /// each phase, it writes the copy again only when something changed.
    pub fn save_for_session_end(&mut self, save_preferences: impl FnOnce(&UiState)) {
        let deadline = Instant::now() + SESSION_END_WAIT;
        // The takes and the copy are written on threads of their own: both start before the preferences, which are
        // written here.
        let takes = self.recorder.as_ref().map(Recorder::settle);
        let copy = guard("the recovery copy", || self.queue_last_copy()).flatten();
        guard("the preferences", || save_preferences(&self.ui));
        if let (Some(copy), Some(w)) = (copy, &self.autosaver) {
            match w.flush_within(deadline.saturating_duration_since(Instant::now())) {
                Ok(()) => self.last_copy = Some(copy),
                Err(e) => log::warn!("the session ends without a recovery copy of the open one: {e}"),
            }
        }
        if let (Some(r), Some(takes)) = (&self.recorder, takes)
            && !r.settled(&takes, deadline)
        {
            log::warn!("the session ends with the last of the recording not known to be on the disk");
        }
    }

    /// The end of the session was called off and the app goes on: the next frame writes the autosave as usual, without
    /// the name still being typed, or deletes the folder when nothing is unsaved.
    pub fn session_end_cancelled(&mut self) {
        self.last_copy = None;
        self.autosaved_rev = 0;
    }

    /// Hand the session to the autosaver as the end of the session keeps it; none when nothing would be lost, when
    /// that copy is already on the disk, or without a folder to keep it in.
    fn queue_last_copy(&mut self) -> Option<LastCopy> {
        let root = self.autosave_dir.clone()?;
        let s = self.engine.session();
        let dialog = self.dialogs.open.as_ref().and_then(|d| d.typed_name(s));
        let typed: Vec<_> = self.typed.iter().filter_map(|t| t.command(s)).chain(dialog).collect();
        let recording = self.take_plan.is_some();
        if !self.engine.is_dirty() && !recording && typed.is_empty() {
            return None;
        }
        let copy = LastCopy { revision: self.engine.revision, typed, recording };
        if self.last_copy.as_ref() == Some(&copy) {
            return None;
        }
        let session = self.session_with(&copy.typed);
        self.queue_autosave_of(session, root);
        Some(copy)
    }

    /// The open session after the commands in `typed`, run on a copy: a name half typed is no change to the session
    /// when the app goes on.
    fn session_with(&self, typed: &[(String, Value)]) -> Arc<localsound_model::Session> {
        let session = self.engine.session_arc();
        if typed.is_empty() {
            return session;
        }
        let mut copy = localsound_engine::Engine::default();
        copy.replace_session((*session).clone());
        for (id, params) in typed {
            if let Err(e) = copy.execute(id, params) {
                log::warn!("a name being typed isn't in the recovery copy: {e}");
            }
        }
        copy.session_arc()
    }
}

/// Runs one part of the end of the session: a bug in it, which the panic hook logs, keeps no other part from its turn.
fn guard<T>(what: &str, part: impl FnOnce() -> T) -> Option<T> {
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(part));
    if done.is_err() {
        log::error!("the session ends without {what}: internal error");
    }
    done.ok()
}

#[cfg(test)]
#[path = "closing_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "open_work_tests.rs"]
mod open_work_tests;
