//! Format conversion in one step: a disk or an archive's files, written out
//! as a new D64, D71, D81, D80 or D82 disk, a T64, LNX or LBR archive, or a
//! TAP tape.
//!
//! Disk to disk keeps each entry exactly (its name bytes, type, lock flag,
//! and separators) through [`Disk::copy_file_from`], REL files included,
//! with side sectors built for the new disk. A GEOS disk becomes a GEOS
//! disk (on a 1541, 1571 or 1581), so its GEOS files and the files on its
//! border come along. Into an archive, a GEOS file goes as its CVT, and a
//! REL file into an LNX, which keeps its record length. Everything else
//! goes file by file. Files that can't go across (GEOS files onto a disk
//! that isn't GEOS; REL files into a T64 or LBR; a full disk; an unreadable
//! member) are listed with the reason rather than stopping the conversion.

use crate::cmddir::FlatNames;
use crate::container::{t64_refusal, write_lbr, write_lnx, write_t64, ImportFile};
use crate::directory::FileType;
use crate::disk::Disk;
use crate::error::{Error, Result};
use crate::g64;
use crate::geometry::Geometry;
use crate::listing::ListedFile;
use crate::tapwrite::{self, write_tap};

/// What to convert to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    D64,
    /// The tracks as a 1541 writes them. A 1541 disk is written whole, block
    /// for block with its read errors; anything else becomes a D64 first.
    G64,
    D71,
    D81,
    D80,
    D82,
    T64,
    Lnx,
    Lbr,
    /// The programs as a C64 saves them to tape ([`crate::tapwrite`]).
    Tap,
}

impl Target {
    /// Every target, disks first.
    pub const ALL: [Target; 10] = [
        Target::D64,
        Target::G64,
        Target::D71,
        Target::D81,
        Target::D80,
        Target::D82,
        Target::T64,
        Target::Lnx,
        Target::Lbr,
        Target::Tap,
    ];

    /// The target a file extension names (any case, no dot).
    pub fn from_ext(ext: &str) -> Option<Target> {
        Target::ALL
            .into_iter()
            .find(|t| t.ext().eq_ignore_ascii_case(ext))
    }

    /// The file extension, lower case and without the dot.
    pub fn ext(self) -> &'static str {
        match self {
            Target::D64 => "d64",
            Target::G64 => "g64",
            Target::D71 => "d71",
            Target::D81 => "d81",
            Target::D80 => "d80",
            Target::D82 => "d82",
            Target::T64 => "t64",
            Target::Lnx => "lnx",
            Target::Lbr => "lbr",
            Target::Tap => "tap",
        }
    }

    /// A disk image rather than an archive.
    pub fn is_disk(self) -> bool {
        matches!(
            self,
            Target::D64
                | Target::G64
                | Target::D71
                | Target::D81
                | Target::D80
                | Target::D82
        )
    }

    pub(crate) fn blank(self, name: &str, id: &str) -> Disk {
        match self {
            Target::D71 => Disk::format_d71(name, id),
            Target::D81 => Disk::format_d81(name, id),
            Target::D80 => Disk::format_d80(name, id),
            Target::D82 => Disk::format_d82(name, id),
            _ => Disk::format(name, id),
        }
    }

    fn pack(self, files: &[ImportFile]) -> Vec<u8> {
        match self {
            Target::Lnx => write_lnx(files),
            Target::Lbr => write_lbr(files),
            Target::Tap => write_tap(files),
            _ => write_t64(files),
        }
    }
}

/// A finished conversion.
#[derive(Clone)]
pub struct Converted {
    /// The new image or archive.
    pub bytes: Vec<u8>,
    /// The new disk, for a disk target.
    pub disk: Option<Disk>,
    /// The names of the files that went across.
    pub copied: Vec<String>,
    /// The files left behind, with why.
    pub skipped: Vec<(String, String)>,
    /// Things worth knowing that aren't failures, by entry: separators an
    /// archive leaves out, and types a T64 can't keep (it records every
    /// file as PRG, as VICE reads it).
    pub notes: Vec<(String, String)>,
}

impl Converted {
    fn from_disk(disk: Disk, copied: Vec<String>, skipped: Vec<(String, String)>) -> Converted {
        Converted {
            bytes: disk.as_bytes().to_vec(),
            disk: Some(disk),
            copied,
            skipped,
            notes: Vec::new(),
        }
    }

