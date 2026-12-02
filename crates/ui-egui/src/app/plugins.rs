use super::{SoundApp, TrackId};

impl SoundApp {
    /// Opens the insert just picked from its menu (its plugin window).
    pub(super) fn open_inserted(&mut self) {
        let Some((track, slot)) = self.pending_open.take() else { return };
        // The slot must still hold a plugin (a stale pick opens nothing).
        if !self.engine.session().track(track).and_then(|t| t.mixer.inserts.get(slot)).is_some_and(Option::is_some) {
            return;
        }
        if !self.ui.plugin_windows.contains(&(track, slot)) {
            self.ui.plugin_windows.push((track, slot));
        }
    }
}

/// The status line naming the plugin in `slot` (an insert index or
/// [`localsound_mix::INSTRUMENT_SLOT`]), which the engine took out of the signal path.
pub(crate) fn failed_plugin_status(s: &localsound_model::Session, track: TrackId, slot: usize) -> Option<String> {
    let t = s.track(track)?;
    let ins = if slot == localsound_mix::INSTRUMENT_SLOT { t.instrument.as_ref() } else { t.mixer.inserts.get(slot)?.as_ref() }?;
    let name = crate::mix_window::plugin_info(&ins.plugin).map_or(ins.plugin.as_str(), |p| p.name);
    Some(format!("{name} on {} put out invalid audio, so it is bypassed until playback stops or starts again.", t.name))
}
