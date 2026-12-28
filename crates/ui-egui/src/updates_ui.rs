//! Software updates, background check at startup, and startup prompt modal.

use std::ffi::OsString;

use crate::SoundApp;

use craft_update::dialog::{CheckResultDialog, CheckResultResponse};
use craft_update::updater::{Action, Status, Updater};

pub(crate) struct Runtime {
    /// Only the installed app has one ([`SoundApp::connect_updater`]): even idle it holds the window lock in the
    /// user's folders and calls off an update nothing waits for. Off in tests.
    updater: Option<Updater>,
    /// The options the app is started again with after an update ([`restart_args`]).
    again: Vec<OsString>,
    check_requested: bool,
    /// The check-result dialog is showing.
    manual_window_open: bool,
    result_dialog: CheckResultDialog,
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            updater: None,
            again: Vec::new(),
            check_requested: false,
            manual_window_open: false,
            result_dialog: CheckResultDialog::new(&crate::UPDATE_APP, env!("CARGO_PKG_VERSION")),
        }
    }
}

impl SoundApp {
    /// Lets the app look for a newer release, when it starts (Setup › Preferences › Check for updates at startup)
    /// and when asked, and install it. The updated app starts with the options in `again`, which must not hold a
    /// secret, and the session that was open. Only the desktop app's `main` calls it.
    pub fn connect_updater(&mut self, again: Vec<OsString>) {
        self.updates_rt.again = again;
        self.updates_rt.updater = Some(Updater::new(&crate::UPDATE_APP, env!("CARGO_PKG_VERSION")));
    }
}

/// The command line of the updated app: the options of this run, and the session's file, absolute because the helper
/// starts the app in another folder. An update never starts over unsaved work, so the file has it all.
fn restart_args(again: &[OsString], session: Option<&str>) -> Vec<OsString> {
    let mut args = again.to_vec();
    if let Some(session) = session.and_then(|session| std::path::absolute(session).ok()) {
        args.extend(["--".into(), session.into()]);
    }
    args
}

/// Help › Check for Updates.
pub(crate) fn check(app: &mut SoundApp) -> Result<(), String> {
    if app.updates_rt.updater.is_none() {
        return Err("only the installed app looks for updates".into());
    }
    app.updates_rt.check_requested = true;
    Ok(())
}

/// Whether the check at start runs: the preference, on by default. A function of its own because calling the check
/// goes to the network, which tests don't.
fn checks_at_start(ui: &crate::UiState) -> bool {
    ui.check_updates_at_startup
}

pub(crate) fn tick(app: &mut SoundApp, ctx: &egui::Context) {
    let at_start = checks_at_start(&app.ui);
    let rt = &mut app.updates_rt;
    let Some(updater) = &mut rt.updater else { return };
    if std::mem::take(&mut rt.check_requested) {
        updater.check_now(ctx);
        rt.manual_window_open = true;
    } else if at_start {
        updater.check_at_start(ctx);
    }
    updater.tick(ctx);
}

pub(crate) fn show(app: &mut SoundApp, ctx: &egui::Context) {
    // The restart helper is scheduled before the app closes, so no update starts over unsaved work or a take being recorded.
    let clean = !app.has_unsaved_changes() && !app.engine.transport.recording;
    let rt = &mut app.updates_rt;
    let Some(updater) = &mut rt.updater else { return };
    updater.set_restart_args(restart_args(&rt.again, app.engine.path.as_deref()));
    match updater.show_if(ctx, clean) {
        Action::OpenUrl(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
        Action::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        Action::None => {}
    }
    // Help ▸ Check for Updates shows its outcome in the shared result dialog until the user closes it.
    if rt.manual_window_open {
        match rt.result_dialog.show(ctx, updater.status()) {
            CheckResultResponse::Close => rt.manual_window_open = false,
            CheckResultResponse::CheckAgain => updater.check_now(ctx),
            CheckResultResponse::None => {}
        }
        // A found update goes to the startup prompt, which takes over from the dialog.
        if matches!(updater.status(), Status::Idle) {
            rt.manual_window_open = false;
        }
    }
    // Closing the dialog dismisses the outcome it showed.
    if !rt.manual_window_open {
        updater.dismiss_status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_check_at_start_follows_the_preference() {
        let mut ui = crate::UiState::default();
        assert!(checks_at_start(&ui), "on as it ships");
        ui.check_updates_at_startup = false;
        assert!(!checks_at_start(&ui));
    }

    #[test]
    fn the_updated_app_opens_the_same_session_with_the_same_options() {
        let again = [OsString::from("--no-audio")];
        assert_eq!(restart_args(&[], None), Vec::<OsString>::new());
        assert_eq!(restart_args(&again, None), again);
        // A name that starts with `-`, given in the folder the app was started from.
        let args = restart_args(&again, Some("-song.localsound"));
        assert_eq!(args[..2], ["--no-audio", "--"]);
        let session = std::path::Path::new(&args[2]);
        assert!(session.is_absolute() && session.ends_with("-song.localsound"), "{args:?}");
    }

    #[test]
    fn the_app_is_born_without_an_updater_and_says_so_when_asked_to_check() {
        let mut app = SoundApp::new(localsound_engine::Engine::default(), None, crate::Services::default());
        assert!(app.updates_rt.updater.is_none());
        let refused = app.run("app.checkForUpdates", serde_json::json!({})).unwrap_err();
        assert!(refused.contains("only the installed app"), "{refused}");
        assert!(!app.updates_rt.check_requested && !app.updates_rt.manual_window_open);
    }
}