    /// A conversion to a D64, as the G64 of it.
    fn into_g64(mut self) -> Result<Converted> {
        if let Some(disk) = &self.disk {
            self.bytes = g64::from_disk(disk)?;
        }
        Ok(self)
    }

    fn from_archive(
        to: Target,
        mut files: Vec<ImportFile>,
        mut skipped: Vec<(String, String)>,
        mut notes: Vec<(String, String)>,
    ) -> Converted {
        let refusal: Option<fn(&ImportFile) -> Option<&'static str>> = match to {
            Target::Tap => Some(tapwrite::refusal),
            Target::T64 => Some(t64_refusal),
            _ => None,
        };
        if let Some(refusal) = refusal {
            files.retain(|f| match refusal(f) {
                Some(why) => {
                    skipped.push((f.name.clone(), why.to_string()));
                    false
                }
                None => true,
            });
        }
        if to == Target::T64 {
            notes.extend(
                files
                    .iter()
                    .filter(|f| f.file_type != FileType::Prg)
                    .map(|f| {
                        let was = f.file_type.mnemonic().to_uppercase();
                        let how = format!("stored as PRG, not {was}: a T64 holds only PRG files");
                        (f.name.clone(), how)
                    }),
            );
        }
        Converted {
            bytes: to.pack(&files),
            disk: None,
            copied: files.into_iter().map(|f| f.name).collect(),
            skipped,
            notes,
        }
    }
}

/// Convert a disk. A disk target gets the source's name and ID. The files
/// in CMD subdirectories come along named by their paths (`DIR/NAME`); see
/// [`convert_disk_with`].
pub fn convert_disk(src: &Disk, to: Target) -> Result<Converted> {
    convert_disk_with(src, to, FlatNames::Path)
}

/// [`convert_disk`], with the files in CMD subdirectories named as `names`
/// says (none of the targets has subdirectories).
pub fn convert_disk_with(src: &Disk, to: Target, names: FlatNames) -> Result<Converted> {
    if to == Target::G64 {
        if let Some(format) = src.raw_format() {
            // Only its sectors are here; its copy protection would be lost.
            return Err(Error::CannotWriteG64(format));
        }
        if !matches!(src.geometry(), Geometry::Cbm1541 { .. }) {
            return convert_disk_with(src, Target::D64, names)?.into_g64();
        }
        // Block for block, so nothing is left out, whatever the directory
        // says. A copy-protected disk may not have one that reads.
        let copied = src
            .top_directory()
            .map(|d| d.into_iter().map(|e| e.name).collect())
            .unwrap_or_default();
        return Converted::from_disk(src.clone(), copied, Vec::new()).into_g64();
    }
    let entries = src.top_directory()?;
    let (mut copied, mut skipped) = (Vec::new(), Vec::new());
    if to.is_disk() {
        let header = src.header()?;
        let mut disk = to.blank(&header.name, &header.id);
        // A GEOS disk stays one, so its GEOS files come along, with its
        // border block where the source keeps its own (a 1581 keeps it on
        // the directory track). GEOS doesn't use an 8050 or 8250.
        if src.is_geos() && matches!(to, Target::D64 | Target::D71 | Target::D81) {
            let on_dir_track = match src.geos_border() {
                Some((t, _)) => t == src.dir_track(),
                None => to == Target::D81,
            };
            disk.make_geos(on_dir_track)?;
        }
        for e in &entries {
            if src.is_subdirectory(e) {
                let c = disk.copy_subdirectory_from(src, e, names)?;
                copied.extend(c.copied);
                skipped.extend(c.skipped);
                continue;
            }
            match disk.copy_file_from(src, e) {
                Ok(()) => copied.push(e.name.clone()),
                Err(err) => skipped.push((e.name.clone(), err.to_string())),
            }
        }
        for e in src.border_files() {
            let name = format!("{} (on the GEOS border)", e.name);
            match disk.copy_to_border(src, &e) {
                Ok(()) => copied.push(name),
                Err(err) => skipped.push((name, err.to_string())),
            }
        }
        return Ok(Converted::from_disk(disk, copied, skipped));
    }
    let (mut files, mut notes) = (Vec::new(), Vec::new());
    for e in &entries {
        if src.is_placeholder(e) {
            notes.push((e.name.clone(), "a separator line, left out".to_string()));
            continue;
        }
        if src.is_subdirectory(e) {
            let (members, left) = src.subdirectory_members(e, names);
            skipped.extend(left);
            for f in members {
                if f.file_type == FileType::Rel && to != Target::Lnx {
                    let why = "a REL file goes into an LNX only, which keeps its record length";
                    skipped.push((f.name, why.to_string()));
                } else {
                    files.push(f);
                }
            }
            continue;
        }
        let why = if to == Target::Tap && src.is_geos_file(e) {
            Some("a GEOS file can't be loaded from tape".to_string())
        } else if e.file_type == FileType::Rel && to != Target::Lnx {
            Some("a REL file goes into an LNX only, which keeps its record length".to_string())
        } else {
            None
        };
        if let Some(why) = why {
            skipped.push((e.name.clone(), why));
            continue;
        }
        if src.is_geos_file(e) {
            let how = "stored as its CVT, which keeps its icon, description and records";
            notes.push((e.name.clone(), how.to_string()));
        }
        match src.archive_member(e) {
            Ok(f) => files.push(f),
            Err(err) => skipped.push((e.name.clone(), err.to_string())),
        }
    }
    Ok(Converted::from_archive(to, files, skipped, notes))
}

