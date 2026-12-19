//! Opens a path as whatever it holds, a disk image or an archive, and finds
//! such files in folders: for the tools and windows that take either.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::listing::{read_archive, zipcode_parts, ListedFile};

/// A disk image or archive read from a path, whichever it is.
pub enum Loaded {
    /// A disk image (D64, D71, D81, G64, D2M, or a Zip-Code set joined up).
    Disk(crate::Disk),
    /// An archive's files, with the archive's file name (no extension) for
    /// naming whatever is made from it, and what kind of archive it is
    /// (e.g. `Lynx archive`).
    Archive(String, &'static str, Vec<ListedFile>),
}

impl Loaded {
    /// Every file, as a flat list.
    pub fn files(self) -> Result<Vec<ListedFile>, String> {
        match self {
            Loaded::Disk(d) => crate::listing::disk_files(&d).map_err(|e| e.to_string()),
            Loaded::Archive(_, _, files) => Ok(files),
        }
    }
}

/// Read `path` as a disk image, a Zip-Code set (any of its four parts
/// stands for the set), or an archive. Errors name the path.
pub fn load_any(path: &Path) -> Result<Loaded, String> {
    let shown = path.display();
    let read = |p: &Path| std::fs::read(p).map_err(|e| format!("cannot read {}: {e}", p.display()));
    let disk = |bytes: Vec<u8>| {
        crate::Disk::load(bytes)
            .map(Loaded::Disk)
            .map_err(|e| format!("{shown}: {e}"))
    };
    if let Some(names) = zipcode_parts(path) {
        let mut parts = Vec::with_capacity(4);
        for name in names {
            parts.push(read(&path.with_file_name(name))?);
        }
        let d64 = crate::parse_zipcode([&parts[0], &parts[1], &parts[2], &parts[3]])
            .map_err(|e| format!("{shown}: {e}"))?;
        return disk(d64);
    }
    let bytes = read(path)?;
    let name = path.file_name().and_then(OsStr::to_str).unwrap_or("");
    // A ZIP holding one disk image or archive (the usual download) is
    // that file; any other ZIP is a listing of its members.
    if crate::zip::is_zip(&bytes) {
        if let Some((inner, data)) = crate::listing::zip_inner(&bytes) {
            let shown = format!("{shown} ({inner})");
            return load_bytes(&shown, &inner, data);
        }
    }
    load_bytes(&shown.to_string(), name, bytes)
}

/// `path` as a listing of one program, when it's named `.prg`.
pub fn lone_prg(path: &Path) -> Result<Option<ListedFile>, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if !name.to_ascii_lowercase().ends_with(".prg") {
        return Ok(None);
    }
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Ok(Some(ListedFile {
        name: crate::build::cbm_name(&name),
        kind: "prg",
        data: Ok(bytes),
        packed: None,
        record_len: 0,
    }))
}

/// [`load_any`] for bytes already read: `shown` names the file in errors,
/// `name` (its extension) picks the
/// archive format, and its stem names whatever is made from it.
pub fn load_bytes(shown: &str, name: &str, bytes: Vec<u8>) -> Result<Loaded, String> {
    let disk_error = match crate::Disk::load(bytes.as_slice()) {
        Ok(disk) => return Ok(Loaded::Disk(disk)),
        Err(e) => e,
    };
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
    let ext = if crate::zip::is_zip(&bytes) {
        "zip"
    } else {
        ext
    };
    match read_archive(ext, &bytes) {
        Some(Ok(archive)) => Ok(Loaded::Archive(
            stem.to_string(),
            archive.label,
            archive.files,
        )),
        Some(Err(e)) => Err(format!("{shown}: {e}")),
        None => Err(format!(
            "{shown}: not a disk image or archive ({disk_error})"
        )),
    }
}

/// Add the files in `dir` whose names `keep` accepts to `out`, in name
/// order, and with `recursive` those in its folders too. Hidden files and
/// folders are passed over, and so is a link back to a folder it's inside.
pub fn walk(
    dir: &Path,
    recursive: bool,
    keep: &dyn Fn(&str) -> bool,
    out: &mut Vec<PathBuf>,
) -> Result<(), String> {
    walk_in(dir, recursive, keep, &mut Vec::new(), out)
}

fn walk_in(
    dir: &Path,
    recursive: bool,
    keep: &dyn Fn(&str) -> bool,
    inside: &mut Vec<PathBuf>,
    out: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let failed = |e| format!("cannot read {}: {e}", dir.display());
    let real = dir.canonicalize().map_err(failed)?;
    if inside.contains(&real) {
        return Ok(());
    }
    inside.push(real);
    let mut entries: Vec<_> = std::fs::read_dir(dir).map_err(failed)?.flatten().collect();
    entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let p = e.path();
        if p.is_dir() {
            if recursive {
                walk_in(&p, recursive, keep, inside, out)?;
            }
        } else if keep(&name) {
            out.push(p);
        }
    }
    inside.pop();
    Ok(())
}
