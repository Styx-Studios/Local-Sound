//! The suite's Help shell: a Help menu with Check for Updates… and About (last), and a Preferences
//! window whose "Check for updates at startup" switch (on by default) gates the check at launch.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use localsound_ui_egui::{Services, SoundApp, UiState, menus};
use serde_json::json;

fn harness(app: SoundApp) -> Harness<'static, SoundApp> {
    let mut h = Harness::builder().with_size(vec2(1440.0, 860.0)).with_pixels_per_point(1.0).build_ui_state(
        |ui, app: &mut SoundApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    h
}

fn app() -> SoundApp {
    SoundApp::new(localsound_engine::demo::demo_engine(), None, Services::default())
}

#[test]
fn help_menu_lists_check_for_updates_then_about_last() {
    assert_eq!(menus::HELP_MENU.iter().map(|(_, label)| *label).collect::<Vec<_>>(), ["Check for Updates…", "About Local Sound"]);
    let mut h = harness(app());
    h.get_by_label("Help").click();
    h.run_steps(3);
    h.get_by_label("About Local Sound").click();
    h.run_steps(3);
    assert!(h.state().ui.show_about, "Help › About Local Sound opens the About window");
}

#[test]
fn check_for_updates_at_startup_is_on_by_default_and_kept_from_old_settings() {
    assert!(UiState::default().check_updates_at_startup);
    let old: UiState = serde_json::from_value(json!({"recent_sessions": []})).unwrap();
    assert!(old.check_updates_at_startup, "settings saved before the switch existed keep the check on");
}

#[test]
fn setup_preferences_opens_the_preferences_window() {
    let mut app = app();
    menus::invoke_menu(&mut app, "setup.preferences", "Setup > Preferences...");
    assert!(app.ui.show_preferences);
}

#[test]
fn the_preferences_switch_turns_the_startup_check_off() {
    let mut app = app();
    app.set_startup_update_check(true);
    assert!(app.startup_update_check_active());
    app.run("window.preferences", json!({"value": true})).unwrap();
    let mut h = harness(app);
    h.get_by_label("Check for updates at startup").click();
    h.run_steps(3);
    assert!(!h.state().ui.check_updates_at_startup);
    assert!(!h.state().startup_update_check_active(), "with the switch off the app does not check at launch");
}
