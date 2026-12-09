//! Temp folders for the GUI tests.
//!
//! Every test folder lives under one root per test run,
//! `<temp>/s64gui-tests/<pid>`. The first test to ask for it removes the
//! roots of earlier runs that have ended, so the temp dir holds at most one
//! root per test run in progress plus the last finished one, however often
//! the tests run.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// This test run's root folder, created on first use.
pub(crate) fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let parent = std::env::temp_dir().join("s64gui-tests");
        sweep(&parent, std::process::id());
        let d = parent.join(std::process::id().to_string());
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}

/// A fresh, empty folder named `name` in this run's root.
pub(crate) fn dir(name: &str) -> PathBuf {
    let d = root().join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Remove the roots under `parent` left by runs that have ended.
fn sweep(parent: &Path, me: u32) {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for e in entries.flatten() {
        let pid = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok());
        if pid.is_some_and(|pid| pid != me && !still_running(pid, &e.path())) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Whether the test run that made `dir` may still be going.
fn still_running(pid: u32, dir: &Path) -> bool {
    if cfg!(target_os = "linux") {
        return Path::new("/proc").join(pid.to_string()).exists();
    }
    // Elsewhere, without a std way to ask about a PID: a root untouched
    // for a day is from a run that has ended.
    let age = std::fs::metadata(dir)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok());
    age.is_none_or(|a| a < std::time::Duration::from_secs(24 * 60 * 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_removes_ended_runs_and_keeps_live_ones() {
        let parent = dir("sweep");
        let me = std::process::id();
        let ended = parent.join("4294967295"); // no such PID
        let mine = parent.join(me.to_string());
        let other = parent.join("not-a-pid");
        for d in [&ended, &mine, &other] {
            std::fs::create_dir_all(d.join("inside")).unwrap();
        }
        sweep(&parent, me);
        if cfg!(target_os = "linux") {
            assert!(!ended.exists(), "an ended run's root is removed");
        }
        assert!(mine.exists(), "this run's root stays");
        assert!(other.exists(), "folders not named by a PID are left alone");
    }

    #[test]
    fn every_test_folder_is_inside_this_runs_root() {
        let d = dir("inside-root");
        assert!(d.starts_with(std::env::temp_dir().join("s64gui-tests")));
        assert!(d.starts_with(root()));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
    }
}
