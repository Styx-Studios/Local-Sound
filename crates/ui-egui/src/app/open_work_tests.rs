//! What holds an update back, and whose the keyboard is under its card and under any other modal.

use super::{Progress, STUCK};
use crate::dialogs::Dialog;
use crate::{Services, SoundApp, bounce, dialogs, import, typed, updates_ui};
use egui::{Event, Key, Modifiers, Pos2, Rect, vec2};
use localsound_engine::Engine;
use localsound_engine::demo::demo_engine;
use localsound_model::Session;
use serde_json::json;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// What covers the app's window.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Cover {
    /// The offer of an update.
    Card,
    /// A modal of the app's own.
    Modal,
}

/// The app's window without a system: `logic` and `ui`, as eframe calls them.
struct Window {
    app: SoundApp,
    ctx: egui::Context,
    /// Every file of the updater.
    dir: PathBuf,
    /// Whether a modal is drawn over the app.
    modal: bool,
}

impl Window {
    fn new(engine: Engine) -> Self {
        let dir = localsound_testkit::scratch("update");
        std::fs::create_dir_all(&dir).unwrap();
        let mut window = Self { app: SoundApp::new(engine, None, Services::default()), ctx: egui::Context::default(), dir, modal: false };
        // Unsaved work: an Enter on the card must not start an update from a test.
        window.app.run("track.new", json!({"name": "Unsaved"})).unwrap();
        window.frames(6);
        window
    }

    fn frame(&mut self, events: Vec<Event>) {
        let mut raw = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0))), ..Default::default() };
        self.app.raw_input_hook(&self.ctx, &mut raw);
        let (app, modal) = (&mut self.app, self.modal);
        let mut out = self.ctx.run_ui(raw, |ui| {
            app.logic(ui.ctx());
            app.ui(ui);
            if modal {
                egui::Modal::new(egui::Id::unique("a modal of the test")).show(ui.ctx(), |ui| ui.label("Something else"));
            }
        });
        out.textures_delta.clear();
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(vec![]);
        }
    }

    fn card(&self) -> bool {
        self.app.updates_rt.offers()
    }

    fn cover(&mut self, cover: Cover) {
        match cover {
            Cover::Card => {
                assert!(self.app.has_unsaved_changes(), "nothing keeps the card from starting the update");
                updates_ui::offer_for_test(&mut self.app, &self.dir);
            }
            Cover::Modal => self.modal = true,
        }
        self.frames(3);
        assert!(crate::widgets::modal_open(&self.ctx), "{cover:?} is up");
    }

    fn uncover(&mut self) {
        updates_ui::step_aside(&mut self.app);
        self.modal = false;
        self.frames(3);
        assert!(!crate::widgets::modal_open(&self.ctx));
    }

    /// Presses a key and lets it go, as the keyboard does: one that writes also sends its text.
    fn press(&mut self, key: Key, modifiers: Modifiers) {
        let event = |pressed| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers };
        let mut events = vec![Event::ModifiersChanged(modifiers), event(true)];
        let text = if key == Key::Space { " " } else { key.symbol_or_name() };
        if text.len() == 1 && !(modifiers.command || modifiers.ctrl || modifiers.alt) {
            events.push(Event::Text(if modifiers.shift { text.to_uppercase() } else { text.to_lowercase() }));
        }
        self.frame(events);
        self.frame(vec![event(false), Event::ModifiersChanged(Modifiers::NONE)]);
        self.frame(vec![]);
    }

    /// Everything a key of the app could have changed.
    fn state(&self) -> (Session, String) {
        let app = &self.app;
        let transport = &app.engine.transport;
        let rest = format!(
            "playing {} recording {} undo {:?} dialog {:?} search {:?} notes {:?} ui {:?}",
            transport.playing,
            transport.recording,
            app.engine.undo_history(),
            app.dialogs.open,
            app.palette,
            app.midi.selected,
            app.ui,
        );
        (app.engine.session().clone(), rest)
    }

    /// No key of `keys` does anything under `cover`. Without it each does, from where `ready` puts the app, or the
    /// test would prove nothing.
    fn keys_wait_under(&mut self, cover: Cover, keys: &[(Key, Modifiers)], ready: impl Fn(&mut SoundApp)) {
        ready(&mut self.app);
        self.cover(cover);
        let before = self.state();
        for &(key, modifiers) in keys {
            self.press(key, modifiers);
            let after = self.state();
            assert_eq!(after.1, before.1, "{modifiers:?} {key:?} acted under {cover:?}");
            assert!(after.0 == before.0, "{modifiers:?} {key:?} changed the session under {cover:?}");
        }
        self.uncover();
        let mut idle = vec![];
        for &(key, modifiers) in keys {
            // A dialog takes the keyboard as it opens, and the modal over it took that away.
            self.app.dialogs.open = None;
            self.frames(1);
            ready(&mut self.app);
            self.frames(3);
            let before = self.state();
            self.press(key, modifiers);
            if self.state() == before {
                idle.push((key, modifiers));
            }
        }
        assert!(idle.is_empty(), "these do nothing without {cover:?} either: {idle:?}");
    }
}

