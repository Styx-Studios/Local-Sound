//! Test tooling shared by the workspace's tests. A dev-dependency only: `cargo xtask layers` refuses it
//! as a normal dependency. Std only, so every crate can use it at no build cost.
//!
//! A test that needs a file or a folder asks [`scratch`] for its path: no other call gets the same one,
//! in this process or in another, and it is gone when the test ends.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

/// A path named `name` in a new folder of its own in the system's temporary folder. Nothing is at the path
/// yet: the test makes the file or the folder it wants there.
///
/// The folder goes, with whatever is in it, when the thread that asked for it ends, which in a test is after
/// everything the test holds is dropped, also when it failed. A thread that is still using a file there (on
/// Windows) keeps it, and so does a killed process.
pub fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let temp = std::env::temp_dir();
    let folder = loop {
        let folder = temp.join(format!("localsound-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        // Made, not reused: one that is there belongs to an old process of the same number, or was planted.
        match std::fs::create_dir(&folder) {
            Ok(()) => break folder,
            Err(e) => assert!(e.kind() == std::io::ErrorKind::AlreadyExists, "no test folder {}: {e}", folder.display()),
        }
    };
    let path = folder.join(name);
    OWNED.with_borrow_mut(|owned| owned.0.push(folder));
    path
}

thread_local! {
    static OWNED: RefCell<Owned> = const { RefCell::new(Owned(Vec::new())) };
}

/// The folders [`scratch`] made for this thread.
struct Owned(Vec<PathBuf>);

impl Drop for Owned {
    fn drop(&mut self) {
        for folder in &self.0 {
            // A worker the test left behind may be closing its last file.
            for wait in [0, 20, 100] {
                std::thread::sleep(Duration::from_millis(wait));
                if std::fs::remove_dir_all(folder).is_ok() || !folder.exists() {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scratch_path_is_its_own_and_goes_with_the_thread() {
        let (first, second) = std::thread::spawn(|| {
            let (first, second) = (scratch("same"), scratch("same"));
            assert!(!first.exists() && first.parent().unwrap().is_dir());
            std::fs::create_dir_all(first.join("deep")).unwrap();
            std::fs::write(first.join("deep/file"), b"x").unwrap();
            std::fs::write(&second, b"y").unwrap();
            (first, second)
        })
        .join()
        .unwrap();
        assert_ne!(first, second);
        assert_eq!((first.file_name(), second.file_name()), (Some("same".as_ref()), Some("same".as_ref())));
        assert!(!first.parent().unwrap().exists() && !second.parent().unwrap().exists());
    }
}
