//! A catalog of a collection: every file in every disk image and archive of
//! a folder tree, with its type, size and SHA-1, so the whole collection can
//! be searched and its duplicates found without reading it again.
//!
//! [`Catalog::update`] reads only what's new or changed since the last time
//! (by each file's size and date). A catalog is saved as text: a first line
//! with its version, then one line for each folder, image and file, with
//! tabs between the fields.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::anyfile::{self, collectable, Loaded};
use crate::listing::{disk_files, opens, zipcode_parts, ListedFile};

const FIRST_LINE: &str = "sector64-catalog 1";
/// A file bigger than this isn't an image of anything a C64 uses.
const BIGGEST: u64 = 64 * 1024 * 1024;

/// A collection's index.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    /// The folders it covers.
    pub roots: Vec<PathBuf>,
    /// Every disk image, archive and program in them, in path order.
    pub images: Vec<Image>,
}

/// One disk image or archive (or a program on its own).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub path: PathBuf,
    pub size: u64,
    /// When it was last changed, in nanoseconds since 1970.
    pub modified: u64,
    /// What it is: `D64`, `Lynx archive`...
    pub label: String,
    /// The disk's name; empty for anything else.
    pub title: String,
    /// Of the whole file.
    pub sha1: [u8; 20],
    pub files: Vec<File>,
    /// Why it couldn't be read, if it couldn't.
    pub error: Option<String>,
}

/// A file in an image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// The image it's in, when that's itself in a ZIP of several.
    pub within: String,
    pub name: String,
    pub kind: String,
    pub size: u64,
    pub sha1: [u8; 20],
}

/// What makes a file the same one on two disks: name, type and bytes.
type FileKey<'a> = (&'a str, &'a str, [u8; 20]);

/// How an update is going.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done: usize,
    /// How many images are new or changed, and so to be read.
    pub total: usize,
}

/// What an update changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// How many images were read, being new or changed.
    pub read: usize,
    /// How many that were in the catalog are gone.
    pub gone: usize,
    /// The folders that couldn't be read; what was known of them is kept.
    pub skipped: Vec<String>,
    /// It was stopped before it had read everything.
    pub stopped: bool,
}

/// Something a search found: an image by its name or its disk's, or a file
/// in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// Its place in [`Catalog::images`].
    pub image: usize,
    /// Its place in that image's files.
    pub file: Option<usize>,
}

impl Image {
    /// Whether the file itself couldn't be read, rather than what's in it:
    /// it's tried again at the next update.
    fn unread(&self) -> bool {
        self.error.is_some() && self.sha1 == [0; 20] && self.size <= BIGGEST
    }
}

impl File {
    /// Whether the directory lists it but its bytes can't be read.
    pub fn unread(&self) -> bool {
        self.sha1 == [0; 20]
    }
}

impl Catalog {
    /// How many files are in it, over all images.
    pub fn file_count(&self) -> usize {
        self.images.iter().map(|i| i.files.len()).sum()
    }

    /// Read a saved catalog.
    pub fn load(path: &Path) -> Result<Catalog, String> {
        let shown = path.display();
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read {shown}: {e}"))?;
        Catalog::parse(&bytes).map_err(|e| format!("{shown}: {e}"))
    }