const COVERS: [Cover; 2] = [Cover::Card, Cover::Modal];

/// The Edit window with half of the kick's first clip selected, stopped, and something to undo.
fn editing(app: &mut SoundApp) {
    app.dialogs.open = None;
    app.engine.transport.playing = false;
    app.engine.transport.recording = false;
    app.ui.window = crate::MainWindow::Edit;
    app.ui.show_memory_locations = true;
    let comments = format!("{}.", app.engine.session().track_by_name("Kick").unwrap().comments);
    app.run("track.comments", json!({"track": "Kick", "comments": comments})).unwrap();
    let clip = app.engine.session().track_by_name("Kick").unwrap().clips()[0].range();
    app.run("edit.select", json!({"tracks": ["Kick"], "start": clip.start, "end": clip.start + clip.len() / 2})).unwrap();
    app.ui.status.clear();
}

#[test]
fn no_shortcut_acts_under_the_card_or_another_modal() {
    let keys = [
        (Key::Space, Modifiers::NONE),
        (Key::Space, Modifiers::SHIFT),
        (Key::Space, Modifiers::COMMAND),
        (Key::F12, Modifiers::NONE),
        (Key::Enter, Modifiers::NONE),
        (Key::Tab, Modifiers::NONE),
        (Key::F6, Modifiers::NONE),
        (Key::F1, Modifiers::NONE),
        (Key::Backtick, Modifiers::NONE),
        (Key::ArrowUp, Modifiers::CTRL),
        (Key::ArrowDown, Modifiers::CTRL),
        (Key::T, Modifiers::NONE),
        (Key::B, Modifiers::NONE),
        (Key::X, Modifiers::NONE),
        (Key::Period, Modifiers::NONE),
        (Key::Equals, Modifiers::NONE),
        (Key::M, Modifiers::SHIFT),
        (Key::Z, Modifiers::COMMAND),
        (Key::A, Modifiers::COMMAND),
        (Key::S, Modifiers::COMMAND),
        (Key::N, Modifiers::COMMAND | Modifiers::SHIFT),
        (Key::W, Modifiers::COMMAND),
        (Key::W, Modifiers::COMMAND | Modifiers::SHIFT),
    ];
    for cover in COVERS {
        Window::new(demo_engine()).keys_wait_under(cover, &keys, editing);
    }
}

/// A key from the control channel is the card's too: given once, not kept for the session behind it.
#[test]
fn a_scripted_key_under_the_card_does_not_act_once_the_card_is_gone() {
    for event in [Some(Key::B), None] {
        let mut window = Window::new(demo_engine());
        editing(&mut window.app);
        window.cover(Cover::Card);
        let before = window.state();
        window.app.synthetic = match event {
            Some(key) => {
                [true, false].map(|pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }).to_vec()
            }
            None => vec![Event::Text("b".into())],
        };
        window.frames(2);
        assert!(!crate::control::gesture_pending(&window.app), "{event:?} is given again on each frame");
        assert!(window.card());
        window.uncover();
        assert!(window.state() == before, "{event:?} acted on the session");
    }
}

