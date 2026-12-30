//! The user's own programs: VICE, OpenCBM and nibtools (APP-24).
//!
//! In a Flatpak, Sector64 runs in a sandbox with none of them inside it. The
//! package may start programs outside (`flatpak-spawn --host`) and see the
//! user's files, and the system's `/usr` shows at `/run/host/usr`. Here is
//! all that knows about it: where to look for a program, how to start one,
//! and a temporary folder both sides see. Everywhere else these do the
//! ordinary thing.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

/// Whether this copy runs in a Flatpak.
pub(crate) fn in_flatpak() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("FLATPAK_ID").is_some()
}

/// The folders to look for a program in: the chosen one (and its `bin`),
/// then the `PATH`. A Flatpak's own `PATH` says nothing about the system
/// outside, so there it's the usual folders.
pub(crate) fn program_dirs(chosen: &str) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if !chosen.is_empty() {
        dirs.push(PathBuf::from(chosen));
        dirs.push(Path::new(chosen).join("bin"));
    }
    if in_flatpak() {
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(Path::new(&home).join(".local/bin"));
            dirs.push(Path::new(&home).join("bin"));
        }
        dirs.extend(["/usr/local/bin", "/usr/bin", "/usr/games"].map(PathBuf::from));
    } else if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs
}

/// The first of `names` that's a program in one of `dirs`: every folder is
/// tried for the first name before the second.
pub(crate) fn find(names: &[&str], dirs: &[PathBuf]) -> Option<PathBuf> {
    let flatpak = in_flatpak();
    names.iter().find_map(|n| {
        let file = format!("{n}{}", std::env::consts::EXE_SUFFIX);
        dirs.iter().find_map(|d| program(&d.join(&file), flatpak))
    })
}

/// `path` as the system outside names it, if there's a program there.
fn program(path: &Path, flatpak: bool) -> Option<PathBuf> {
    if !flatpak {
        return path.is_file().then(|| path.to_path_buf());
    }
    let (outside, seen) = across(path)?;
    // A link there may lead somewhere only the system outside can follow.
    (seen.is_file() || seen.is_symlink()).then_some(outside)
}

/// A path from inside a Flatpak: what it's called outside, and where it
/// shows inside. `None` for the sandbox's own `/app`.
fn across(path: &Path) -> Option<(PathBuf, PathBuf)> {
    let host = Path::new("/run/host");
    if path.starts_with("/app") {
        return None;
    }
    let outside = match path.strip_prefix(host) {
        Ok(rest) => Path::new("/").join(rest),
        Err(_) => path.to_path_buf(),
    };
    let system = ["/usr", "/bin", "/etc"]
        .iter()
        .any(|p| outside.starts_with(p));
    let seen = match outside.strip_prefix("/") {
        Ok(rest) if system => host.join(rest),
        _ => outside.clone(),
    };
    Some((outside, seen))
}

/// A command that starts the program at `exe`, which [`find`] found. With
/// `ours`, a Flatpak's is stopped when this end of it is.
pub(crate) fn command(exe: &Path, ours: bool) -> Command {
    if !in_flatpak() {
        return Command::new(exe);
    }
    let mut c = Command::new("flatpak-spawn");
    c.arg("--host");
    if ours {
        c.arg("--watch-bus");
    }
    c.arg(exe);
    // It starts in the folder this is in, which has to be there outside.
    c.current_dir(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
    c
}

/// The signal that ended a program, if one did. `flatpak-spawn` gives it
/// as an exit code, the way a shell does.
#[cfg(unix)]
pub(crate) fn signal(status: &ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt as _;
    status.signal().or_else(|| {
        let code = status.code().filter(|_| in_flatpak())?;
        (129..=159).contains(&code).then_some(code - 128)
    })
}

/// Where to put temporary files the user's programs read or write. A
/// Flatpak's `/tmp` is its own; its cache folder has the same path outside.
pub(crate) fn temp_dir() -> PathBuf {
    match std::env::var_os("XDG_CACHE_HOME").filter(|_| in_flatpak()) {
        Some(cache) => PathBuf::from(cache).join("sector64"),
        None => std::env::temp_dir(),
    }
}

/// A new folder of our own in `parent`, which is made if it isn't there.
/// The name has the time in it: in a Flatpak every run has the same process
/// number, and an earlier one's VICE may still have its folder in use.
pub(crate) fn temp_folder(parent: &Path, what: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(parent)?;
    loop {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = parent.join(format!("sector64-{what}-{}-{now:x}", std::process::id()));
        match std::fs::create_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            made => return made.map(|()| dir),
        }
    }
}