    /// Save it, replacing the file only once the new one is whole.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let mut part = path.as_os_str().to_owned();
        part.push(".part");
        let part = PathBuf::from(part);
        std::fs::write(&part, self.to_text())
            .and_then(|_| std::fs::rename(&part, path))
            .map_err(|e| {
                let _ = std::fs::remove_file(&part);
                format!("cannot write {}: {e}", path.display())
            })
    }

    /// The catalog as it's saved.
    pub fn to_text(&self) -> String {
        let mut out = format!("{FIRST_LINE}\n");
        for r in &self.roots {
            line(&mut out, &["root", &r.to_string_lossy()]);
        }
        for i in &self.images {
            line(
                &mut out,
                &[
                    "image",
                    &i.path.to_string_lossy(),
                    &i.size.to_string(),
                    &i.modified.to_string(),
                    &i.label,
                    &i.title,
                    &hex(&i.sha1),
                    i.error.as_deref().unwrap_or(""),
                ],
            );
            for f in &i.files {
                let size = f.size.to_string();
                line(
                    &mut out,
                    &["file", &f.within, &f.name, &f.kind, &size, &hex(&f.sha1)],
                );
            }
        }
        out
    }

    /// Read a catalog's text. Anything else is refused, so `update` never
    /// writes over a file that isn't one.
    pub fn parse(bytes: &[u8]) -> Result<Catalog, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| "not a Sector64 catalog")?;
        let mut lines = text.lines();
        match lines.next() {
            Some(FIRST_LINE) => {}
            Some(l) if l.starts_with("sector64-catalog ") => {
                return Err("made by a newer Sector64".into())
            }
            _ => return Err("not a Sector64 catalog".into()),
        }
        let mut cat = Catalog::default();
        for (n, l) in lines.enumerate() {
            let fields: Vec<String> = l.split('\t').map(unescape).collect();
            let fields: Vec<&str> = fields.iter().map(String::as_str).collect();
            let ok = match fields[..] {
                ["root", path] => {
                    cat.roots.push(path.into());
                    Some(())
                }
                ["image", path, size, modified, label, title, sha1, error] => (|| {
                    cat.images.push(Image {
                        path: path.into(),
                        size: size.parse().ok()?,
                        modified: modified.parse().ok()?,
                        label: label.into(),
                        title: title.into(),
                        sha1: unhex(sha1)?,
                        files: Vec::new(),
                        error: (!error.is_empty()).then(|| error.into()),
                    });
                    Some(())
                })(),
                ["file", within, name, kind, size, sha1] => (|| {
                    cat.images.last_mut()?.files.push(File {
                        within: within.into(),
                        name: name.into(),
                        kind: kind.into(),
                        size: size.parse().ok()?,
                        sha1: unhex(sha1)?,
                    });
                    Some(())
                })(),
                _ => None,
            };
            if ok.is_none() {
                return Err(format!("line {} of the catalog is damaged", n + 2));
            }
        }
        Ok(cat)
    }

    /// The catalog brought up to date with its folders: what's new or
    /// changed is read, and what's gone dropped. `each` hears how it's going
    /// and returns whether to go on; stopped, what was read is kept.
    ///
    /// A folder that can't be read, or that had images and now has none, is
    /// most likely on a drive that isn't connected: that's an error, and
    /// nothing is forgotten.
    pub fn update(
        &self,
        mut each: impl FnMut(Progress) -> bool,
    ) -> Result<(Catalog, Changes), String> {
        // They're saved as text, and must be found again by it.
        if let Some(r) = self.roots.iter().find(|r| r.to_str().is_none()) {
            return Err(format!(
                "{} can't be cataloged: its name isn't UTF-8",
                r.display()
            ));
        }
        let mut changes = Changes::default();
        let (mut paths, mut unread) = (Vec::new(), Vec::new());
        for root in &self.roots {
            let mut here = Vec::new();
            anyfile::walk_past(root, &collectable, &mut here, &mut unread)?;
            if here.is_empty() && self.images.iter().any(|i| i.path.starts_with(root)) {
                return Err(format!(
                    "{} has nothing in it now: is its drive connected?",
                    root.display()
                ));
            }
            paths.extend(here);
        }
        changes.skipped = unread.iter().map(|(_, why)| why.clone()).collect();
        // By their paths as they're saved.
        let key = |p: &Path| p.to_string_lossy().into_owned();
        let mut seen = HashSet::new();
        paths.retain(|p| seen.insert(key(p)));

        let old: HashMap<String, &Image> = self.images.iter().map(|i| (key(&i.path), i)).collect();
        let mut images = Vec::with_capacity(paths.len());
        let mut to_read = Vec::new();
        for path in paths {
            let (size, modified) = stamp(&path);
            match old.get(&key(&path)) {
                Some(i) if (i.size, i.modified) == (size, modified) && !i.unread() => {
                    images.push((*i).clone())
                }
                _ => to_read.push((path, size, modified)),
            }
        }
        changes.gone = self
            .images
            .iter()
            .filter(|i| !seen.contains(&key(&i.path)))
            .filter(|i| {
                let kept = unread.iter().any(|(dir, _)| i.path.starts_with(dir));
                if kept {
                    images.push((*i).clone());
                }
                !kept
            })
            .count();

        let total = to_read.len();
        let mut go_on = each(Progress { done: 0, total });
        let (next, stop) = (AtomicUsize::new(0), AtomicBool::new(!go_on));
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            for _ in 0..workers.min(total) {
                let (tx, next, stop, to_read) = (tx.clone(), &next, &stop, &to_read);
                s.spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        let Some((path, size, modified)) = to_read.get(at) else {
                            return;
                        };
                        if tx.send((at, read_image(path, *size, *modified))).is_err() {
                            return;
                        }
                    }
                });
            }
            drop(tx);
            let mut read = vec![false; total];
            for (at, image) in rx {
                read[at] = true;
                changes.read += 1;
                let known = old.get(&key(&image.path)).filter(|i| !i.unread());
                match (&image.error, known) {
                    // Its drive went, perhaps: what's known of it is kept.
                    (Some(why), Some(i)) if image.unread() => {
                        let shown = image.path.display();
                        changes.skipped.push(format!("{shown}: {why}"));
                        images.push((*i).clone());
                    }
                    _ => images.push(image),
                }
                if go_on {
                    go_on = each(Progress {
                        done: changes.read,
                        total,
                    });
                    stop.store(!go_on, Ordering::Relaxed);
                }
            }
            // Stopped: what was known of the rest stays, to be read again.
            for (at, (path, ..)) in to_read.iter().enumerate() {
                if !read[at] {
                    changes.stopped = true;
                    if let Some(i) = old.get(&key(path)) {
                        images.push((*i).clone());
                    }
                }
            }
        });
        images.sort_by(|a, b| a.path.cmp(&b.path));
        let roots = self.roots.clone();
        Ok((Catalog { roots, images }, changes))
    }

    /// The images and files whose names match: part of the name, in either
    /// case, or with `*` and `?` in it the whole of one.
    pub fn find(&self, query: &str) -> Vec<Found> {
        let query = query.to_lowercase();
        let wild = query.contains(['*', '?']);
        let hit = |name: &str| {
            if wild {
                anyfile::wildcard(&query, name)
            } else {
                contains(name, &query)
            }
        };
        let mut found = Vec::new();
        for (n, i) in self.images.iter().enumerate() {
            let name = i.path.file_name().unwrap_or_default().to_string_lossy();
            if hit(&name) || hit(&i.title) {
                found.push(Found {
                    image: n,
                    file: None,
                });
            }
            let files = i.files.iter().enumerate().filter(|(_, f)| hit(&f.name));
            found.extend(files.map(|(k, _)| Found {
                image: n,
                file: Some(k),
            }));
        }
        found
    }

    /// The files there's more than one of, whatever their names: groups of
    /// the same bytes, the most space taken by the extra copies first.
    pub fn same_files(&self) -> Vec<Vec<Found>> {
        let mut by_sum: HashMap<[u8; 20], Vec<Found>> = HashMap::new();
        for (n, i) in self.images.iter().enumerate() {
            for (k, f) in i.files.iter().enumerate() {
                // Empty files are all alike, and so mean nothing.
                if f.size > 0 {
                    by_sum.entry(f.sha1).or_default().push(Found {
                        image: n,
                        file: Some(k),
                    });
                }
            }
        }
        let mut groups: Vec<_> = by_sum.into_values().filter(|g| g.len() > 1).collect();
        let extra = |g: &Vec<Found>| {
            let size = g[0]
                .file
                .map_or(0, |k| self.images[g[0].image].files[k].size);
            size * (g.len() as u64 - 1)
        };
        groups.sort_by_key(|g| (std::cmp::Reverse(extra(g)), g[0].image, g[0].file));
        groups
    }

    /// The images that hold the same files under the same names, whatever
    /// the format: a G64 and a ZIP of the same disk are alike. Groups of
    /// places in [`Catalog::images`], the first by path first.
    pub fn same_images(&self) -> Vec<Vec<usize>> {
        let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let mut first: HashMap<Vec<FileKey>, usize> = HashMap::new();
        for (n, i) in self.images.iter().enumerate() {
            let mut files: Vec<_> = i
                .files
                .iter()
                .map(|f| (f.name.as_str(), f.kind.as_str(), f.sha1))
                .collect();
            // One that's damaged may have held more.
            let damaged = i.error.is_some() || i.files.iter().any(File::unread);
            if damaged || i.files.iter().all(|f| f.size == 0) {
                continue;
            }
            files.sort();
            groups
                .entry(*first.entry(files).or_insert(n))
                .or_default()
                .push(n);
        }
        groups.into_values().filter(|g| g.len() > 1).collect()
    }
}