#[test]
fn the_piano_roll_leaves_its_keys_to_a_modal() {
    let keys = [
        (Key::Delete, Modifiers::NONE),
        (Key::Backspace, Modifiers::NONE),
        (Key::ArrowUp, Modifiers::NONE),
        (Key::ArrowRight, Modifiers::NONE),
        (Key::A, Modifiers::COMMAND),
    ];
    for cover in COVERS {
        let mut window = Window::new(demo_engine());
        window.app.ui.show_midi_editor = true;
        window.app.run("edit.select", json!({"tracks": ["Keys"]})).unwrap();
        window.frames(6);
        let roll = window.ctx.data(|d| d.get_temp::<Rect>(egui::Id::unique("localsound-midi-body"))).unwrap();
        window.frame(vec![Event::PointerMoved(roll.center())]);
        window.keys_wait_under(cover, &keys, |app| app.midi.selected = vec![0]);
    }
}

/// A dialog opened with the mouse has no field with the focus: nothing but the dialog itself tells whose the keys are.
#[test]
fn the_piano_roll_leaves_its_keys_to_a_dialog() {
    let mut window = Window::new(demo_engine());
    window.app.ui.show_midi_editor = true;
    window.app.run("edit.select", json!({"tracks": ["Keys"]})).unwrap();
    window.frames(6);
    let roll = window.ctx.data(|d| d.get_temp::<Rect>(egui::Id::unique("localsound-midi-body"))).unwrap();
    window.frame(vec![Event::PointerMoved(roll.center())]);
    let keys = [Key::ArrowUp, Key::ArrowRight, Key::A, Key::Backspace, Key::Delete];
    let modifiers = |key| if key == Key::A { Modifiers::COMMAND } else { Modifiers::NONE };
    for id in ["setup.session", "track.new"] {
        for key in keys {
            window.app.midi.selected = vec![0];
            assert!(window.app.dialogs.open_for_command(&window.app.engine, id));
            window.frames(3);
            let before = window.app.engine.session().clone();
            // The dialog's own field gives the keyboard back, as when the mouse opened it.
            window.ctx.memory_mut(egui::Memory::stop_text_input);
            window.press(key, modifiers(key));
            assert!(*window.app.engine.session() == before, "{key:?} changed the notes behind {id}");
            assert_eq!(window.app.midi.selected, [0], "{key:?} changed the selection behind {id}");

            window.app.dialogs.open = None;
            window.frames(3);
            window.app.midi.selected = vec![0];
            window.press(key, modifiers(key));
            let acted = *window.app.engine.session() != before || window.app.midi.selected != [0];
            assert!(acted, "{key:?} does nothing without a dialog either");
        }
    }
}

#[test]
fn the_search_leaves_its_keys_to_a_modal() {
    let keys = [Key::ArrowDown, Key::A, Key::Enter, Key::Escape].map(|key| (key, Modifiers::NONE));
    for cover in COVERS {
        Window::new(demo_engine()).keys_wait_under(cover, &keys, |app| {
            app.dialogs.open = None;
            app.ui.show_search = true;
            app.palette = crate::palette::PaletteState { query: "mute".into(), selected: 0 };
        });
    }
}

/// The offer of an update never covers a dialog ([`updates_ui::tick`]); another modal can.
#[test]
fn a_dialog_leaves_its_keys_to_a_modal() {
    let keys = [Key::A, Key::Enter, Key::Escape].map(|key| (key, Modifiers::NONE));
    Window::new(demo_engine()).keys_wait_under(Cover::Modal, &keys, |app| {
        let kick = app.engine.session().tracks[0].id;
        app.dialogs.open_rename_track(kick, "Boom");
    });
    let rows = [
        (Key::ArrowDown, Modifiers::COMMAND),
        (Key::ArrowRight, Modifiers::COMMAND),
        (Key::ArrowDown, Modifiers::COMMAND | Modifiers::SHIFT),
        (Key::Enter, Modifiers::NONE),
    ];
    Window::new(demo_engine()).keys_wait_under(Cover::Modal, &rows, |app| {
        app.dialogs.open = None;
        assert!(app.dialogs.open_for_command(&app.engine, "track.new"));
    });
}