/// In a Flatpak nothing empties the cache folder, so clear away what an
/// earlier run left there for a VICE that was still open: a week later it
/// won't be.
pub(crate) fn clear_old_folders() {
    if in_flatpak() {
        clear_older_than(&temp_dir(), std::time::Duration::from_secs(7 * 86_400));
    }
}

fn clear_older_than(parent: &Path, age: std::time::Duration) {
    for e in std::fs::read_dir(parent).into_iter().flatten().flatten() {
        let ours = e.file_name().to_string_lossy().starts_with("sector64-");
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|a| a > age));
        if ours && old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn temporary_folders_are_new_and_old_ones_go() {
        let parent = crate::test_temp::dir("temp-folder").join("made");
        let a = temp_folder(&parent, "vice").unwrap();
        let b = temp_folder(&parent, "vice").unwrap();
        assert_ne!(a, b);
        std::fs::create_dir(parent.join("yours")).unwrap();
        clear_older_than(&parent, std::time::Duration::from_secs(60));
        assert!(a.is_dir() && b.is_dir());
        std::thread::sleep(std::time::Duration::from_millis(20));
        clear_older_than(&parent, std::time::Duration::from_millis(1));
        assert!(!a.exists() && !b.exists() && parent.join("yours").is_dir());
    }

    #[test]
    fn paths_cross_the_sandbox_wall() {
        let both = |p: &str| {
            across(Path::new(p)).map(|(o, s)| (o.display().to_string(), s.display().to_string()))
        };
        let pair = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(
            both("/usr/bin/x64sc"),
            pair("/usr/bin/x64sc", "/run/host/usr/bin/x64sc")
        );
        // A folder picked as the sandbox sees it.
        assert_eq!(
            both("/run/host/usr/bin/x64sc"),
            pair("/usr/bin/x64sc", "/run/host/usr/bin/x64sc")
        );
        assert_eq!(
            both("/home/me/vice/bin/x64sc"),
            pair("/home/me/vice/bin/x64sc", "/home/me/vice/bin/x64sc")
        );
        assert_eq!(both("/app/bin/x64sc"), None);
    }

    /// Run again as a child that thinks it's in a Flatpak, with a stand-in
    /// `flatpak-spawn` that runs what it's given.
    #[test]
    fn a_flatpak_starts_programs_through_the_door() {
        use std::os::unix::fs::PermissionsExt as _;
        const ME: &str = "outside::tests::a_flatpak_starts_programs_through_the_door";
        if std::env::var_os("S64_FLATPAK_CHILD").is_none() {
            let d = crate::test_temp::dir("outside");
            let put = |name: &str, text: &str| {
                let p = d.join(name);
                std::fs::write(&p, text).unwrap();
                std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            };
            put(
                "flatpak-spawn",
                "#!/bin/sh\necho \"$*\" >>\"$HOME/asked\"\nwhile :; do case $1 in --*) shift ;; *) break ;; esac; done\n\"$@\"\n",
            );
            std::fs::create_dir_all(d.join(".local/bin")).unwrap();
            put(".local/bin/s64-pretend", "#!/bin/sh\npwd\nkill -SEGV $$\n");
            let path = std::env::var("PATH").unwrap_or_default();
            let out = Command::new(std::env::current_exe().unwrap())
                .args([ME, "--exact", "--nocapture"])
                .env("S64_FLATPAK_CHILD", "1")
                .env("FLATPAK_ID", "io.github.gsargent70.Sector64")
                .env("HOME", &d)
                .env("XDG_CACHE_HOME", d.join("cache"))
                .env("PATH", format!("{}:{path}", d.display()))
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            return;
        }
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        assert_eq!(temp_dir(), home.join("cache/sector64"));
        // The sandbox's own PATH isn't where the user's programs are.
        assert_eq!(find(&["flatpak-spawn"], &program_dirs("")), None);
        let exe = find(&["no-such", "s64-pretend"], &program_dirs("")).unwrap();
        assert_eq!(exe, home.join(".local/bin/s64-pretend"));
        let out = command(&exe, true).output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            home.display().to_string()
        );
        assert_eq!(signal(&out.status), Some(11));
        command(&exe, false).output().unwrap();
        assert_eq!(
            std::fs::read_to_string(home.join("asked")).unwrap(),
            format!("--host --watch-bus {0}\n--host {0}\n", exe.display())
        );
    }
}
