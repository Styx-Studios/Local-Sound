use std::path::{Path, PathBuf};

/// What the app asks of the computer it runs on: file dialogs, the audio devices, the user's folder. All off by
/// default, and only the desktop app's `main` turns them on, so a test reaches none of it. The dialogs return paths
/// as picked: the caller converts one to text where a command takes it ([`crate::dialogs::unicode`]).
#[derive(Default)]
pub struct Services {
    pub pick_open: Option<Box<dyn Fn(&str, &[&str]) -> Option<PathBuf>>>,
    /// The purpose and the file to start from.
    pub pick_save: Option<Box<dyn Fn(&str, &Path) -> Option<PathBuf>>>,
    /// The folder to start in.
    pub pick_folder: Option<Box<dyn Fn(&Path) -> Option<PathBuf>>>,
    /// The sound card and the microphone.
    pub audio: localsound_playback::Devices,
    /// The user's folder, which the Workspace window lists first.
    pub home: Option<PathBuf>,
}