#[test]
fn the_send_window_leaves_escape_to_a_modal() {
    for cover in COVERS {
        let mut window = Window::new(Engine::default());
        let vox = window.app.engine.session().tracks[0].id;
        window.app.run("mix.new_bus", json!({"name": "Verb"})).unwrap();
        window.app.run("mix.send", json!({"track": vox.0, "slot": 0, "bus": "Verb"})).unwrap();
        window.keys_wait_under(cover, &[(Key::Escape, Modifiers::NONE)], |app| app.ui.send_window = Some((vox, 0)));
    }
}

#[test]
fn an_escape_for_a_modal_above_it_does_not_cancel_the_bounce() {
    let mut window = Window::new(demo_engine());
    let file = window.dir.join("Mix.wav");
    bounce::start(&mut window.app, &json!({"path": file.to_string_lossy()}));
    window.frames(2);
    window.cover(Cover::Modal);
    assert!(window.app.bounce.is_some(), "{}", window.app.ui.status);
    window.press(Key::Escape, Modifiers::NONE);
    assert_ne!(window.app.ui.status, "Bounce cancelled");
}

fn can_close(app: &mut SoundApp) -> bool {
    !app.holds_open_work(&egui::Context::default(), Instant::now())
}

/// An app with nothing to lose.
fn idle_app() -> SoundApp {
    let mut app = SoundApp::new(Engine::default(), None, Services::default());
    assert!(can_close(&mut app));
    app
}

#[test]
fn an_update_waits_for_everything_a_close_would_lose() {
    type Case = (&'static str, fn(&mut SoundApp));
    let cases: &[Case] = &[
        ("a changed session", |app| {
            app.run("track.new", json!({})).unwrap();
        }),
        ("a name being typed", |app| app.typed = Some(typed::typed_for_test("Verse"))),
        ("a take", |app| app.engine.transport.recording = true),
        ("a dialog", |app| app.dialogs.open_rename_track(localsound_model::TrackId(1), "Vox")),
        ("an import", |app| import::start(app, json!({"path": "Loop.wav"}))),
        ("input the control channel has yet to give", |app| app.synthetic.push(Event::Text("a".into()))),
    ];
    for (what, open) in cases {
        let mut app = idle_app();
        open(&mut app);
        assert!(!can_close(&mut app), "{what}: the update closes over it");
    }
}

/// It loses nothing, and the card covers the Stop button and has the Space bar.
#[test]
fn an_update_does_not_wait_for_the_sound_playing() {
    let mut app = idle_app();
    app.engine.transport.playing = true;
    assert!(can_close(&mut app));
}

#[test]
fn an_update_waits_for_a_bounce() {
    let mut window = Window::new(demo_engine());
    let file = window.dir.join("Mix.wav");
    bounce::start(&mut window.app, &json!({"path": file.to_string_lossy()}));
    assert!(window.app.bounce.is_some(), "{}", window.app.ui.status);
    assert!(window.app.is_asking() && !can_close(&mut window.app));
}

#[test]
fn an_import_that_never_ends_does_not_hold_an_update_for_good() {
    let (mut progress, start) = (Progress::default(), Instant::now());
    let says = |what: &str| Some(what.to_string());
    assert!(!progress.moving(None, start));
    assert!(progress.moving(says("Loop.wav"), start));
    assert!(progress.moving(says("Loop.wav"), start + STUCK - Duration::from_secs(1)));
    assert!(!progress.moving(says("Loop.wav"), start + STUCK), "nothing new for {STUCK:?}");
    // It moved after all.
    assert!(progress.moving(says("Vox.wav"), start + STUCK));
    assert!(!progress.moving(None, start + STUCK));
}

#[test]
fn an_update_waits_for_a_held_button_and_for_text_being_typed() {
    let mut app = idle_app();
    let ctx = egui::Context::default();
    let at = Pos2::new(5.0, 5.0);
    let press = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let mut pass = |events: Vec<Event>, field: bool| {
        let mut text = String::from("Vox");
        let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
            if field {
                ui.text_edit_singleline(&mut text).request_focus();
            }
        });
        out.textures_delta.clear();
        app.holds_open_work(&ctx, Instant::now())
    };
    assert!(pass(vec![Event::PointerMoved(at), press(true)], false), "a button is down");
    assert!(!pass(vec![press(false)], false), "let go, as on the card's own button");
    assert!(pass(vec![], true), "a field has the keyboard");
}

