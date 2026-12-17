//! Making a disk from host files (EDIT-20): from a folder, or from a
//! **manifest**, a text file that says what goes on the disk, in what order,
//! under what names, for build scripts and pipelines.
//!
//! A manifest is one item a line; `#` starts a comment, and a word with
//! spaces goes in double quotes:
//!
//! ```text
//! # The disk: its name and ID, and "geos" to make it a GEOS disk.
//! disk "MY GAME" 01
//! # A host file (relative to the manifest), named and typed from its file
//! # name, as Add Files does: game.prg is GAME, a PRG.
//! file game.prg
//! # Or as a name, a type (prg, seq, usr, del, or text: host text made a
//! # SEQ in PETSCII), and locked.
//! file "intro screen.bin" as INTRO prg locked
//! file readme.txt as "READ ME" text
//! # A separator line, and a boot menu (put first on the disk).
//! separator
//! menu
//! ```
//!
//! The disk's kind comes from the image's name (`.d64`, `.d81`, ...). A
//! build is all or nothing: the first file that can't go on stops it, with
//! the manifest line it came from.

use crate::container::ImportFile;
use crate::convert::Target;
use crate::directory::FileType;
use crate::disk::Disk;
use crate::petscii;

/// A host file on its way onto a disk: its Commodore name, type and data,
/// and how it's written.
#[derive(Debug, Clone, PartialEq)]
pub struct HostFile {
    pub file: ImportFile,
    pub kind: HostKind,
}

/// How a [`HostFile`] is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKind {
    /// One chain of blocks.
    Plain,
    /// A REL file with this record length (from a `.R00`).
    Rel(u8),
    /// A GEOS file, its data a whole CVT.
    Geos,
}

impl HostFile {
    fn plain(file: ImportFile) -> HostFile {
        HostFile {
            file,
            kind: HostKind::Plain,
        }
    }

    /// Put it on `disk`.
    pub fn write(&self, disk: &mut Disk) -> crate::Result<()> {
        let f = &self.file;
        match self.kind {
            HostKind::Plain => disk.write_file(&f.name, f.file_type, &f.data),
            HostKind::Rel(len) => disk.write_rel(&f.name, len, &f.data),
            HostKind::Geos => disk.write_cvt(&f.data),
        }
    }
}

/// The Commodore name a host file gets: its name without the extension,
/// in capitals, cut to 16 characters.
pub fn cbm_name(file_name: &str) -> String {
    let stem = match file_name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => file_name,
    };
    stem.to_uppercase().chars().take(16).collect()
}