/// Convert an archive's (or any listing's) files. A disk target is named
/// `title` (cut to 16 characters) with ID `01`. Files whose format records
/// no type (LHA, Wraptor) become PRG files. A REL file comes along where its
/// record length is known (from an LNX or R00), onto a disk or into an LNX.
pub fn convert_files(title: &str, files: &[ListedFile], to: Target) -> Converted {
    if to == Target::G64 {
        let d64 = convert_files(title, files, Target::D64);
        // A fresh D64 always has the blocks a G64 is made from.
        return d64.clone().into_g64().unwrap_or(d64);
    }
    let mut skipped = Vec::new();
    let mut members = Vec::new();
    for f in files {
        let file_type = match f.kind {
            "seq" => FileType::Seq,
            "usr" => FileType::Usr,
            "del" => FileType::Del,
            "rel" => {
                let why = if f.record_len == 0 {
                    "a REL file whose record length isn't known"
                } else if !to.is_disk() && to != Target::Lnx {
                    "a REL file goes into an LNX only, which keeps its record length"
                } else {
                    ""
                };
                if !why.is_empty() {
                    skipped.push((f.name.clone(), why.into()));
                    continue;
                }
                FileType::Rel
            }
            _ => FileType::Prg,
        };
        match &f.data {
            Ok(data) => members.push(ImportFile {
                name: f.name.clone(),
                file_type,
                data: data.clone(),
                record_len: if file_type == FileType::Rel {
                    f.record_len
                } else {
                    0
                },
            }),
            Err(e) => skipped.push((f.name.clone(), e.to_string())),
        }
    }
    if !to.is_disk() {
        return Converted::from_archive(to, members, skipped, Vec::new());
    }
    let name: String = title.chars().take(16).collect();
    let mut disk = to.blank(&name, "01");
    let mut copied = Vec::new();
    for f in members {
        let written = if f.file_type == FileType::Rel {
            disk.write_rel(&f.name, f.record_len, &f.data)
        } else {
            disk.write_file(&f.name, f.file_type, &f.data)
        };
        match written {
            Ok(()) => copied.push(f.name),
            Err(e) => skipped.push((f.name, e.to_string())),
        }
    }
    Converted::from_disk(disk, copied, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::parse_t64;
    use crate::listing::disk_files;
    use crate::SEPARATOR;

    fn source() -> Disk {
        let mut d = Disk::format("SOURCE", "S1");
        d.write_file("GAME", FileType::Prg, &[1, 8, 1, 2, 3])
            .unwrap();
        d.write_file("NOTES", FileType::Seq, b"hello").unwrap();
        d.add_separator(SEPARATOR, Some(0)).unwrap();
        d.set_locked(0, true).unwrap();
        d
    }

    #[test]
    fn d64_to_d81_keeps_names_types_locks_and_separators() {
        let c = convert_disk(&source(), Target::D81).unwrap();
        let d = c.disk.unwrap();
        assert_eq!(d.track_count(), 80);
        let h = d.header().unwrap();
        assert_eq!((h.name.as_str(), h.id.as_str()), ("SOURCE", "S1"));
        let dir = d.directory().unwrap();
        let shown: Vec<_> = dir.iter().map(|e| (e.name.as_str(), e.file_type)).collect();
        assert_eq!(
            shown,
            [
                ("GAME", FileType::Prg),
                ("----------------", FileType::Del),
                ("NOTES", FileType::Seq)
            ]
        );
        assert!(dir[0].locked);
        assert_eq!(d.read_entry(&dir[2]).unwrap(), b"hello");
        assert!(c.skipped.is_empty());
        assert!(d.validate().unwrap().is_clean());
        assert_eq!(Disk::load(c.bytes).unwrap().directory().unwrap().len(), 3);
    }

    #[test]
    fn a_rel_file_converts_onto_a_disk_and_into_an_lnx() {
        let mut src = source();
        let records: Vec<u8> = (0..30 * 200).map(|i| i as u8).collect();
        src.write_rel("DATA", 30, &records).unwrap();
        let c = convert_disk(&src, Target::D81).unwrap();
        assert!(c.skipped.is_empty());
        let d = c.disk.unwrap();
        let e = d.find_entry("DATA").unwrap().unwrap();
        assert_eq!(d.read_rel(&e).unwrap().records.concat(), records);
        assert!(d.repair_plan().choices.is_empty());

        // An LNX keeps its record length; it reads back as it went in.
        let c = convert_disk(&src, Target::Lnx).unwrap();
        assert!(c.skipped.is_empty(), "{:?}", c.skipped);
        let back = crate::container::parse_lnx(&c.bytes).unwrap();
        let rel = back.iter().find(|f| f.name == "DATA").unwrap();
        assert_eq!((rel.file_type, rel.record_len), (FileType::Rel, 30));
        assert_eq!(rel.data, records);
        // The files after it are where they should be.
        assert_eq!(back.last().unwrap().name, "DATA");
        assert_eq!(back[0].data, [1, 8, 1, 2, 3]);

        // A T64 or LBR can't say it.
        for to in [Target::T64, Target::Lbr] {
            let c = convert_disk(&src, to).unwrap();
            assert_eq!(c.skipped.len(), 1, "{to:?}");
            assert!(c.skipped[0].1.contains("into an LNX only"), "{to:?}");
        }
    }

    #[test]
    fn a_geos_file_goes_into_an_archive_as_its_cvt() {
        let mut src = Disk::format("GEOS SRC", "G1");
        src.make_geos(false).unwrap();
        src.write_cvt(&seq_cvt("DOC", &[7; 700])).unwrap();
        for to in [Target::Lnx, Target::Lbr, Target::T64] {
            let c = convert_disk(&src, to).unwrap();
            assert!(c.skipped.is_empty(), "{to:?}");
            assert!(c.notes.iter().any(|n| n.1.contains("CVT")), "{to:?}");
            let files = match to {
                Target::Lnx => crate::container::parse_lnx(&c.bytes).unwrap(),
                Target::Lbr => crate::container::parse_lbr(&c.bytes).unwrap(),
                _ => parse_t64(&c.bytes).unwrap(),
            };
            let cvt = &files[0].data;
            assert!(crate::vlir::is_cvt(cvt), "{to:?}");
            // And back onto a GEOS disk, whole.
            let mut back = Disk::format("BACK", "B1");
            back.make_geos(false).unwrap();
            back.write_cvt(cvt).unwrap();
            let e = back.find_entry("DOC").unwrap().unwrap();
            assert_eq!(back.read_entry(&e).unwrap(), vec![7; 700]);
            assert_eq!(back.geos_cvt(&e).unwrap()[30..], cvt[30..]);
        }
    }

    #[test]
    fn a_disk_to_t64_notes_the_separator_and_the_seq_file() {
        let c = convert_disk(&source(), Target::T64).unwrap();
        assert_eq!(c.copied, ["GAME", "NOTES"]);
        assert!(c.skipped.is_empty());
        let back = parse_t64(&c.bytes).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[1].data, b"hello");
        let notes: Vec<_> = c.notes.iter().map(|n| n.1.as_str()).collect();
        assert_eq!(
            notes,
            [
                "a separator line, left out",
                "stored as PRG, not SEQ: a T64 holds only PRG files"
            ]
        );
        let lnx = convert_disk(&source(), Target::Lnx).unwrap();
        assert_eq!(lnx.notes.len(), 1, "LNX keeps types: {:?}", lnx.notes);
    }

    #[test]
    fn an_archive_to_a_disk_types_each_file_and_names_the_disk() {
        let files = disk_files(&source()).unwrap();
        let c = convert_files("MY ARCHIVE", &files, Target::D64);
        let d = c.disk.unwrap();
        assert_eq!(d.header().unwrap().name, "MY ARCHIVE");
        let dir = d.directory().unwrap();
        let types: Vec<_> = dir.iter().map(|e| e.file_type).collect();
        // The separator came through as an empty DEL listing: a plain file.
        assert_eq!(types, [FileType::Prg, FileType::Del, FileType::Seq]);
        assert_eq!(d.read_entry(&dir[0]).unwrap(), [1, 8, 1, 2, 3]);
    }

    #[test]
    fn what_does_not_fit_is_listed_not_fatal() {
        let big = ListedFile {
            name: "BIG".into(),
            kind: "prg",
            data: Ok(vec![0; 200_000]),
            packed: None,
            record_len: 0,
        };
        let small = ListedFile {
            name: "SMALL".into(),
            kind: "",
            data: Ok(vec![1]),
            packed: None,
            record_len: 0,
        };
        let rel = ListedFile {
            name: "DATA".into(),
            kind: "rel",
            data: Ok(vec![1]),
            packed: None,
            record_len: 0,
        };
        let c = convert_files("X", &[big, small, rel], Target::D64);
        assert_eq!(c.copied, ["SMALL"]);
        let why: Vec<_> = c.skipped.iter().map(|s| s.0.as_str()).collect();
        assert_eq!(why, ["DATA", "BIG"]);
    }

    /// An LNX's REL member (EDIT-19) converts onto a disk with side sectors
    /// for its record length, and into another LNX, but not a T64.
    #[test]
    fn a_rel_member_of_an_lnx_converts_too() {
        let records: Vec<u8> = (0..25 * 90).map(|i| (i % 253) as u8).collect();
        let rel = ImportFile {
            name: "SCORES".into(),
            file_type: FileType::Rel,
            data: records.clone(),
            record_len: 25,
        };
        let lnx = crate::write_lnx(&[rel]);
        let files = crate::listing::read_archive("lnx", &lnx)
            .unwrap()
            .unwrap()
            .files;
        assert_eq!(files[0].record_len, 25);
        for to in [
            Target::D64,
            Target::D71,
            Target::D81,
            Target::D80,
            Target::D82,
        ] {
            let c = convert_files("FROM LNX", &files, to);
            assert_eq!(c.copied, ["SCORES"], "{to:?}");
            let d = c.disk.unwrap();
            let e = d.find_entry("SCORES").unwrap().unwrap();
            assert_eq!((e.file_type, e.rel_record_len), (FileType::Rel, 25));
            assert_eq!(d.read_rel(&e).unwrap().records.concat(), records);
            assert!(d.repair_plan().choices.is_empty(), "{to:?}");
        }
        let c = convert_files("X", &files, Target::Lnx);
        let back = crate::container::parse_lnx(&c.bytes).unwrap();
        assert_eq!((back[0].record_len, &back[0].data), (25, &records));
        let c = convert_files("X", &files, Target::T64);
        assert!(c.copied.is_empty());
        assert!(c.skipped[0].1.contains("into an LNX only"));
    }

    #[test]
    fn targets_come_from_extensions() {
        assert_eq!(Target::from_ext("D81"), Some(Target::D81));
        assert_eq!(Target::from_ext("lnx"), Some(Target::Lnx));
        assert_eq!(Target::from_ext("g64"), Some(Target::G64));
        assert_eq!(Target::from_ext("nib"), None);
    }

    #[test]
    fn a_g64_is_the_whole_disk_or_a_d64_of_the_files() {
        // A 1541 disk goes block for block, a file the directory lost too.
        let mut src = source();
        src.write_file("GONE", FileType::Prg, &[7; 600]).unwrap();
        src.scratch("GONE").unwrap();
        let c = convert_disk(&src, Target::G64).unwrap();
        assert!(c.bytes.starts_with(b"GCR-1541"));
        assert_eq!((c.copied.len(), c.skipped.len()), (3, 0));
        let read = Disk::load(c.bytes.clone()).unwrap();
        assert!(read.as_bytes() == src.as_bytes());
        // What comes from a G64 has lost what made it one.
        let e = convert_disk(&read, Target::G64).err().unwrap();
        assert!(e.to_string().contains("G64"), "{e}");
        assert!(convert_disk(&read, Target::D64).is_ok());

        // A D81's files, and an archive's, go onto a D64 first.
        let big = convert_disk(&source(), Target::D81).unwrap().disk.unwrap();
        let c = convert_disk(&big, Target::G64).unwrap();
        let names = |d: &Disk| -> Vec<String> {
            d.directory().unwrap().into_iter().map(|e| e.name).collect()
        };
        assert_eq!(names(&Disk::load(c.bytes).unwrap()), names(&source()));
        let c = convert_files("TAPE", &disk_files(&source()).unwrap(), Target::G64);
        let d = Disk::load(c.bytes).unwrap();
        assert_eq!(d.header().unwrap().name, "TAPE");
    }

    /// A sequential GEOS file as a CVT: its entry, the signature, an info
    /// block, then the data.
    fn seq_cvt(name: &str, data: &[u8]) -> Vec<u8> {
        let mut cvt = vec![0u8; 2 * 254];
        cvt[0] = 0x83; // USR, closed
        cvt[3..19].copy_from_slice(&crate::petscii::encode_field(name, 16));
        cvt[19] = 0; // info block pointer, filled in on the disk
        cvt[22] = 6; // GEOS type: application data
        cvt[0x1E..0x3A].copy_from_slice(b"SEQ formatted GEOS file V1.0");
        cvt[254..254 + 4].copy_from_slice(&[0x03, 0x15, 0xBF, 0xAA]);
        cvt.extend_from_slice(data);
        cvt
    }

    #[test]
    fn a_geos_disk_converts_to_a_geos_disk_border_and_all() {
        let mut src = Disk::format("GEOS SRC", "G1");
        src.make_geos(false).unwrap();
        src.write_file("PLAIN", FileType::Prg, &[1, 8, 0]).unwrap();
        src.write_cvt(&seq_cvt("DOC", &[7; 700])).unwrap();
        let mut donor = Disk::format("DONOR", "D1");
        donor.make_geos(false).unwrap();
        donor.write_cvt(&seq_cvt("OLD", &[9; 300])).unwrap();
        let old = donor.find_entry("OLD").unwrap().unwrap();
        src.copy_to_border(&donor, &old).unwrap();
        assert_eq!(src.border_files().len(), 1);
        assert!(
            src.find_entry("OLD").unwrap().is_none(),
            "on the border only"
        );
        let doc = src.find_entry("DOC").unwrap().unwrap();
        assert!(src.is_geos_file(&doc));

        for to in [Target::D64, Target::D71, Target::D81] {
            let c = convert_disk(&src, to).unwrap();
            assert!(c.skipped.is_empty(), "{to:?}: {:?}", c.skipped);
            let d = c.disk.unwrap();
            assert!(d.is_geos(), "{to:?}");
            let e = d.find_entry("DOC").unwrap().unwrap();
            assert!(d.is_geos_file(&e));
            assert_eq!(d.read_entry(&e).unwrap(), vec![7; 700]);
            let info = d.block(e.side_track, e.side_sector).unwrap();
            assert_eq!(info[2..6], [0x03, 0x15, 0xBF, 0xAA]);
            let border = d.border_files();
            assert_eq!(border.len(), 1);
            assert_eq!(border[0].name, "OLD");
            assert_eq!(d.read_entry(&border[0]).unwrap(), vec![9; 300]);
            // The border block where the source keeps its own: off the
            // directory track.
            assert_ne!(d.geos_border().unwrap().0, d.dir_track());
            assert!(d.validate().unwrap().is_clean());
        }
        // GEOS doesn't use an 8050: the disk isn't GEOS, so the GEOS files
        // stay behind, with the reason.
        let c = convert_disk(&src, Target::D80).unwrap();
        assert!(!c.disk.as_ref().unwrap().is_geos());
        assert_eq!(c.copied, ["PLAIN"]);
        assert_eq!(c.skipped.len(), 2, "{:?}", c.skipped);
    }
}