/// Read an image's contents, or say in it why they can't be.
fn read_image(path: &Path, size: u64, modified: u64) -> Image {
    let mut image = Image {
        path: path.to_path_buf(),
        size,
        modified,
        label: String::new(),
        title: String::new(),
        sha1: [0; 20],
        files: Vec::new(),
        error: None,
    };
    if let Err(e) = read_into(path, &mut image) {
        // The path is in the catalog already.
        let named = format!("{}: ", path.display());
        image.error = Some(e.strip_prefix(&named).unwrap_or(&e).to_string());
    }
    image
}

fn read_into(path: &Path, image: &mut Image) -> Result<(), String> {
    if image.size > BIGGEST {
        return Err(format!(
            "{} MB is too big to be for a C64",
            image.size >> 20
        ));
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e).to_uppercase();
    if let Some(parts) = zipcode_parts(path) {
        let mut all = Vec::new();
        for p in parts {
            all.extend(
                std::fs::read(path.with_file_name(&p))
                    .map_err(|e| format!("part {p} can't be read: {e}"))?,
            );
        }
        image.sha1 = crate::dat::sha1(&all);
        image.label = "Zip-Code set".into();
        return add(image, "", anyfile::load_any(path)?);
    }
    let bytes = std::fs::read(path).map_err(|e| format!("can't be read: {e}"))?;
    image.sha1 = crate::dat::sha1(&bytes);
    image.label = ext;
    if image.label == "PRG" {
        let file = anyfile::lone(&name, bytes);
        image.files.push(entry("", &file));
        return Ok(());
    }
    if crate::zip::is_zip(&bytes) {
        let members = crate::zip::parse_zip(&bytes).map_err(|e| e.to_string())?;
        let inside = |n: &str| opens(n) || n.to_ascii_lowercase().ends_with(".prg");
        let several = members.iter().filter(|m| inside(&m.name)).count() > 1;
        let mut problem = None;
        for m in members.iter().filter(|m| inside(&m.name)) {
            let within = if several { m.name.as_str() } else { "" };
            let added = m.data.clone().and_then(|data| {
                if opens(&m.name) {
                    add(image, within, anyfile::load_bytes(&m.name, &m.name, data)?)
                } else {
                    let file = anyfile::lone(m.file_name(), data);
                    image.files.push(entry(within, &file));
                    Ok(())
                }
            });
            if let Err(e) = added {
                problem.get_or_insert(e);
            }
        }
        return problem.map_or(Ok(()), Err);
    }
    let shown = path.display().to_string();
    add(image, "", anyfile::load_bytes(&shown, &name, bytes)?)
}

