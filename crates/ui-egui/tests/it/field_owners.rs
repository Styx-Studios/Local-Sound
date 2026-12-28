//! What is typed in a field stays with the item it was typed for: the list can move under the field, and the control
//! channel can open another session, whose items have the same numbers.

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{Queryable, by};
use localsound_ui_egui::dialogs::Dialog;
use localsound_ui_egui::{MainWindow, Services, SoundApp};
use serde_json::json;
use std::path::PathBuf;

/// Two tracks with every field on the screen, and the file with the same session.
fn harness(setup: fn(&mut SoundApp)) -> (Harness<'static, SoundApp>, PathBuf) {
    let mut app = SoundApp::new(localsound_engine::Engine::default(), None, Services::default());
    app.run("track.new", json!({"name": "Vox"})).unwrap();
    app.run("track.new", json!({"name": "Keys", "kind": "instrument"})).unwrap();
    let clip = app.run("midi.new_clip", json!({"track": "Keys", "start": 0, "end": 96_000})).unwrap()["clip"].clone();
    app.run("midi.note_add", json!({"clip": clip, "pitch": 60, "start_ticks": 0, "length_ticks": 240, "velocity": 100})).unwrap();
    let dir = localsound_testkit::scratch("field-owners");
    std::fs::create_dir_all(&dir).unwrap();
    let twin = dir.join("Twin.localsound");
    app.run("session.save_as", json!({"path": twin.to_string_lossy()})).unwrap();
    setup(&mut app);
    app.engine.mark_clean();
    let mut h = Harness::builder().with_size(egui::vec2(1800.0, 1000.0)).build_ui_state(
        |ui, app: &mut SoundApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    steps(&mut h);
    (h, twin)
}

fn steps(h: &mut Harness<'_, SoundApp>) {
    for _ in 0..4 {
        h.step();
    }
}

fn press(h: &mut Harness<'_, SoundApp>, key: Key, modifiers: Modifiers) {
    h.input_mut().events.push(Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
    steps(h);
}

fn write(h: &mut Harness<'_, SoundApp>, text: &str) {
    h.input_mut().events.push(Event::Text(text.into()));
    steps(h);
}

/// Clicks the first field of this role and name, and types in it.
fn type_into(h: &mut Harness<'_, SoundApp>, role: Role, name: &str, text: &str) {
    h.get_all(by().role(role).label(name)).next().unwrap_or_else(|| panic!("no field {name}")).click();
    steps(h);
    write(h, text);
}

/// Opens the same session again, as it was before anything was typed, with the same things on the screen.
fn open_twin(h: &mut Harness<'_, SoundApp>, twin: &std::path::Path, setup: fn(&mut SoundApp)) {
    let app = h.state_mut();
    app.run("session.open", json!({"path": twin.to_string_lossy()})).unwrap();
    setup(app);
    // Setting the view up isn't work of the person's.
    app.engine.mark_clean();
}

fn comments(h: &Harness<'_, SoundApp>) -> Vec<String> {
    h.state().engine.session().tracks.iter().map(|t| t.comments.clone()).collect()
}

fn edit_window(app: &mut SoundApp) {
    app.engine.session_mut().edit.set_flag("edit_view.comments", true);
}

fn mix_window(app: &mut SoundApp) {
    app.ui.window = MainWindow::Mix;
    app.ui.mix_views = ["comments", "mic_preamps"].map(String::from).to_vec();
}

#[test]
fn a_tracks_comments_go_to_no_other_track() {
    for setup in [edit_window, mix_window] {
        let (mut h, twin) = harness(setup);
        type_into(&mut h, Role::MultilineTextInput, "Comments for Vox", "loud");
        assert_eq!(comments(&h), ["loud", ""]);
        // The control channel deletes the track: the next one is in its place.
        h.state_mut().run("track.delete", json!({"tracks": ["Vox"]})).unwrap();
        write(&mut h, "er");
        assert_eq!(comments(&h), [""], "typed for a track that is gone");
        type_into(&mut h, Role::MultilineTextInput, "Comments for Keys", "soft");
        assert_eq!(comments(&h), ["soft"]);
        open_twin(&mut h, &twin, setup);
        write(&mut h, "er");
        assert_eq!(comments(&h), ["", ""], "typed for another session");
    }
}

#[test]
fn the_sessions_comments_go_to_no_other_session() {
    let setup: fn(&mut SoundApp) = |app| app.ui.show_metadata = true;
    let (mut h, twin) = harness(setup);
    type_into(&mut h, Role::MultilineTextInput, "Session comments", "take 2");
    assert_eq!(h.state().engine.session().comments, "take 2");
    open_twin(&mut h, &twin, setup);
    write(&mut h, "er");
    assert_eq!(h.state().engine.session().comments, "");
}

/// A number is written when its field is left, too: by then the field can be another item's.
#[test]
fn a_number_being_typed_goes_to_no_other_session() {
    fn event_list(app: &mut SoundApp) {
        app.ui.show_event_list = true;
        app.run("edit.select", json!({"tracks": ["Keys"]})).unwrap();
    }
    type Case = (&'static str, fn(&mut SoundApp));
    let cases: [Case; 3] = [("Note velocity", event_list), ("Input trim (dB)", mix_window), ("Tempo (BPM)", edit_window)];
    for (name, setup) in cases {
        let (mut h, twin) = harness(setup);
        type_into(&mut h, Role::SpinButton, name, "7");
        assert!(h.state().engine.is_dirty(), "{name}: typing does nothing");
        open_twin(&mut h, &twin, setup);
        let opened = h.state().engine.session().clone();
        steps(&mut h);
        // The person goes on typing.
        write(&mut h, "8");
        press(&mut h, Key::Enter, Modifiers::NONE);
        // Enter with no field left to take it adds a marker.
        let mut now = h.state().engine.session().clone();
        now.markers.clone_from(&opened.markers);
        assert_eq!((&now.tempo, &now.tracks), (&opened.tempo, &opened.tracks), "{name}: the number went into the session opened meanwhile");
    }
}

#[test]
fn a_dialog_closes_with_the_session_it_was_about() {
    let (mut h, twin) = harness(edit_window);
    let vox = h.state().engine.session().tracks[0].id;
    h.state_mut().dialogs.open_rename_track(vox, "Vox");
    steps(&mut h);
    write(&mut h, "Lead");
    open_twin(&mut h, &twin, edit_window);
    assert!(h.state().dialogs.open.is_none(), "it would name a track of the other session");
    steps(&mut h);
    assert_eq!(h.state().engine.session().tracks[0].name, "Vox");
}

#[test]
fn undo_in_a_rename_dialog_never_brings_another_tracks_name() {
    let (mut h, _) = harness(edit_window);
    let [vox, keys] = [0, 1].map(|i| h.state().engine.session().tracks[i].id);
    h.state_mut().dialogs.open_rename_track(vox, "Vox");
    steps(&mut h);
    write(&mut h, "Lead");
    h.state_mut().dialogs.open_rename_track(keys, "Keys");
    steps(&mut h);
    press(&mut h, Key::Z, Modifiers::COMMAND);
    let shown = |h: &Harness<'_, SoundApp>| match &h.state().dialogs.open {
        Some(Dialog::RenameTrack { id, name }) => (*id, name.clone()),
        other => panic!("{other:?}"),
    };
    assert_eq!(shown(&h), (keys, "Keys".to_string()));
    // Its own typing still undoes.
    write(&mut h, "Piano");
    assert_eq!(shown(&h).1, "Piano");
    press(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(shown(&h).1, "Keys");
}

#[test]
fn the_clip_filter_writes_on_no_item() {
    let setup: fn(&mut SoundApp) = |app| app.ui.show_clip_list = true;
    let (mut h, twin) = harness(setup);
    h.get(by().role(Role::TextInput)).click();
    steps(&mut h);
    write(&mut h, "zzz");
    assert!(!h.state().engine.is_dirty());
    open_twin(&mut h, &twin, setup);
    write(&mut h, "z");
    assert!(!h.state().engine.is_dirty());
}

#[test]
fn a_preset_is_saved_whole_and_its_name_is_not_offered_for_another_plugin() {
    let (mut h, _) = harness(edit_window);
    let presets = localsound_testkit::scratch("presets");
    let vox = h.state().engine.session().tracks[0].id;
    let app = h.state_mut();
    app.preset_dir = Some(presets.clone());
    app.run("mix.insert", json!({"track": vox.0, "slot": 0, "plugin": "gain"})).unwrap();
    app.ui.plugin_windows = vec![(vox, 0)];
    steps(&mut h);
    let name = |h: &Harness<'_, SoundApp>| h.get(by().role(Role::TextInput).label("Preset name")).value().unwrap_or_default();
    h.get_by_label("Presets v").click();
    steps(&mut h);
    type_into(&mut h, Role::TextInput, "Preset name", " Two");
    let typed = name(&h);
    assert!(typed.contains(" Two"), "{typed}");

    // The control channel puts another plug-in in the slot.
    h.state_mut().run("mix.insert", json!({"track": vox.0, "slot": 0, "plugin": "compressor"})).unwrap();
    steps(&mut h);
    if h.query(by().role(Role::TextInput).label("Preset name")).is_none() {
        h.get_by_label("Presets v").click();
        steps(&mut h);
    }
    assert!(!name(&h).contains(" Two"), "the name typed for the other plug-in: {}", name(&h));

    h.get(by().role(Role::Button).label("Save")).click();
    steps(&mut h);
    assert!(h.state().ui.status.starts_with("Saved preset"), "{}", h.state().ui.status);
    let folder = presets.join(localsound_ui_egui::preset_folder_name("compressor"));
    let files: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().map(|f| f.path()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&files[0]).unwrap()).unwrap();
    assert_eq!(saved["plugin"], "compressor");

    // The new one can't be written whole: a folder is where it would be before it takes the old one's place.
    let kept = std::fs::read(&files[0]).unwrap();
    let preset = files[0].file_stem().unwrap().to_str().unwrap();
    std::fs::create_dir(folder.join(format!("{preset}.json.tmp"))).unwrap();
    h.state_mut().run("mix.insert_params", json!({"track": vox.0, "slot": 0, "params": {"threshold": -33.0}})).unwrap();
    steps(&mut h);
    h.get_by_label("Presets v").click();
    steps(&mut h);
    let offered = |h: &Harness<'_, SoundApp>, name: &str| h.query(by().role(Role::Button).label(name)).is_some();
    assert!(offered(&h, preset));
    assert!(!offered(&h, &format!("{preset}.json")), "what a crash left is no preset");
    h.get(by().role(Role::Button).label("Save")).click();
    steps(&mut h);
    assert!(h.state().ui.status.starts_with("Could not save the preset"), "{}", h.state().ui.status);
    assert_eq!(std::fs::read(&files[0]).unwrap(), kept, "the preset that was there is as it was");
}