/// What a host file becomes on a disk: its Commodore name, type and data.
///
/// - `.prg`, `.seq`, `.usr`, `.del` (any case) set the type, and the name is
///   the rest of the file name.
/// - `.txt` is host text, converted to PETSCII as a SEQ.
/// - PC64 files (`.P00`, `.S00`, `.U00`, `.D00`) keep the name in their
///   header, and the type is the extension's letter. An `.R00` is a REL
///   file, its record length in the header.
/// - A `.cvt` is a GEOS file, named inside it.
/// - Anything else gets `fallback`, and keeps its whole file name, so a file
///   extracted as `GAME V1.2` comes back with its dot.
///
/// A bare `.rel` is refused: it doesn't say its record length.
pub fn host_file(file_name: &str, bytes: Vec<u8>, fallback: FileType) -> Result<HostFile, String> {
    let ext = match file_name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    };
    let named = |file_type, data| ImportFile {
        name: cbm_name(file_name),
        file_type,
        data,
        record_len: 0,
    };
    let pc64 = match ext.as_bytes() {
        [t @ (b'p' | b's' | b'u' | b'r' | b'd'), b'0'..=b'9', b'0'..=b'9'] => Some(*t),
        _ => None,
    };
    let file = match (ext.as_str(), pc64) {
        ("prg", _) => named(FileType::Prg, bytes),
        ("txt", _) => named(
            FileType::Seq,
            petscii::text_to_petscii(&String::from_utf8_lossy(&bytes)),
        ),
        ("seq", _) => named(FileType::Seq, bytes),
        ("usr", _) => named(FileType::Usr, bytes),
        ("del", _) => named(FileType::Del, bytes),
        ("rel", _) => {
            return Err("a REL file needs its record length: add it as a PC64 .R00 file".into())
        }
        ("cvt", _) => {
            if !crate::vlir::is_cvt(&bytes) {
                return Err("not a GEOS CVT file: its signature is missing".into());
            }
            return Ok(HostFile {
                file: ImportFile {
                    name: petscii::field_to_string(&bytes[3..19]),
                    file_type: FileType::Usr,
                    data: bytes,
                    record_len: 0,
                },
                kind: HostKind::Geos,
            });
        }
        (_, Some(t)) => {
            let mut f = crate::parse_p00(&bytes)
                .map_err(|_| "not a PC64 file: its C64File header is missing".to_string())?;
            if f.name.is_empty() {
                f.name = cbm_name(file_name);
            }
            if t == b'r' {
                let len = crate::p00_record_length(&bytes)
                    .ok_or("its PC64 header gives no record length")?;
                f.file_type = FileType::Rel;
                f.record_len = len;
                return Ok(HostFile {
                    file: f,
                    kind: HostKind::Rel(len),
                });
            }
            f.file_type = match t {
                b's' => FileType::Seq,
                b'u' => FileType::Usr,
                b'd' => FileType::Del,
                _ => FileType::Prg,
            };
            f
        }
        _ => ImportFile {
            name: file_name.to_uppercase().chars().take(16).collect(),
            file_type: fallback,
            data: bytes,
            record_len: 0,
        },
    };
    Ok(HostFile::plain(file))
}

/// A parsed manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// The disk's name and ID.
    pub name: String,
    pub id: String,
    /// Whether to make it a GEOS disk (for `.cvt` files).
    pub geos: bool,
    pub items: Vec<Item>,
}

/// One line of a manifest, with its line number (from 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub line: usize,
    pub what: What,
}

/// What a manifest line puts on the disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// A host file, by its path (relative to the manifest).
    File {
        path: String,
        /// `as NAME`; otherwise the name comes from the file.
        name: Option<String>,
        /// A type word (`prg`, `seq`, `usr`, `del`, `text`); otherwise the
        /// type comes from the file.
        kind: Option<String>,
        locked: bool,
    },
    Separator,
    /// A boot menu, put first on the disk once everything else is on.
    Menu,
}

/// Split a line into words, a quoted one keeping its spaces.
fn words(line: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        match chars.peek() {
            None | Some('#') => return Ok(out),
            Some('"') => {
                chars.next();
                let mut w = String::new();
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some(c) => w.push(c),
                        None => return Err("a quote isn't closed".into()),
                    }
                }
                out.push(w);
            }
            Some(_) => {
                let mut w = String::new();
                while let Some(&c) = chars.peek() {
                    if c.is_whitespace() {
                        break;
                    }
                    w.push(c);
                    chars.next();
                }
                out.push(w);
            }
        }
    }
}

const TYPES: [&str; 5] = ["prg", "seq", "usr", "del", "text"];

