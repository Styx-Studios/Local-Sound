use super::*;
use crate::Services;
use crate::control::ControlRequest;
use localsound_engine::Engine;
use localsound_engine::autosave::{leftovers, recover};
use localsound_model::MarkerId;
use serde_json::json;
use std::path::{Path, PathBuf};

fn app(root: &Path) -> SoundApp {
    let mut app = SoundApp::new(Engine::default(), None, Services::default());
    app.autosave_dir = Some(root.to_path_buf());
    app
}

/// The session files in the autosave folders of `root`.
fn copies(root: &Path) -> Vec<PathBuf> {
    let folders = std::fs::read_dir(root).into_iter().flatten().flatten();
    folders.map(|d| d.path().join("session.localsound")).filter(|p| p.is_file()).collect()
}

/// What the next start recovers after the process that held `app` is gone.
fn recovered(app: SoundApp, root: &Path) -> Engine {
    drop(app);
    let left = leftovers(root);
    assert_eq!(left.len(), 1, "offered at the next start");
    let mut e = Engine::default();
    recover(&mut e, &left[0]).unwrap();
    e
}

/// An audio track that records from a device the test feeds, recording.
fn recording(root: &Path) -> SoundApp {
    let mut app = app(root);
    let track = app.engine.execute("track.new", &json!({"name": "Vox", "format": "mono"})).unwrap()["tracks"][0].clone();
    app.engine.execute("mix.record_arm", &json!({"tracks": [track], "value": true})).unwrap();
    app.recorder = Some(Recorder::fed(48_000, 1));
    app.run("transport.record", json!({})).unwrap();
    app.handle_transport(0.0);
    assert!(app.engine.transport.recording, "{}", app.ui.status);
    app
}

fn take(app: &SoundApp) -> PathBuf {
    app.take_plan.as_ref().unwrap().takes[0].path.clone()
}

fn frames(take: &Path) -> usize {
    localsound_audio_io::decode(&std::fs::read(take).unwrap(), None).unwrap().1.channels[0].len()
}

#[test]
fn unsaved_work_is_on_the_disk_when_the_end_is_announced_and_offered_at_the_next_start() {
    let root = localsound_testkit::scratch("Autosave");
    let mut app = app(&root);
    app.engine.execute("track.new", &json!({"name": "Vox"})).unwrap();
    let mut preferences = 0;
    app.save_for_session_end(|_| preferences += 1);
    assert_eq!((preferences, copies(&root).len()), (1, 1));
    assert!(app.engine.is_dirty(), "the open session is as it was");
    assert!(recovered(app, &root).session().track_by_name("Vox").is_some());
}

#[test]
fn the_second_phase_writes_the_copy_again_only_when_something_changed() {
    let root = localsound_testkit::scratch("Autosave");
    let mut app = app(&root);
    app.engine.execute("track.new", &json!({"name": "Vox"})).unwrap();
    app.save_for_session_end(|_| {});
    let copy = copies(&root).remove(0);
    std::fs::remove_file(&copy).unwrap();
    app.save_for_session_end(|_| {});
    assert!(!copy.exists(), "nothing changed since the first phase");
    app.engine.execute("track.new", &json!({"name": "Gtr"})).unwrap();
    app.save_for_session_end(|_| {});
    assert!(recovered(app, &root).session().track_by_name("Gtr").is_some());
}

#[test]
fn a_saved_session_leaves_no_copy_and_the_preferences_are_written() {
    let root = localsound_testkit::scratch("Autosave");
    let mut app = app(&root);
    let mut preferences = 0;
    app.save_for_session_end(|_| preferences += 1);
    assert_eq!((preferences, copies(&root).len()), (1, 0));
}

/// Without a folder it can write, the end of the session says so in the log and goes on.
#[test]
fn a_folder_that_cant_be_written_keeps_neither_the_app_nor_the_preferences() {
    let root = localsound_testkit::scratch("Autosave");
    std::fs::write(&root, b"a file where the folder should be").unwrap();
    let mut app = app(&root);
    app.engine.execute("track.new", &json!({"name": "Vox"})).unwrap();
    let mut preferences = 0;
    app.save_for_session_end(|_| preferences += 1);
    app.save_for_session_end(|_| preferences += 1);
    assert_eq!(preferences, 2);
    assert_eq!(app.last_copy, None, "the next phase tries again");
    app.autosave_dir = None;
    app.save_for_session_end(|_| preferences += 1);
    assert_eq!(preferences, 3);
}

