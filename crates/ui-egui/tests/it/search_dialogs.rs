//! A dialog opened from the keyboard is answered by the next key, never by the one that opened it.
//!
//! No test here opens a dialog that writes a file: an answer nobody gave would write it in the user's folder.

use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use localsound_ui_egui::{Services, SoundApp, menus};
use serde_json::json;

fn harness() -> Harness<'static, SoundApp> {
    let app = SoundApp::new(localsound_engine::demo::demo_engine(), None, Services::default());
    let mut h = Harness::builder().with_size(vec2(1600.0, 1000.0)).build_ui_state(
        |ui, app: &mut SoundApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    h
}

fn press(h: &mut Harness<SoundApp>, key: Key) {
    h.key_press(key);
    h.run_steps(3);
}

fn search(h: &mut Harness<SoundApp>, text: &str) {
    h.state_mut().run("window.search", json!({"value": true})).unwrap();
    h.run_steps(3);
    h.event(egui::Event::Text(text.into()));
    h.run_steps(2);
}

#[test]
fn enter_in_search_opens_new_tracks_and_a_second_one_creates_them() {
    let mut h = harness();
    let tracks = h.state().engine.session().tracks.len();
    search(&mut h, "track.new");
    press(&mut h, Key::Enter);
    assert_eq!(h.state().engine.session().tracks.len(), tracks, "the Enter of the search created tracks nobody saw asked");
    assert_eq!(h.state().dialogs.open_name(), Some("new_tracks"));
    assert!(!h.state().ui.show_search);

    press(&mut h, Key::Enter);
    assert_eq!(h.state().engine.session().tracks.len(), tracks + 1);
    assert_eq!(h.state().dialogs.open_name(), None);
}

/// Clear asks before clips leave the session.
#[test]
fn enter_in_search_does_not_answer_a_question() {
    let mut h = harness();
    let clip = h.state().engine.session().track_by_name("Snare").unwrap().clips()[0].id;
    h.state_mut().run("edit.select", json!({"clips": [clip]})).unwrap();
    search(&mut h, "clip.clear");
    press(&mut h, Key::Enter);
    assert!(h.state().engine.session().find_clip(clip).is_some(), "the clip left without a question");
    assert_eq!(h.state().dialogs.open_name(), Some("clear_clips"));

    press(&mut h, Key::Escape);
    assert_eq!(h.state().dialogs.open_name(), None);
    assert!(h.state().engine.session().find_clip(clip).is_some());
}

/// Tab reaches the menus, and Enter picks the item that has the focus.
#[test]
fn enter_on_a_menu_item_does_not_answer_its_dialog() {
    let mut h = harness();
    let tracks = h.state().engine.session().tracks.len();
    h.get_by_label("Track").click();
    h.run_steps(3);
    h.get_by_label_contains("New...").focus();
    h.run_steps(2);
    press(&mut h, Key::Enter);
    assert_eq!(h.state().engine.session().tracks.len(), tracks, "the Enter of the menu created tracks nobody saw asked");
    assert_eq!(h.state().dialogs.open_name(), Some("new_tracks"));
}

/// The menus stay within reach of the mouse while Search is open.
#[test]
fn a_dialog_opened_over_search_takes_its_place() {
    let mut h = harness();
    let tracks = h.state().engine.session().tracks.len();
    search(&mut h, "mute");
    assert!(h.state().ui.show_search);
    menus::invoke_menu(h.state_mut(), "track.new", "Track > New...");
    h.run_steps(3);
    assert_eq!(h.state().dialogs.open_name(), Some("new_tracks"));
    assert!(!h.state().ui.show_search, "two windows read the same keys");

    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::Enter);
    assert_eq!(h.state().engine.session().tracks.len(), tracks + 1, "Enter is the dialog's");
    assert_eq!(h.state().dialogs.open_name(), None);

    search(&mut h, "mute");
    assert!(h.state().ui.show_search, "Search opens again once the dialog is gone");
}
