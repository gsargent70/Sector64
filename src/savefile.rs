//! Saving over a file without risking it: the new one is written whole
//! beside it, then takes its place. A disk that fills up, or a crash part
//! way, leaves the old file as it was.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Write `bytes` to `path`, replacing a file there only once the new one is
/// whole. The file keeps its permissions, its owner and any links to it.
///
/// Where it can't be done that way (a folder no new file can go in, a file
/// with several names, a device), it's written in place, as
/// [`std::fs::write`] does.
pub fn save(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    let bytes = bytes.as_ref();
    // Through a link, to the file it names.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let old = match fs::metadata(&target) {
        Ok(m) => {
            // Refused here if the file can't be written: a rename wouldn't
            // ask.
            OpenOptions::new().write(true).open(&target)?;
            if !m.is_file() || names(&m) > 1 {
                return fs::write(&target, bytes);
            }
            Some(m)
        }
        // A link to nothing, or nothing.
        Err(_) if fs::symlink_metadata(path).is_ok() => return fs::write(path, bytes),
        Err(_) => None,
    };

    static COUNT: AtomicU32 = AtomicU32::new(0);
    let part = target.with_file_name(format!(
        ".sector64-{}-{}.part",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    let Ok(mut file) = OpenOptions::new().write(true).create_new(true).open(&part) else {
        return fs::write(&target, bytes);
    };
    let written = file.write_all(bytes).and_then(|()| match file.sync_all() {
        Err(e) if cant_sync(&e) => Ok(()),
        r => r,
    });
    let same = written.is_ok() && old.is_none_or(|m| match_owner(&file, &m));
    drop(file);
    let placed = same && fs::rename(&part, &target).is_ok();
    if !placed {
        let _ = fs::remove_file(&part);
    }
    written?;
    if placed {
        Ok(())
    } else {
        fs::write(&target, bytes)
    }
}

/// Whether a failed sync only means that this place has none (a Mac's
/// network shares), so the file is as well written as it can be. A full
/// disk or a fault can show up at the sync too: those are errors.
fn cant_sync(e: &io::Error) -> bool {
    // ENOTTY, and ENOTSUP and EOPNOTSUPP, which are numbered per system.
    let codes: &[i32] = if cfg!(target_vendor = "apple") {
        &[25, 45, 102]
    } else if cfg!(unix) {
        &[25, 95]
    } else {
        &[]
    };
    matches!(
        e.kind(),
        io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput
    ) || e.raw_os_error().is_some_and(|c| codes.contains(&c))
}

/// How many names (hard links) a file has.
#[cfg(unix)]
fn names(m: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::nlink(m)
}

#[cfg(not(unix))]
fn names(_: &fs::Metadata) -> u64 {
    1
}

/// Give `file` the owner and permissions of `m`; whether it could.
#[cfg(unix)]
fn match_owner(file: &File, m: &fs::Metadata) -> bool {
    use std::os::unix::fs::{fchown, MetadataExt};
    let Ok(now) = file.metadata() else {
        return false;
    };
    let differs = |new: u32, old: u32| (new != old).then_some(new);
    let (uid, gid) = (differs(m.uid(), now.uid()), differs(m.gid(), now.gid()));
    if (uid.is_some() || gid.is_some()) && fchown(file, uid, gid).is_err() {
        return false;
    }
    file.set_permissions(m.permissions()).is_ok()
}

#[cfg(not(unix))]
fn match_owner(_: &File, _: &fs::Metadata) -> bool {
    true
}

/// Write `bytes` into the folder `dir` as `name`, never replacing a file:
/// a name that's taken gets ` (2)`, ` (3)` and so on
/// ([`crate::listing::numbered`]). A file that holds just these bytes
/// already is left and used, unless it's in `written`, what the same job
/// has written so far. Returns where it is.
pub fn save_new(
    dir: &Path,
    name: &str,
    bytes: impl AsRef<[u8]>,
    written: &mut Vec<PathBuf>,
) -> io::Result<PathBuf> {
    let bytes = bytes.as_ref();
    let mut n = 1;
    loop {
        let to = dir.join(crate::listing::numbered(name, n));
        n += 1;
        if written.contains(&to) {
            continue;
        }
        match OpenOptions::new().write(true).create_new(true).open(&to) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(bytes) {
                    drop(file);
                    let _ = fs::remove_file(&to);
                    return Err(e);
                }
            }
            Err(_) if fs::symlink_metadata(&to).is_ok() => {
                let same = fs::metadata(&to)
                    .is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
                    && fs::read(&to).is_ok_and(|old| old == bytes);
                // Where capitals don't matter, this can be one just written.
                let ours = |w: &PathBuf| {
                    w.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase()
                };
                if !same || written.iter().any(ours) {
                    continue;
                }
            }
            Err(e) => return Err(e),
        }
        written.push(to.clone());
        return Ok(to);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_place_without_sync_is_no_error_but_a_full_disk_is() {
        let os = io::Error::from_raw_os_error;
        let none = if cfg!(target_vendor = "apple") {
            45
        } else {
            95
        };
        assert!(cant_sync(&os(none)) && cant_sync(&os(22)) && cant_sync(&os(25)));
        // EIO and ENOSPC.
        assert!(!cant_sync(&os(5)) && !cant_sync(&os(28)));
    }
}