/// Add what was loaded to the image's files.
fn add(image: &mut Image, within: &str, loaded: Loaded) -> Result<(), String> {
    match loaded {
        Loaded::Disk(disk) => {
            let title = disk.header().map(|h| h.name).unwrap_or_default();
            if image.title.is_empty() {
                image.title = title.trim_end().to_string();
            }
            let files = disk_files(&disk).map_err(|e| e.to_string())?;
            image.files.extend(files.iter().map(|f| entry(within, f)));
        }
        Loaded::Archive(_, label, files) => {
            if within.is_empty() && image.label != "ZIP" {
                image.label = label.to_string();
            }
            image.files.extend(files.iter().map(|f| entry(within, f)));
        }
    }
    Ok(())
}

/// A listed file for the catalog.
fn entry(within: &str, f: &ListedFile) -> File {
    let data = f.data.as_ref().ok();
    File {
        within: within.to_string(),
        name: f.name.clone(),
        kind: f.kind.to_string(),
        size: data.map_or(0, |d| d.len() as u64),
        sha1: data.map_or([0; 20], |d| crate::dat::sha1(d)),
    }
}

/// An image's size and date, for telling whether it has changed. A Zip-Code
/// set's are its four parts' put together.
fn stamp(path: &Path) -> (u64, u64) {
    let Some(parts) = zipcode_parts(path) else {
        return stamp_one(path);
    };
    parts.iter().fold((0, 0), |(size, date), p| {
        let (s, d) = stamp_one(&path.with_file_name(p));
        (size + s, date.rotate_left(7) ^ d)
    })
}

fn stamp_one(path: &Path) -> (u64, u64) {
    let Ok(m) = std::fs::metadata(path) else {
        return (0, 0);
    };
    let since = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    (m.len(), since.map_or(0, |d| d.as_nanos() as u64))
}

/// Whether `name` contains `query` (lower case already), in either case.
fn contains(name: &str, query: &str) -> bool {
    if name.is_ascii() && query.is_ascii() {
        // No copy of every name in a big collection for each search.
        let (name, query) = (name.as_bytes(), query.as_bytes());
        return query.is_empty()
            || name
                .windows(query.len())
                .any(|w| w.eq_ignore_ascii_case(query));
    }
    name.to_lowercase().contains(query)
}

