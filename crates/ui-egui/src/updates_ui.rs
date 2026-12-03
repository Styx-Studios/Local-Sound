//! Software updates, background check at startup, and startup prompt modal.

use crate::SoundApp;

use craft_update::dialog::{CheckResultDialog, CheckResultResponse};
use craft_update::updater::{Action, Status, Updater};

pub(crate) struct Runtime {
    updater: Updater,
    /// The desktop app turns the check at start on; tests leave it off.
    startup_check: bool,
    check_requested: bool,
    /// The check-result dialog is showing.
    manual_window_open: bool,
    result_dialog: CheckResultDialog,
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            updater: Updater::new(&crate::UPDATE_APP, env!("CARGO_PKG_VERSION")),
            startup_check: false,
            check_requested: false,
            manual_window_open: false,
            result_dialog: CheckResultDialog::new(&crate::UPDATE_APP, env!("CARGO_PKG_VERSION")),
        }
    }
}

impl SoundApp {
    /// Whether the app asks for a newer release when it starts (off until the desktop app turns it on).
    pub fn set_startup_update_check(&mut self, on: bool) {
        self.updates_rt.startup_check = on;
    }

    /// Whether the app checks for a newer release at launch: the desktop app turned the check on
    /// and the user left "Check for updates at startup" on in Setup › Preferences.
    pub fn startup_update_check_active(&self) -> bool {
        self.updates_rt.startup_check && self.ui.check_updates_at_startup
    }
}

pub(crate) fn check(app: &mut SoundApp) {
    app.updates_rt.check_requested = true;
}

pub(crate) fn tick(app: &mut SoundApp, ctx: &egui::Context) {
    let at_start = app.startup_update_check_active();
    let rt = &mut app.updates_rt;
    if std::mem::take(&mut rt.check_requested) {
        rt.updater.check_now(ctx);
        rt.manual_window_open = true;
    } else if at_start {
        rt.updater.check_at_start(ctx);
    }
    rt.updater.tick(ctx);
}

pub(crate) fn show(app: &mut SoundApp, ctx: &egui::Context) {
    // The restart helper is scheduled before the app closes, so no update starts over unsaved work or a take being recorded.
    let clean = !app.has_unsaved_changes() && !app.engine.transport.recording;
    match app.updates_rt.updater.show_if(ctx, clean) {
        Action::OpenUrl(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
        Action::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        Action::None => {}
    }
    // Help ▸ Check for Updates shows its outcome in the shared result dialog until the user closes it.
    let rt = &mut app.updates_rt;
    if rt.manual_window_open {
        match rt.result_dialog.show(ctx, rt.updater.status()) {
            CheckResultResponse::Close => rt.manual_window_open = false,
            CheckResultResponse::CheckAgain => rt.updater.check_now(ctx),
            CheckResultResponse::None => {}
        }
        // A found update goes to the startup prompt, which takes over from the dialog.
        if matches!(rt.updater.status(), Status::Idle) {
            rt.manual_window_open = false;
        }
    }
    // Closing the dialog dismisses the outcome it showed.
    if !rt.manual_window_open {
        rt.updater.dismiss_status();
    }
}
