//! A name typed in Memory Locations or I/O Setup is saved when its field is left, onto the marker or bus it was typed
//! for, whatever happened to the list meanwhile.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{Queryable, by};
use localsound_ui_egui::{Services, SoundApp, dialogs};
use serde_json::json;

fn harness() -> Harness<'static, SoundApp> {
    let mut app = SoundApp::new(localsound_engine::Engine::default(), None, Services::default());
    app.engine.execute("markers.add", &json!({"name": "Verse", "at": 96_000})).unwrap();
    app.engine.execute("markers.add", &json!({"name": "Outro", "at": 192_000})).unwrap();
    app.engine.execute("mix.new_bus", &json!({"name": "Verb"})).unwrap();
    app.engine.mark_clean();
    app.ui.show_transport = false;
    let mut h = Harness::builder().with_size(egui::vec2(1600.0, 1000.0)).build_ui_state(
        |ui, app: &mut SoundApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    steps(&mut h);
    h
}

fn steps(h: &mut Harness<'_, SoundApp>) {
    for _ in 0..4 {
        h.step();
    }
}

/// Opens `window` and types `text` at the end of the field that shows `value`.
fn type_into(h: &mut Harness<'_, SoundApp>, window: &str, value: &str, text: &str) {
    h.state_mut().run(window, json!({"value": true})).unwrap();
    steps(h);
    h.get(by().role(Role::TextInput).value(value)).click();
    steps(h);
    h.input_mut().events.push(egui::Event::Key {
        key: egui::Key::End,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.input_mut().events.push(egui::Event::Text(text.into()));
    h.step();
}

fn leave(h: &mut Harness<'_, SoundApp>) {
    h.input_mut().events.push(egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    steps(h);
}

fn markers(h: &Harness<'_, SoundApp>) -> Vec<String> {
    h.state().engine.session().markers.iter().map(|m| m.name.clone()).collect()
}

fn busses(h: &Harness<'_, SoundApp>) -> Vec<String> {
    h.state().engine.session().busses.iter().map(|b| b.name.clone()).collect()
}

const MEMORY: &str = "window.memory_locations";
const BUSSES: &str = "window.io_setup";

#[test]
fn a_name_is_saved_once_when_its_field_is_left() {
    let mut h = harness();
    type_into(&mut h, MEMORY, "Verse", " 1");
    assert_eq!(markers(&h), ["Verse", "Outro"], "not while it is being typed");
    leave(&mut h);
    assert_eq!(markers(&h), ["Verse 1", "Outro"]);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(markers(&h), ["Verse", "Outro"], "one step to undo");

    type_into(&mut h, BUSSES, "Verb", " hall");
    leave(&mut h);
    assert_eq!(busses(&h), ["Verb hall"]);
}

/// The control channel, or a click, can add, delete or rename what the list shows while a name is typed.
#[test]
fn a_list_that_changes_under_the_field_keeps_the_name_with_its_owner() {
    let mut h = harness();
    type_into(&mut h, MEMORY, "Outro", " 1");
    // The row above goes, and another marker takes its place and its number.
    h.state_mut().engine.execute("markers.delete", &json!({"name": "Verse"})).unwrap();
    h.state_mut().engine.execute("markers.add", &json!({"name": "Intro", "at": 0})).unwrap();
    steps(&mut h);
    leave(&mut h);
    assert_eq!(markers(&h), ["Intro", "Outro 1"]);

    type_into(&mut h, MEMORY, "Intro", " 2");
    h.state_mut().engine.execute("markers.delete", &json!({"name": "Intro"})).unwrap();
    steps(&mut h);
    assert_eq!(markers(&h), ["Outro 1"], "the name goes with its marker");
}

#[test]
fn closing_the_window_saves_the_name_typed_in_it() {
    let mut h = harness();
    type_into(&mut h, MEMORY, "Verse", " 1");
    h.state_mut().run(MEMORY, json!({"value": false})).unwrap();
    steps(&mut h);
    assert_eq!(markers(&h), ["Verse 1", "Outro"]);

    type_into(&mut h, BUSSES, "Verb", " hall");
    h.state_mut().run(BUSSES, json!({"value": false})).unwrap();
    steps(&mut h);
    assert_eq!(busses(&h), ["Verb hall"]);
}

/// A command comes after the name typed before it: Save has it in the file, and Undo takes it back.
#[test]
fn a_command_finds_the_name_typed_before_it() {
    let mut h = harness();
    let path = localsound_testkit::scratch("typed").join("Song.localsound");
    type_into(&mut h, MEMORY, "Verse", " 1");
    h.state_mut().run("session.save_as", json!({"path": path.to_string_lossy()})).unwrap();
    assert!(std::fs::read_to_string(&path).unwrap().contains("Verse 1"));
    assert!(!h.state().engine.is_dirty());

    let mut h = harness();
    type_into(&mut h, MEMORY, "Verse", " 1");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(markers(&h), ["Verse", "Outro"]);
    leave(&mut h);
    assert_eq!(markers(&h), ["Verse", "Outro"], "and it doesn't come back when the field is left");
}

/// Closing asks about a name that is the only change.
#[test]
fn closing_the_session_asks_about_a_name_being_typed() {
    let mut h = harness();
    type_into(&mut h, MEMORY, "Verse", " 1");
    assert!(dialogs::ask_to_save(h.state_mut(), "app.quit", &json!({})));
    assert_eq!(h.state().dialogs.open_name(), Some("save_changes"));
    assert_eq!(markers(&h), ["Verse 1", "Outro"]);
}

/// Ids start over in another session: the name typed in the old one has nowhere to go there.
#[test]
fn another_session_never_gets_the_name_typed_in_the_last_one() {
    let mut other = localsound_engine::Engine::default();
    other.execute("markers.add", &json!({"name": "Theirs", "at": 0})).unwrap();
    other.execute("mix.new_bus", &json!({"name": "Their bus"})).unwrap();
    let bytes = other.session().to_json().unwrap().into_bytes();
    for (window, value) in [(MEMORY, "Verse"), (BUSSES, "Verb")] {
        let mut h = harness();
        type_into(&mut h, window, value, " 1");
        // As `ask_to_save` leaves it after Don't Save.
        h.state_mut().run("session.close", json!({})).unwrap();
        dialogs::open_session_bytes(h.state_mut(), "Other.localsound".into(), bytes.clone());
        steps(&mut h);
        // Whatever still has the keyboard is left. Enter would add a marker: the field of the old session is gone.
        h.ctx.memory_mut(|m| m.focused().into_iter().for_each(|id| m.surrender_focus(id)));
        steps(&mut h);
        assert_eq!((markers(&h), busses(&h)), (vec!["Theirs".to_string()], vec!["Their bus".to_string()]), "{window}");
        assert!(!h.state().engine.is_dirty(), "{window}");
    }
}

/// The end of the computer's session leaves no time to leave the field.
#[test]
fn the_end_of_the_session_keeps_the_name_being_typed() {
    let root = localsound_testkit::scratch("Autosave");
    let mut h = harness();
    h.state_mut().autosave_dir = Some(root.clone());
    type_into(&mut h, MEMORY, "Verse", " 1");
    h.state_mut().save_for_session_end(|_| {});
    assert_eq!(markers(&h), ["Verse", "Outro"], "the app can still go on");
    // The process goes, and on a slow disk the copy is there only then.
    drop(h);
    let copy = std::fs::read_dir(&root).unwrap().flatten().next().unwrap().path().join("session.localsound");
    assert!(std::fs::read_to_string(copy).unwrap().contains("Verse 1"));
}
