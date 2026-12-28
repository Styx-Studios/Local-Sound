use std::path::{Path, PathBuf};
use std::process::Output;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = localsound_testkit::scratch("script-status");
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

fn invoke(dir: &Path, args: &[&str]) -> Output {
    crate::program::program().current_dir(dir).args(args).output().unwrap()
}

#[test]
fn keep_going_runs_later_commands_and_finishes_but_reports_failure() {
    let dir = Scratch::new();
    std::fs::write(
        dir.0.join("audit.txt"),
        "audit.deliberately_invalid {}\ntrack.new {\"name\":\"After failure\",\"count\":1,\"format\":\"stereo\"}\n",
    )
    .unwrap();
    let stop = invoke(&dir.0, &["script", "audit.txt", "--save", "stopped.localsound"]);
    assert_eq!(stop.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&stop.stderr).contains("audit.deliberately_invalid"));
    assert!(!String::from_utf8_lossy(&stop.stdout).contains("track.new:"));
    assert!(!dir.0.join("stopped.localsound").exists());

    let keep = invoke(
        &dir.0,
        &["script", "audit.txt", "--keep-going", "--bounce", "after.wav", "--start", "0", "--end", "0.01", "--save", "after.localsound", "--inspect"],
    );
    assert_eq!(keep.status.code(), Some(1), "{}", String::from_utf8_lossy(&keep.stderr));
    assert!(String::from_utf8_lossy(&keep.stderr).contains("audit.deliberately_invalid"));
    let stdout = String::from_utf8_lossy(&keep.stdout);
    assert!(stdout.contains("track.new:") && stdout.contains("After failure"), "{stdout}");
    assert!(dir.0.join("after.wav").is_file());
    let info = invoke(&dir.0, &["info", "after.localsound"]);
    assert!(info.status.success(), "{}", String::from_utf8_lossy(&info.stderr));
    assert!(String::from_utf8_lossy(&info.stdout).contains("After failure"));
}

#[test]
fn successful_script_and_parsing_or_finish_failures_keep_their_status() {
    let dir = Scratch::new();
    std::fs::write(dir.0.join("good.txt"), "track.new {\"name\":\"Good\",\"count\":1,\"format\":\"stereo\"}\n").unwrap();
    let success = invoke(&dir.0, &["script", "good.txt", "--keep-going"]);
    assert!(success.status.success(), "{}", String::from_utf8_lossy(&success.stderr));

    std::fs::write(dir.0.join("bad.txt"), "track.new {bad\ntrack.new {\"name\":\"Too late\"}\n").unwrap();
    let malformed = invoke(&dir.0, &["script", "bad.txt", "--keep-going", "--save", "malformed.localsound"]);
    assert_eq!(malformed.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&malformed.stderr).contains("bad JSON"));
    assert!(!String::from_utf8_lossy(&malformed.stdout).contains("track.new:"));
    assert!(!dir.0.join("malformed.localsound").exists());

    std::fs::write(dir.0.join("parent"), "not a directory").unwrap();
    for (option, path) in [("--save", "parent/out.localsound"), ("--bounce", "parent/out.wav")] {
        let fail = invoke(&dir.0, &["script", "good.txt", "--keep-going", option, path]);
        assert_eq!(fail.status.code(), Some(1), "{option}: {}", String::from_utf8_lossy(&fail.stderr));
        assert!(String::from_utf8_lossy(&fail.stderr).contains("parent"));
    }

    std::fs::write(dir.0.join("engine.txt"), "session.save {}\ntrack.new {\"name\":\"After engine failure\",\"count\":1}\n").unwrap();
    let fail = invoke(&dir.0, &["script", "engine.txt", "--keep-going", "--save", "engine.localsound"]);
    assert_eq!(fail.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&fail.stderr).contains("session.save"));
    assert!(String::from_utf8_lossy(&fail.stdout).contains("track.new:"));
    assert!(dir.0.join("engine.localsound").is_file());

    let both_fail = invoke(&dir.0, &["script", "engine.txt", "--keep-going", "--save", "parent/out.localsound"]);
    assert_eq!(both_fail.status.code(), Some(1));
    let errors = String::from_utf8_lossy(&both_fail.stderr);
    assert!(errors.contains("session.save") && errors.contains("parent"), "{errors}");
    assert!(!errors.contains("script finished with command errors"), "{errors}");
}
