//! Plugin descriptions for the mixer commands. Only built-in plugins resolve: Local Sound keeps
//! third-party inserts (CLAP, VST3, Audio Units ids) in the session but does not host those
//! formats (see the ROADMAP), so no third-party id has a description here.

use localsound_dsp::PluginInfo;

/// A built-in plugin's description; `None` for any other id.
pub fn plugin_info(id: &str) -> Option<&'static PluginInfo> {
    localsound_dsp::plugin_info(id)
}

#[cfg(test)]
mod tests {
    use crate::Engine;
    use serde_json::json;

    #[test]
    fn unknown_insert_is_an_error() {
        let mut e = Engine::default();
        e.execute("track.new", &json!({})).unwrap();
        let t = e.session().tracks[0].id.0;
        let r = e.execute("mix.insert", &json!({"track": t, "plugin": "clap:no.such.plugin"}));
        assert!(r.is_err());
        assert!(super::plugin_info("eq_7band").is_some());
        assert!(super::plugin_info("clap:no.such.plugin").is_none());
    }

    #[test]
    fn a_third_party_insert_is_not_accepted_by_the_mixer_commands() {
        let mut e = Engine::default();
        e.execute("track.new", &json!({})).unwrap();
        let t = e.session().tracks[0].id.0;
        let id = "vst3:00000000000000000000000000000000";
        assert!(e.execute("mix.insert", &json!({"track": t, "plugin": "vst3:not-hex"})).is_err());
        assert!(super::plugin_info(id).is_none());
        assert!(e.execute("mix.insert", &json!({"track": t, "plugin": id})).is_err(), "third-party formats are not hosted");
    }
}