/// A bug in one part keeps no other from its turn.
#[test]
fn a_panic_writing_the_preferences_leaves_the_copy_written() {
    let root = localsound_testkit::scratch("Autosave");
    let mut app = app(&root);
    app.engine.execute("track.new", &json!({"name": "Vox"})).unwrap();
    app.save_for_session_end(|_| std::panic::panic_any("a bug in the preferences"));
    assert!(recovered(app, &root).session().track_by_name("Vox").is_some());
}

/// The name in a rename dialog, or in a list, is in the copy; the open session has it only when the person says so.
#[test]
fn a_name_being_typed_is_in_the_copy_and_not_in_the_session_that_goes_on() {
    let root = localsound_testkit::scratch("Autosave");
    let mut app = app(&root);
    app.engine.execute("markers.add", &json!({"name": "Verse"})).unwrap();
    app.engine.mark_clean();
    let id = app.engine.session().markers[0].id;
    app.dialogs.open_rename_marker(id, "Verse");
    app.save_for_session_end(|_| {});
    assert_eq!(copies(&root).len(), 0, "the dialog as it opens holds nothing new");
    app.dialogs.open_rename_marker(id, "Chorus");
    app.save_for_session_end(|_| {});
    assert_eq!(app.engine.session().markers[0].name, "Verse");
    assert!(!app.engine.is_dirty() && app.dialogs.open.is_some());
    let copy = std::fs::read_to_string(copies(&root).remove(0)).unwrap();
    assert!(copy.contains("Chorus") && !copy.contains("Verse"));

    app.session_end_cancelled();
    app.autosave_changes();
    app.autosaver.as_ref().unwrap().flush().unwrap();
    assert_eq!(copies(&root).len(), 0, "called off, the saved session has nothing to recover");
    app.save_for_session_end(|_| {});
    assert_eq!(recovered(app, &root).session().markers[0].name, "Chorus", "and the next end is written again");
}

/// Recover replaces the session without a command, which would save the name first.
#[test]
fn a_name_being_typed_never_lands_on_the_recovered_session() {
    let root = localsound_testkit::scratch("Autosave");
    let mut last_run = app(&root);
    last_run.engine.execute("markers.add", &json!({"name": "Theirs"})).unwrap();
    last_run.save_for_session_end(|_| {});
    drop(last_run);
    let mut app = app(&root);
    app.typed = Some(crate::typed::typed_for_test("Mine"));
    app.recover(&leftovers(&root)[0]);
    app.save_typed();
    let markers: Vec<_> = app.engine.session().markers.iter().map(|m| (m.id, m.name.as_str())).collect();
    assert_eq!(markers, [(MarkerId(1), "Theirs")], "the name was typed for the first marker of the session that is gone");
}

/// Every rename dialog names its own kind of thing.
#[test]
fn the_name_typed_in_each_rename_dialog_is_kept() {
    let root = localsound_testkit::scratch("Autosave");
    let mut app = SoundApp::new(localsound_engine::demo::demo_engine(), None, Services::default());
    app.autosave_dir = Some(root.clone());
    let track = app.engine.session().track_by_name("Kick").unwrap();
    let (track, clip) = (track.id, track.clips()[0].id);
    app.dialogs.open_rename_track(track, "Kick in");
    assert_eq!(app.session_with_typed().track(track).unwrap().name, "Kick in");
    app.dialogs.open_rename_clip(clip, "Intro");
    assert_eq!(app.session_with_typed().find_clip(clip).unwrap().1.name, "Intro");
    app.dialogs.open_rename_marker(MarkerId(u64::MAX), "Gone");
    assert!(app.dialogs.open.as_ref().unwrap().typed_name(app.engine.session()).is_none(), "its marker left the session");
}

impl SoundApp {
    fn session_with_typed(&self) -> Arc<localsound_model::Session> {
        let typed: Vec<_> = self.dialogs.open.iter().filter_map(|d| d.typed_name(self.engine.session())).collect();
        assert_eq!(typed.len(), 1);
        self.session_with(&typed)
    }
}