/// Read a manifest. A disk without a `disk` line is named `default_name`,
/// with ID `01`. Errors name the line.
pub fn parse_manifest(text: &str, default_name: &str) -> Result<Manifest, String> {
    let mut m = Manifest {
        name: default_name.chars().take(16).collect(),
        id: "01".into(),
        geos: false,
        items: Vec::new(),
    };
    let mut seen_disk = false;
    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        let at = |why: &str| format!("line {n}: {why}");
        let w = words(line).map_err(|e| at(&e))?;
        let Some(first) = w.first() else { continue };
        let what = match first.to_ascii_lowercase().as_str() {
            "disk" => {
                if seen_disk || !m.items.is_empty() {
                    return Err(at("the disk line comes once, before the files"));
                }
                seen_disk = true;
                let (Some(name), Some(id)) = (w.get(1), w.get(2)) else {
                    return Err(at("disk takes a name and an ID: disk \"NAME\" 01"));
                };
                m.name = name.chars().take(16).collect();
                m.id = id.chars().take(2).collect();
                for extra in &w[3..] {
                    match extra.to_ascii_lowercase().as_str() {
                        "geos" => m.geos = true,
                        other => {
                            return Err(at(&format!("unknown word \"{other}\" on the disk line")))
                        }
                    }
                }
                continue;
            }
            "file" => {
                let Some(path) = w.get(1) else {
                    return Err(at("file takes a host file's path"));
                };
                let (mut name, mut kind, mut locked) = (None, None, false);
                let mut rest = w[2..].iter();
                while let Some(word) = rest.next() {
                    let lower = word.to_ascii_lowercase();
                    match lower.as_str() {
                        "as" => match rest.next() {
                            Some(n) => name = Some(n.clone()),
                            None => return Err(at("as takes a name")),
                        },
                        "locked" => locked = true,
                        t if TYPES.contains(&t) => kind = Some(lower),
                        other => {
                            return Err(at(&format!(
                                "unknown word \"{other}\" (a name goes after as, in quotes if it has spaces)"
                            )))
                        }
                    }
                }
                What::File {
                    path: path.clone(),
                    name,
                    kind,
                    locked,
                }
            }
            "separator" if w.len() == 1 => What::Separator,
            "menu" if w.len() == 1 => What::Menu,
            other => {
                return Err(at(&format!(
                    "unknown item \"{other}\" (use disk, file, separator or menu)"
                )))
            }
        };
        m.items.push(Item { line: n, what });
    }
    Ok(m)
}

/// A manifest for a folder's files: each in name order (`host_names`),
/// named and typed from its file name. Names starting with a dot are left
/// out.
pub fn folder_manifest(folder_name: &str, host_names: &[String]) -> Manifest {
    let mut names: Vec<&String> = host_names.iter().filter(|n| !n.starts_with('.')).collect();
    names.sort_by_key(|n| n.to_lowercase());
    let geos = names
        .iter()
        .any(|n| n.to_ascii_lowercase().ends_with(".cvt"));
    Manifest {
        name: folder_name.to_uppercase().chars().take(16).collect(),
        id: "01".into(),
        geos,
        items: names
            .into_iter()
            .enumerate()
            .map(|(i, n)| Item {
                line: i + 1,
                what: What::File {
                    path: n.clone(),
                    name: None,
                    kind: None,
                    locked: false,
                },
            })
            .collect(),
    }
}

/// A built disk and what went on it, in order.
#[derive(Clone)]
pub struct Built {
    pub disk: Disk,
    pub files: Vec<String>,
}