/// The taskbar's Close, or the control channel: the question is on the screen, not under the card, in the same frame.
#[test]
fn the_offer_steps_aside_for_the_question_to_save() {
    for id in ["app.quit", "session.close"] {
        let mut window = Window::new(Engine::default());
        window.cover(Cover::Card);
        dialogs::run_or_ask(&mut window.app, id, json!({})).unwrap();
        assert!(matches!(window.app.dialogs.open, Some(Dialog::SaveChanges { .. })), "{id}");
        assert!(!window.card(), "{id}: the question would be under the card");
    }
}

/// A check that ends while the app asks something: its offer waits for the answer, and is not lost.
#[test]
fn an_offer_waits_for_the_dialog_on_the_screen() {
    let mut window = Window::new(Engine::default());
    let (found, wait) = std::sync::mpsc::channel();
    updates_ui::find_for_test(&mut window.app, &window.dir, wait);
    window.frames(1);
    window.app.dialogs.open_rename_track(localsound_model::TrackId(1), "Vox");
    window.frames(1);
    found.send(()).unwrap();
    // More than the check's thread needs to say so.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(500) {
        window.frames(1);
        assert!(!window.card(), "over the dialog");
        std::thread::sleep(Duration::from_millis(10));
    }
    window.app.dialogs.open = None;
    let start = Instant::now();
    while !window.card() {
        assert!(start.elapsed() < Duration::from_secs(30), "the offer was lost");
        window.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The offer comes up when the person pauses. One that still waits for that is not on the screen, and a dialog opened
/// meanwhile does not lose it.
#[test]
fn an_offer_that_waits_for_a_pause_is_not_lost_to_a_dialog() {
    let mut window = Window::new(Engine::default());
    let (found, wait) = std::sync::mpsc::channel();
    updates_ui::find_for_test(&mut window.app, &window.dir, wait);
    found.send(()).unwrap();
    // More than the check's thread needs to say so.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(500) {
        window.press(Key::F20, Modifiers::NONE);
        assert!(!window.card(), "over the typing");
        std::thread::sleep(Duration::from_millis(10));
    }
    window.app.dialogs.open_rename_track(localsound_model::TrackId(1), "Vox");
    window.frames(2);
    window.app.dialogs.open = None;
    let start = Instant::now();
    while !window.card() {
        assert!(start.elapsed() < Duration::from_secs(30), "the offer was lost");
        window.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A dialog that is there from the start holds the offer, not the window's lock: without it the update of another
/// window would take this one for closed.
#[test]
fn the_first_frame_takes_the_update_lock_under_a_dialog_too() {
    let mut window = Window::new(Engine::default());
    window.app.dialogs.open_rename_track(localsound_model::TrackId(1), "Vox");
    window.app.updates_rt = updates_ui::Runtime::default();
    let (_found, wait) = std::sync::mpsc::channel();
    updates_ui::find_for_test(&mut window.app, &window.dir, wait);
    window.frames(1);
    assert!(window.app.is_asking());
    assert_eq!(craft_update::self_update::window_open(&craft_update::Paths::under(&window.dir)), Some(true));
}
