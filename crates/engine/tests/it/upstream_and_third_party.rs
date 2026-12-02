//! Files made by the app Local Sound was ported from, and sessions that carry plugins Local Sound
//! does not host: both open, and nothing of them is lost on the way back out.
// Integration tests: unwrapping and panicking on failure is fine here, unlike in shipped code (AGENTS.md).

use localsound_engine::Engine;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ls-compat-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The id of a CLAP/VST3/Audio Units plugin: a format Local Sound keeps in the session but does not host.
const THIRD_PARTY: &str = "vst3:00000000000000000000000000000001";

fn read_json(path: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A session saved to disk, as JSON, to edit in ways the commands refuse.
fn saved_demo(dir: &Dir, name: &str) -> String {
    let path = dir.path(name);
    localsound_engine::demo::demo_engine().execute("session.save_as", &json!({"path": path})).unwrap();
    path
}

fn track_mut<'a>(session: &'a mut Value, name: &str) -> &'a mut Value {
    session["tracks"].as_array_mut().unwrap().iter_mut().find(|t| t["name"] == name).unwrap()
}

#[test]
fn a_track_preset_from_the_ported_app_loads() {
    let dir = Dir::new("preset");
    let path = saved_demo(&dir, "song.localsound");
    let mut session = read_json(&path);
    let keys = track_mut(&mut session, "Keys").clone();
    // The preset file is the track's own fields; only the format id names the app that wrote it.
    let mut preset =
        json!({"format": "soundcraft-track-preset", "version": 1, "name": "From there", "mixer": keys["mixer"], "instrument": keys["instrument"]});
    let file = dir.path("theirs.json");
    std::fs::write(&file, preset.to_string()).unwrap();

    let mut e = Engine::default();
    let t = e.execute("track.new", &json!({"name": "New", "kind": "instrument"})).unwrap()["tracks"][0].as_u64().unwrap();
    let r = e.execute("track.load_preset", &json!({"path": file, "tracks": [t]})).unwrap();
    assert!(r.is_object(), "a preset written by the app this one was ported from loads");

    preset["format"] = json!("someone-elses-preset");
    std::fs::write(&file, preset.to_string()).unwrap();
    assert!(e.execute("track.load_preset", &json!({"path": file, "tracks": [t]})).is_err(), "any other format id is refused");

    // What this app writes carries its own id.
    let own = dir.path("own.json");
    e.execute("track.save_preset", &json!({"path": own, "tracks": [t]})).unwrap();
    assert_eq!(read_json(&own)["format"], "localsound-track-preset");
}

#[test]
fn exporting_counts_only_the_plugins_on_the_exported_clips_tracks() {
    let dir = Dir::new("export-count");
    let path = saved_demo(&dir, "song.localsound");
    let mut session = read_json(&path);
    track_mut(&mut session, "Kick")["mixer"]["inserts"] = json!([{"plugin": THIRD_PARTY, "state": "AAAA"}]);
    std::fs::write(&path, session.to_string()).unwrap();
    let mut e = Engine::default();
    localsound_engine::io::open_session(&mut e, Path::new(&path)).unwrap();
    let clip_of = |e: &Engine, name: &str| e.session().track_by_name(name).unwrap().clips()[0].id.0;

    let clean = e.execute("file.export_clips", &json!({"dir": dir.path("clean"), "clips": [clip_of(&e, "Pad")]})).unwrap();
    assert_eq!(clean["unhosted_plugins"], 0, "a clip of another track does not pass through the third-party insert");

    let affected = e.execute("file.export_clips", &json!({"dir": dir.path("affected"), "clips": [clip_of(&e, "Kick")]})).unwrap();
    assert_eq!(affected["unhosted_plugins"], 1, "the clip's own track has the third-party insert");
}

