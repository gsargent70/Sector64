//! Opens a path as whatever it holds, a disk image or an archive, and finds
//! such files in folders: for the tools and windows that take either.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::listing::{opens, read_archive, zipcode_parts, ListedFile};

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
    Ok(Some(lone(&name, bytes)))
}

/// A program in a file of its own, as a listing of one: `name` is the
/// file's.
pub fn lone(name: &str, bytes: Vec<u8>) -> ListedFile {
    ListedFile {
        name: crate::build::cbm_name(name),
        kind: "prg",
        data: Ok(bytes),
        packed: None,
        record_len: 0,
    }
}

/// Whether a file found in a folder belongs to a collection: an image, an
/// archive, a program, or the first part of a Zip-Code set.
pub fn collectable(name: &str) -> bool {
    // The set's other parts go with the first, whatever their extension.
    if matches!(name.as_bytes(), [b'2'..=b'4', b'!', ..]) {
        return false;
    }
    opens(name)
        || name.to_ascii_lowercase().ends_with(".prg")
        || (name.starts_with("1!") && name.len() > 2)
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
    let mut unread = Vec::new();
    Walk {
        recursive,
        keep,
        inside: Vec::new(),
        out,
        unread: &mut unread,
        links: false,
    }
    .folder(dir)?;
    match unread.into_iter().next() {
        Some((_, why)) => Err(why),
        None => Ok(()),
    }
}

/// [`walk`], folders and all, going on past those inside that can't be read:
/// they're added to `unread`, with why.
pub fn walk_past(
    dir: &Path,
    keep: &dyn Fn(&str) -> bool,
    out: &mut Vec<PathBuf>,
    unread: &mut Vec<(PathBuf, String)>,
) -> Result<(), String> {
    Walk {
        recursive: true,
        keep,
        inside: Vec::new(),
        out,
        unread,
        links: true,
    }
    .folder(dir)
}

struct Walk<'a> {
    recursive: bool,
    keep: &'a dyn Fn(&str) -> bool,
    /// The folders it's in, so a link back to one isn't followed.
    inside: Vec<PathBuf>,
    out: &'a mut Vec<PathBuf>,
    unread: &'a mut Vec<(PathBuf, String)>,
    /// Links that lead nowhere count as unread.
    links: bool,
}

impl Walk<'_> {
    fn folder(&mut self, dir: &Path) -> Result<(), String> {
        let failed = |e| format!("cannot read {}: {e}", dir.display());
        // Some of Windows' virtual drives can't say.
        let real = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        if self.inside.contains(&real) {
            return Ok(());
        }
        let mut entries = Vec::new();
        for e in std::fs::read_dir(dir).map_err(failed)? {
            match e {
                Ok(e) => entries.push(e),
                Err(e) => self.unread.push((dir.to_path_buf(), failed(e))),
            }
        }
        entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
        self.inside.push(real);
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let p = e.path();
            let what = std::fs::metadata(&p);
            if let (Err(e), true) = (&what, self.links) {
                let why = format!("cannot read {}: {e}", p.display());
                self.unread.push((p, why));
            } else if what.is_ok_and(|m| m.is_dir()) {
                if self.recursive {
                    if let Err(why) = self.folder(&p) {
                        self.unread.push((p, why));
                    }
                }
            } else if (self.keep)(&name) {
                self.out.push(p);
            }
        }
        self.inside.pop();
        Ok(())
    }
}

/// Whether `name` matches `pattern`, where `*` is any run of characters and
/// `?` any one, letters in either case (as Windows matches).
pub fn wildcard(pattern: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (
        pattern.to_lowercase().chars().collect(),
        name.to_lowercase().chars().collect(),
    );
    let (mut pi, mut ni, mut star, mut mark) = (0, 0, None, 0);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}
