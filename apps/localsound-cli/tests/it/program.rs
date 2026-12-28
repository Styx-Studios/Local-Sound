//! How a test starts `localsound-cli` when it needs nothing of a user's: the one place that says what the program
//! must not see.

use std::process::Command;

/// `localsound-cli` as a user with no settings, no running app and no token: its user folder is the test's own.
pub fn program() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_localsound-cli"));
    let home = localsound_testkit::scratch("home");
    for folder in ["USERPROFILE", "HOME", "XDG_RUNTIME_DIR"] {
        cmd.env(folder, &home);
    }
    for variable in ["LOCALSOUND_CONTROL_PORT", "LOCALSOUND_CONTROL_TOKEN"] {
        cmd.env_remove(variable);
    }
    cmd.env("LOCALSOUND_NO_PREFS", "1");
    cmd
}
