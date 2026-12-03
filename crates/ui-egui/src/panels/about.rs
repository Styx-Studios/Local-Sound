use super::{SoundApp, bold, mono, vec2};
use crate::UPDATE_APP;

/// About window tabs for version information, contributors and models.
pub(super) fn about(app: &mut SoundApp, ctx: &egui::Context) {
    let mut open = app.ui.show_about;
    if !open {
        return;
    }
    let tab_id = egui::Id::unique("about_tab");
    egui::Window::new("About Local Sound").open(&mut open).default_size(vec2(640.0, 420.0)).collapsible(false).show(ctx, |ui| {
        let mut tab = ui.data_mut(|d| d.get_temp::<u8>(tab_id)).unwrap_or(0);
        ui.horizontal(|ui| {
            for (i, l) in (0u8..).zip(["About", "Contributors", "Models"]) {
                if ui.selectable_label(tab == i, l).clicked() {
                    tab = i;
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(tab_id, tab));
        ui.separator();
        match tab {
            1 => crate::credits::contributors_ui(ui),
            2 => crate::credits::models_ui(ui),
            _ => {
                ui.label(egui::RichText::new(UPDATE_APP.name).font(bold(22.0)));
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                ui.label(UPDATE_APP.tagline);
                ui.add_space(6.0);
                ui.hyperlink_to(UPDATE_APP.repo, UPDATE_APP.repo_url());
                ui.add_space(10.0);
                // Licence notice: the engine and the interface come from the upstream project.
                ui.label("A port of SoundCraft, the open-source digital audio workstation by its contributors. The engine and the interface come from there; see the Contributors tab.");
                ui.hyperlink_to("github.com/storytold/soundcraft", "https://github.com/storytold/soundcraft");
                ui.label("Dual-licensed MIT OR Apache-2.0. Made with Rust and egui.");
            }
        }
    });
    app.ui.show_about = open;
}

/// Setup › Preferences: the app's own settings (the audio device lives in Playback Engine, the
/// look in Appearance).
pub(super) fn preferences(app: &mut SoundApp, ctx: &egui::Context) {
    let mut open = app.ui.show_preferences;
    if !open {
        return;
    }
    egui::Window::new("Preferences").open(&mut open).default_size(vec2(320.0, 120.0)).resizable(false).collapsible(false).show(ctx, |ui| {
        crate::widgets::checkbox(ui, &mut app.ui.check_updates_at_startup, "Check for updates at startup")
            .on_hover_text("Off: the app only checks when you choose Help › Check for Updates…");
    });
    app.ui.show_preferences = open;
}

pub(super) fn session_info(app: &mut SoundApp, ctx: &egui::Context) {
    let mut open = app.ui.show_session_info;
    if !open {
        return;
    }
    egui::Window::new("Session Info").open(&mut open).default_size(vec2(480.0, 360.0)).show(ctx, |ui| {
        let text = localsound_engine::inspect::session_text(&app.engine);
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label(egui::RichText::new(text).font(mono(11.0)));
        });
    });
    app.ui.show_session_info = open;
}