#[test]
fn a_bundle_from_the_ported_app_opens() {
    let dir = Dir::new("bundle");
    let path = saved_demo(&dir, "song.localsound");
    let mut e = Engine::default();
    localsound_engine::io::open_session(&mut e, Path::new(&path)).unwrap();
    let (bytes, _) = localsound_engine::io::session_bundle(e.session()).unwrap();

    // The app this one was ported from holds `<name>.scraft` inside the bundle. Zip stores file
    // names as plain bytes in both headers; find the session entry and rename it to a name of
    // the same length, which keeps every offset valid.
    let ext = b".localsound";
    let mut theirs = bytes.clone();
    let mut hits = 0;
    let mut i = 0;
    while i + ext.len() <= theirs.len() {
        if &theirs[i..i + ext.len()] == ext {
            let mut start = i;
            while start > 0 && theirs[start - 1].is_ascii_alphanumeric() || (start > 0 && theirs[start - 1] == b'_') {
                start -= 1;
            }
            let base = &theirs[start..i];
            if !base.is_empty() {
                let padded = format!("{}1234.scraft", String::from_utf8(base.to_vec()).unwrap());
                assert_eq!(padded.len(), i + ext.len() - start, "the renamed entry must keep its length");
                theirs[start..i + ext.len()].copy_from_slice(padded.as_bytes());
                hits += 1;
                i += ext.len();
                continue;
            }
        }
        i += 1;
    }
    assert!(hits >= 2, "the session entry was not found in the bundle ({hits})");

    let mut r = Engine::default();
    let missing = localsound_engine::io::open_session_bytes(&mut r, "Song1234.localsoundz", &theirs).unwrap();
    assert!(missing.is_empty(), "{missing:?}");
    assert_eq!(r.session().tracks.len(), e.session().tracks.len());
}

#[test]
fn a_session_with_third_party_plugins_opens_renders_and_keeps_them_when_saved() {
    let dir = Dir::new("third-party");
    let path = saved_demo(&dir, "song.localsound");
    let mut session = read_json(&path);
    let insert = json!({"plugin": THIRD_PARTY, "state": "AAAA"});
    track_mut(&mut session, "Kick")["mixer"]["inserts"] = json!([insert]);
    track_mut(&mut session, "Keys")["instrument"] = insert.clone();
    std::fs::write(&path, session.to_string()).unwrap();

    let mut e = Engine::default();
    let missing = localsound_engine::io::open_session(&mut e, Path::new(&path)).unwrap();
    assert!(missing.is_empty(), "{missing:?}");
    let has = |e: &Engine| {
        let kept = |i: &localsound_model::Insert| i.plugin == THIRD_PARTY && i.state_bytes().as_deref() == Some(&[0, 0, 0][..]);
        let kick = e.session().track_by_name("Kick").unwrap();
        let keys = e.session().track_by_name("Keys").unwrap();
        kick.mixer.inserts.iter().flatten().any(kept) && keys.instrument.as_ref().is_some_and(kept)
    };
    assert!(has(&e), "the session keeps the third-party insert and instrument it was saved with, state included");

    // Rendering works with them out of the signal path: no error, and no garbage in the file.
    let out = dir.path("mix.wav");
    let before = e.messages.len();
    let r = e.execute("file.bounce_mix", &json!({"path": out, "start": 0, "end": 4800, "dither": false})).unwrap();
    assert_eq!(r["unhosted_plugins"], 2, "the result itself says how many plugins were left out");
    assert!(
        e.messages[before..].iter().any(|m| m.contains("file.bounce_mix") && m.contains("not hosted")),
        "the bounce says the third-party plugins were left out: {:?}",
        e.messages
    );
    // With no such plugin in the session, the same command says nothing.
    let mut plain = localsound_engine::demo::demo_engine();
    let before = plain.messages.len();
    let r = plain.execute("file.bounce_mix", &json!({"path": out, "start": 0, "end": 4800, "dither": false})).unwrap();
    assert_eq!((r["unhosted_plugins"].as_u64(), plain.messages.len()), (Some(0), before), "no warning without third-party plugins");
    // A command that fails says nothing.
    let before = e.messages.len();
    assert!(e.execute("file.bounce_mix", &json!({"path": dir.path("nope.flac"), "format": "midi"})).is_err());
    assert_eq!(e.messages.len(), before, "a refused bounce leaves no warning behind");
    let (_, buf) = localsound_audio_io::decode(&std::fs::read(&out).unwrap(), Some("wav")).unwrap();
    assert!(buf.channels.iter().flatten().all(|x| x.is_finite()), "the bounce has no NaN or infinity");

    // Saving writes them back out, so nothing is lost by opening and saving in Local Sound.
    let again = dir.path("again.localsound");
    e.execute("session.save_as", &json!({"path": again})).unwrap();
    let mut r = Engine::default();
    localsound_engine::io::open_session(&mut r, Path::new(&again)).unwrap();
    assert!(has(&r), "the third-party insert and instrument survive save and reopen");
}