fn line(out: &mut String, fields: &[&str]) {
    for (n, f) in fields.iter().enumerate() {
        if n > 0 {
            out.push('\t');
        }
        for c in f.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '\t' => out.push_str("\\t"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                c => out.push(c),
            }
        }
    }
    out.push('\n');
}

fn unescape(field: &str) -> String {
    let mut out = String::with_capacity(field.len());
    let mut chars = field.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next() {
                Some('t') => '\t',
                Some('n') => '\n',
                Some('r') => '\r',
                Some(c) => c,
                None => '\\',
            },
            c => c,
        });
    }
    out
}

fn hex(sum: &[u8; 20]) -> String {
    sum.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<[u8; 20]> {
    let mut sum = [0; 20];
    if text.len() != 40 || !text.is_ascii() {
        return None;
    }
    for (n, b) in sum.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[n * 2..n * 2 + 2], 16).ok()?;
    }
    Some(sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, size: u64, sum: u8) -> File {
        File {
            within: String::new(),
            name: name.into(),
            kind: "prg".into(),
            size,
            sha1: [sum; 20],
        }
    }

    fn image(path: &str, title: &str, files: Vec<File>) -> Image {
        Image {
            path: path.into(),
            size: 174_848,
            modified: 1_700_000_000_123_456_789,
            label: "D64".into(),
            title: title.into(),
            sha1: [9; 20],
            files,
            error: None,
        }
    }

    #[test]
    fn a_catalog_is_saved_whole_whatever_the_names() {
        let mut cat = Catalog {
            roots: vec!["/a\tb".into(), "C:\\games\\new".into()],
            images: vec![
                image(
                    "/a/o\\ne.d64",
                    "T\tI\nT\r",
                    vec![file("\\t", 1, 1), file("", 0, 2)],
                ),
                image("/a/é.d64", "", vec![]),
            ],
        };
        cat.images[1].error = Some("cut\nshort".into());
        assert_eq!(Catalog::parse(cat.to_text().as_bytes()).unwrap(), cat);
        for (text, why) in [
            ("", "not a Sector64 catalog"),
            ("10 PRINT", "not a Sector64 catalog"),
            ("sector64-catalog 2\n", "newer"),
            ("sector64-catalog 1\nfile\t\tA\tprg\t1\t00", "line 2"),
        ] {
            let e = Catalog::parse(text.as_bytes()).unwrap_err();
            assert!(e.contains(why), "{text:?}: {e}");
        }
    }

    #[test]
    fn names_are_found_in_files_disks_and_images() {
        let cat = Catalog {
            roots: vec![],
            images: vec![
                image(
                    "/elite.d64",
                    "X",
                    vec![file("ELITE", 5, 1), file("DATA", 5, 2)],
                ),
                image("/b.d64", "ELITE DISK", vec![file("LITE", 5, 3)]),
            ],
        };
        let found = |q: &str| -> Vec<(usize, Option<usize>)> {
            cat.find(q).iter().map(|f| (f.image, f.file)).collect()
        };
        assert_eq!(found("Elite"), [(0, None), (0, Some(0)), (1, None)]);
        assert_eq!(found("?lite"), [(0, Some(0))]);
        assert_eq!(found("*lite"), [(0, Some(0)), (1, Some(0))]);
        assert_eq!(found("nope"), []);
    }

    #[test]
    fn duplicates_are_by_contents() {
        let same = |names: [&str; 2]| vec![file(names[0], 100, 1), file(names[1], 9, 2)];
        let cat = Catalog {
            roots: vec![],
            images: vec![
                image("/a.d64", "A", same(["ONE", "TWO"])),
                image("/b.d64", "B", {
                    let mut f = same(["ONE", "TWO"]);
                    f.reverse();
                    f
                }),
                image("/c.d64", "C", same(["UNO", "TWO"])),
                image("/d.d64", "D", vec![file("", 0, 7)]),
                image("/e.d64", "E", vec![file("", 0, 7)]),
            ],
        };
        assert_eq!(cat.same_images(), [[0, 1]]);
        let groups = cat.same_files();
        let names: Vec<Vec<&str>> = groups
            .iter()
            .map(|g| {
                g.iter()
                    .map(|f| cat.images[f.image].files[f.file.unwrap()].name.as_str())
                    .collect()
            })
            .collect();
        assert_eq!(names, [["ONE", "ONE", "UNO"], ["TWO", "TWO", "TWO"]]);
    }
}