/// A take is recorded into its file; the end of the session makes the file whole, with all that was played, and the
/// recording goes on until the process is killed.
#[test]
fn a_recording_keeps_everything_played_so_far() {
    let root = localsound_testkit::scratch("Autosave");
    let mut app = recording(&root);
    app.recorder.as_ref().unwrap().feed(&[0.5; 4_800]);
    app.save_for_session_end(|_| {});
    assert_eq!(frames(&take(&app)), 4_800, "the header covers it already");
    assert!(app.engine.transport.recording, "the end can still be called off");
    app.recorder.as_ref().unwrap().feed(&[0.25; 480]);
    app.save_for_session_end(|_| {});
    assert_eq!(frames(&take(&app)), 5_280, "the second phase takes what came meanwhile, with no other change");

    let e = recovered(app, &root);
    let clips: Vec<_> = e.session().track_by_name("Vox").unwrap().clips().iter().map(|c| (c.start, c.length)).collect();
    assert_eq!(clips, [(0, 5_280)], "the next start places the take");
}

/// The plan of the recording is in the autosave folder, which a session with no other change to save used to lose with
/// the first click in it.
#[test]
fn the_plan_of_a_recording_stays_while_the_session_has_no_other_change() {
    let root = localsound_testkit::scratch("Autosave");
    let mut app = recording(&root);
    app.engine.mark_clean();
    app.engine.execute("edit.select", &json!({"start": 0, "end": 480})).unwrap();
    assert!(!app.engine.is_dirty());
    app.autosave_changes();
    app.autosaver.as_ref().unwrap().flush().unwrap();
    let plan = copies(&root).remove(0).with_file_name("recording.json");
    assert!(plan.is_file());
}

/// One frame of the app's logic, with no window.
fn frame(app: &mut SoundApp) {
    let _ = egui::Context::default().run_logic(&egui::RawInput::default(), |ctx| app.logic(ctx));
}

/// The channel runs commands without the question the menus ask first, so the engine's own refusal is what keeps a take.
#[test]
fn the_control_channel_never_replaces_a_session_that_records() {
    let root = localsound_testkit::scratch("Autosave");
    let mut app = recording(&root);
    frame(&mut app);
    app.autosaver.as_ref().unwrap().flush().unwrap();
    let plan = copies(&root).remove(0).with_file_name("recording.json");
    let planned = std::fs::read(&plan).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    app.control_rx = Some(rx);
    for id in ["session.new", "session.open", "session.close", "session.revert", "app.quit"] {
        let (request, reply) = ControlRequest::new("engine.execute", json!({"command": id, "params": {"path": "Other.localsound"}}));
        tx.send(request).unwrap();
        frame(&mut app);
        let reply = reply.try_recv().unwrap();
        assert_eq!(reply["ok"], false, "{id}: {reply}");
        assert!(reply["error"].as_str().unwrap().contains("stop recording first"), "{id}: {reply}");
    }
    assert!(app.engine.transport.recording && !app.quit_requested);
    app.autosaver.as_ref().unwrap().flush().unwrap();
    assert_eq!(std::fs::read(&plan).unwrap(), planned, "a crash still recovers the take");
    app.recorder.as_ref().unwrap().feed(&[0.5; 4_800]);
    app.run("transport.stop", json!({})).unwrap();
    app.handle_transport(0.0);
    let clips: Vec<_> = app.engine.session().track_by_name("Vox").unwrap().clips().iter().map(|c| (c.start, c.length)).collect();
    assert_eq!(clips, [(0, 4_800)]);
}

/// No command does it, but a session replaced under a recording takes the plan of the take with it.
#[test]
fn a_session_replaced_under_a_recording_leaves_nothing_to_recover() {
    let root = localsound_testkit::scratch("Autosave");
    let mut app = recording(&root);
    frame(&mut app);
    app.autosaver.as_ref().unwrap().flush().unwrap();
    assert_eq!(copies(&root).len(), 1);
    app.engine.replace_session(localsound_model::Session::default());
    frame(&mut app);
    app.autosaver.as_ref().unwrap().flush().unwrap();
    assert_eq!(copies(&root).len(), 0, "the new session has nothing unsaved");
    app.save_for_session_end(|_| {});
    assert_eq!(copies(&root).len(), 0);
    assert!(leftovers(&root).is_empty());
}