/// Make the disk a manifest describes, as a `to` disk, reading each file
/// with `read` (given the path as the manifest has it). Stops at the first
/// file that can't go on, saying which line and why; `where_` names the
/// manifest in messages.
pub fn build(
    m: &Manifest,
    to: Target,
    where_: &str,
    mut read: impl FnMut(&str) -> std::io::Result<Vec<u8>>,
) -> Result<Built, String> {
    if !to.is_disk() || to == Target::G64 {
        return Err("a build makes a disk: .d64, .d71, .d81, .d80 or .d82".into());
    }
    let mut disk = to.blank(&m.name, &m.id);
    if m.geos {
        if !matches!(to, Target::D64 | Target::D71 | Target::D81) {
            return Err("GEOS uses a D64, D71 or D81 disk".into());
        }
        disk.make_geos(to == Target::D81)
            .map_err(|e| format!("can't make it a GEOS disk: {e}"))?;
    }
    let mut files = Vec::new();
    let mut menu = None;
    for item in &m.items {
        let at = |why: String| format!("{where_} line {}: {why}", item.line);
        match &item.what {
            What::Separator => {
                let last = disk
                    .directory()
                    .map(|d| d.len().checked_sub(1))
                    .unwrap_or(None);
                disk.add_separator(crate::diredit::SEPARATOR, last)
                    .map_err(|e| at(e.to_string()))?;
            }
            What::Menu => menu = Some(item.line),
            What::File {
                path,
                name,
                kind,
                locked,
            } => {
                let bytes = read(path).map_err(|e| at(format!("{path}: {e}")))?;
                let file_name = path.rsplit(['/', '\\']).next().unwrap_or(path);
                let mut f = match kind.as_deref() {
                    None => host_file(file_name, bytes, FileType::Prg)
                        .map_err(|e| at(format!("{path}: {e}")))?,
                    Some(t) => {
                        let (file_type, data) = match t {
                            "text" => (
                                FileType::Seq,
                                petscii::text_to_petscii(&String::from_utf8_lossy(&bytes)),
                            ),
                            "seq" => (FileType::Seq, bytes),
                            "usr" => (FileType::Usr, bytes),
                            "del" => (FileType::Del, bytes),
                            _ => (FileType::Prg, bytes),
                        };
                        HostFile::plain(ImportFile {
                            name: cbm_name(file_name),
                            file_type,
                            data,
                            record_len: 0,
                        })
                    }
                };
                if let Some(n) = name {
                    if f.kind == HostKind::Geos {
                        return Err(at(format!("{path}: a GEOS file keeps the name inside it")));
                    }
                    f.file.name = n.chars().take(16).collect();
                }
                let cbm = f.file.name.clone();
                if disk.find_entry(&cbm).ok().flatten().is_some() {
                    return Err(at(format!("\"{cbm}\" is already on the disk")));
                }
                f.write(&mut disk)
                    .map_err(|e| at(format!("\"{cbm}\": {e}")))?;
                if *locked {
                    let i = disk.directory().map(|d| d.len() - 1).unwrap_or(0);
                    disk.set_locked(i, true).map_err(|e| at(e.to_string()))?;
                }
                files.push(cbm);
            }
        }
    }
    if let Some(line) = menu {
        disk.add_boot_menu("MENU")
            .map_err(|e| format!("{where_} line {line}: boot menu: {e}"))?;
        files.insert(0, "MENU".into());
    }
    Ok(Built { disk, files })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fs<'a>(
        files: &'a [(&'a str, &'a [u8])],
    ) -> impl FnMut(&str) -> std::io::Result<Vec<u8>> + 'a {
        move |p| {
            files
                .iter()
                .find(|(n, _)| *n == p)
                .map(|(_, d)| d.to_vec())
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no such file"))
        }
    }

    #[test]
    fn a_manifest_builds_the_disk_it_says() {
        let text = "# a test\n\
                    disk \"MY GAME\" g1\n\
                    file game.prg\n\
                    file \"intro screen.bin\" as INTRO prg locked\n\
                    separator   # a line\n\
                    file readme.txt as \"READ ME\" text\n\
                    file data.bin as LEVELS usr\n\
                    menu\n";
        let m = parse_manifest(text, "X").unwrap();
        assert_eq!((m.name.as_str(), m.id.as_str()), ("MY GAME", "g1"));
        assert_eq!(m.items.len(), 6);
        let host: [(&str, &[u8]); 4] = [
            ("game.prg", b"\x01\x08game"),
            ("intro screen.bin", b"\x00\xc0intro"),
            ("readme.txt", b"Hello\n"),
            ("data.bin", b"levels"),
        ];
        let b = build(&m, Target::D64, "build.txt", fs(&host)).unwrap();
        assert_eq!(b.files, ["MENU", "GAME", "INTRO", "READ ME", "LEVELS"]);
        let d = &b.disk;
        let h = d.header().unwrap();
        assert_eq!((h.name.as_str(), h.id.as_str()), ("MY GAME", "G1"));
        let dir = d.directory().unwrap();
        let names: Vec<&str> = dir.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names[0], "MENU");
        assert_eq!(&names[1..3], ["GAME", "INTRO"]);
        assert!(d.is_placeholder(&dir[3]));
        assert_eq!(&names[4..], ["READ ME", "LEVELS"]);
        assert!(dir[2].locked);
        assert_eq!(dir[4].file_type, FileType::Seq);
        assert_eq!(
            d.read_entry(&dir[4]).unwrap(),
            petscii::text_to_petscii("Hello\n")
        );
        assert_eq!(dir[5].file_type, FileType::Usr);
        assert_eq!(d.read_entry(&dir[1]).unwrap(), b"\x01\x08game");
        assert!(d.validate().unwrap().is_clean());
    }

    #[test]
    fn mistakes_name_their_line() {
        for (text, want) in [
            ("file", "line 1: file takes"),
            ("disk X", "line 1: disk takes"),
            ("file a.prg\ndisk X 01", "line 2: the disk line"),
            ("\nfile a.prg sideways", "line 2: unknown word \"sideways\""),
            ("bogus", "line 1: unknown item"),
            ("file \"a.prg", "line 1: a quote"),
            ("file a.prg as", "line 1: as takes"),
        ] {
            let e = parse_manifest(text, "X").unwrap_err();
            assert!(e.starts_with(want), "{text:?}: {e}");
        }
        // A missing file, a clash and a full disk stop the build at their line.
        let m = parse_manifest("file a.prg\nfile b.prg", "X").unwrap();
        let host: [(&str, &[u8]); 1] = [("a.prg", b"\x01\x08")];
        let e = build(&m, Target::D64, "m.txt", fs(&host)).err().unwrap();
        assert!(e.starts_with("m.txt line 2: b.prg:"), "{e}");
        let m = parse_manifest("file a.prg\nfile x.bin as A", "X").unwrap();
        let host: [(&str, &[u8]); 2] = [("a.prg", b"\x01\x08"), ("x.bin", b"x")];
        let e = build(&m, Target::D64, "m.txt", fs(&host)).err().unwrap();
        assert!(e.contains("line 2: \"A\" is already on the disk"), "{e}");
        let big = vec![0u8; 200_000];
        let host: [(&str, &[u8]); 1] = [("big.prg", &big)];
        let m = parse_manifest("file big.prg", "X").unwrap();
        let e = build(&m, Target::D64, "m.txt", fs(&host)).err().unwrap();
        assert!(e.contains("line 1"), "{e}");
    }

    #[test]
    fn a_folder_goes_on_in_name_order_typed_by_extension() {
        let names: Vec<String> = ["b.seq", ".hidden", "A.prg", "notes.txt", "c.p00"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let m = folder_manifest("my stuff", &names);
        assert_eq!(m.name, "MY STUFF");
        let paths: Vec<&str> = m
            .items
            .iter()
            .map(|i| match &i.what {
                What::File { path, .. } => path.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(paths, ["A.prg", "b.seq", "c.p00", "notes.txt"]);
        let p00 = crate::write_p00(&ImportFile {
            name: "FROM PC64".into(),
            file_type: FileType::Prg,
            data: b"\x01\x08pc".to_vec(),
            record_len: 0,
        });
        let host: [(&str, &[u8]); 4] = [
            ("A.prg", b"\x01\x08a"),
            ("b.seq", b"seq"),
            ("c.p00", &p00),
            ("notes.txt", b"hi"),
        ];
        let b = build(&m, Target::D81, "folder", fs(&host)).unwrap();
        assert_eq!(b.files, ["A", "B", "FROM PC64", "NOTES"]);
        let dir = b.disk.directory().unwrap();
        let types: Vec<FileType> = dir.iter().map(|e| e.file_type).collect();
        assert_eq!(
            types,
            [FileType::Prg, FileType::Seq, FileType::Prg, FileType::Seq]
        );
    }

    #[test]
    fn host_files_are_typed_by_extension() {
        let f = host_file("GAME V1.2", vec![1], FileType::Usr).unwrap();
        assert_eq!(
            (f.file.name.as_str(), f.file.file_type),
            ("GAME V1.2", FileType::Usr)
        );
        let f = host_file("tune.seq", vec![1], FileType::Prg).unwrap();
        assert_eq!(
            (f.file.name.as_str(), f.file.file_type),
            ("TUNE", FileType::Seq)
        );
        assert!(host_file("x.rel", vec![1], FileType::Prg).is_err());
        assert!(host_file("x.cvt", vec![1], FileType::Prg).is_err());
        assert_eq!(cbm_name(".profile"), ".PROFILE");
    }
}
