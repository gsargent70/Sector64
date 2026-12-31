//! Reading any supported disk image or archive as a flat list of files,
//! each with its name, type and decoded bytes.

use std::path::Path;

use crate::container::{parse_lbr, parse_lnx, parse_p00, parse_t64, ImportFile};
use crate::disk::Disk;
use crate::error::Result;

/// One file in a listing.
#[derive(Debug, Clone)]
pub struct ListedFile {
    pub name: String,
    /// The type's mnemonic (`prg`, `seq`, …), or empty when the format
    /// doesn't record one (LHA and Wraptor).
    pub kind: &'static str,
    /// The decoded bytes, or why they couldn't be read.
    pub data: Result<Vec<u8>>,
    /// For a compressed member, its packed size and the method's name.
    pub packed: Option<(usize, String)>,
    /// A REL file's record length, where the format keeps it (a disk, an
    /// LNX, an R00); 0 otherwise.
    pub record_len: u8,
}

/// An archive's kind and contents.
#[derive(Debug, Clone)]
pub struct Archive {
    /// What it is, for display (e.g. `T64 tape archive`).
    pub label: &'static str,
    pub files: Vec<ListedFile>,
}

/// The files on a disk, in directory order. Files in CMD subdirectories
/// follow their subdirectory's entry, named by their paths (`DIR/NAME`);
/// the subdirectory itself isn't a file, so it isn't listed.
pub fn disk_files(disk: &Disk) -> Result<Vec<ListedFile>> {
    Ok(disk
        .tree()?
        .into_iter()
        .filter(|t| !disk.is_subdirectory(&t.entry))
        .map(|t| ListedFile {
            // A GEOS VLIR file whole, as a CVT.
            data: disk.read_whole(&t.entry),
            kind: t.entry.file_type.mnemonic(),
            name: t.path,
            packed: None,
            record_len: match t.entry.file_type {
                crate::FileType::Rel => t.entry.rel_record_len,
                _ => 0,
            },
        })
        .collect())
}

/// The host file name a listed file is extracted to: its name made safe
/// ([`host_safe`]), plus `.cvt` when it comes out as a GEOS CVT (a VLIR
/// file read whole), so other tools know what it is.
pub fn host_name(name: &str, data: &[u8]) -> String {
    let base = host_safe(name);
    if crate::vlir::is_cvt(data) && !base.to_ascii_lowercase().ends_with(".cvt") {
        format!("{base}.cvt")
    } else {
        base
    }
}

/// `name` with every character but letters, digits, space, `.`, `-` and
/// `_` made `_`, trimmed; `file` if nothing is left. A name of dots alone,
/// which can mean a folder (`..`), becomes that many `_`.
pub fn host_safe(name: &str) -> String {
    let n: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " .-_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let n = n.trim();
    if n.is_empty() {
        "file".into()
    } else if n.bytes().all(|b| b == b'.') {
        "_".repeat(n.len())
    } else {
        n.to_string()
    }
}

/// The `n`th name to try for a file called `name`: itself, then with ` (2)`,
/// ` (3)`... after it, or before an extension that says what it is (`.d64`,
/// `.prg`, `.cvt`), so it still opens as that.
pub fn numbered(name: &str, n: usize) -> String {
    if n < 2 {
        return name.to_string();
    }
    let known = matches!(ext_of(name).as_str(), "cvt" | "txt")
        || opens(name)
        || !member_kind(name).is_empty();
    match name.rsplit_once('.') {
        Some((stem, ext)) if known && !stem.is_empty() => format!("{stem} ({n}).{ext}"),
        _ => format!("{name} ({n})"),
    }
}

/// Read an archive, choosing the format by the file extension (any case, no
/// dot). Returns `None` when the extension isn't one of an archive's.
pub fn read_archive(ext: &str, bytes: &[u8]) -> Option<Result<Archive>> {
    let ext = ext.to_ascii_lowercase();
    let (label, files) = match ext.as_str() {
        "arc" | "sda" => ("ARC/SDA archive", arc_files(bytes)),
        "lha" | "lzh" | "sfx" => ("LHA/SFX archive", lha_files(bytes)),
        "lbr" => ("LBR library", parse_lbr(bytes).map(stored)),
        "t64" => ("T64 tape archive", parse_t64(bytes).map(stored)),
        "lnx" => ("Lynx archive", parse_lnx(bytes).map(stored)),
        "wr3" => ("Wraptor-3 archive", wr3_files(bytes)),
        e if is_p00(e) => ("PC64 container", parse_p00(bytes).map(|f| stored(vec![f]))),
        "sid" => ("SID music file", sid_file(bytes)),
        "zip" => ("ZIP archive", zip_files(bytes)),
        "tap" => ("TAP tape image", tap_files(bytes)),
        "crt" => ("CRT cartridge image", crt_files(bytes)),
        _ => return None,
    };
    Some(files.map(|files| Archive { label, files }))
}

/// The file names of a Zip-Code set's four parts (`1!NAME` to `4!NAME`), if
/// `path` names one of them.
pub fn zipcode_parts(path: &Path) -> Option<[String; 4]> {
    let file = path.file_name()?.to_str()?;
    let rest = match file.as_bytes() {
        [b'1'..=b'4', b'!', _, ..] => &file[2..],
        _ => return None,
    };
    Some([1, 2, 3, 4].map(|n| format!("{n}!{rest}")))
}

/// `p00`-style extensions: the type's letter and two digits.
fn is_p00(ext: &str) -> bool {
    matches!(
        ext.as_bytes(),
        [b'p' | b's' | b'u' | b'r' | b'd', b'0'..=b'9', b'0'..=b'9']
    )
}

/// The extensions of the disk images Sector64 reads.
const DISK_EXTS: [&str; 13] = [
    "d64", "d71", "d81", "g64", "nib", "nbz", "d2m", "d80", "d82", "x64", "d1m", "d4m", "dhd",
];

/// A file name's extension, lower case ("" for none).
fn ext_of(name: &str) -> String {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match file.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Whether a file of this name is a disk image Sector64 reads (by its
/// extension), as opposed to an archive or a single file.
pub fn is_disk_image(name: &str) -> bool {
    DISK_EXTS.contains(&ext_of(name).as_str())
}

/// Whether Sector64 opens a file of this name: a disk image, or an archive
/// [`read_archive`] reads.
pub fn opens(name: &str) -> bool {
    let ext = ext_of(name);
    DISK_EXTS.contains(&ext.as_str()) || read_archive(&ext, &[]).is_some()
}

/// A ZIP member's badge: a CBM type for a file named like one, the format
/// for a disk image or archive, else none.
fn member_kind(name: &str) -> &'static str {
    const KNOWN: [&str; 32] = [
        "d1m", "d4m", "dhd",
        "prg", "seq", "usr", "del", "rel", "d64", "d71", "d81", "g64", "d2m", "d80", "d82", "x64",
        "t64", "lnx", "lbr", "arc", "sda", "lha", "lzh", "sfx", "wr3", "p00", "sid", "tap", "zip",
        "crt", "nib", "nbz",
    ];
    let ext = ext_of(name);
    KNOWN.iter().find(|k| **k == ext).copied().unwrap_or("")
}

/// The programs on a tape in the KERNAL's own format, and a last row
/// saying so when much of it is in another (a turbo loader's).
fn tap_files(bytes: &[u8]) -> Result<Vec<ListedFile>> {
    let tap = crate::tap::parse_tap(bytes)?;
    let found = crate::tapdecode::tape_files(&tap);
    let mut files: Vec<ListedFile> = found
        .files
        .into_iter()
        .map(|f| ListedFile {
            name: f.name,
            kind: if f.kind == 4 { "seq" } else { "prg" },
            data: f.data.map_err(crate::Error::BadMember),
            packed: None,
            record_len: 0,
        })
        .collect();
    // A few thousand stray pulses are just the gaps between blocks.
    if found.other_pulses > 5000 {
        files.push(ListedFile {
            name: "(the rest of the tape)".into(),
            kind: "",
            data: Err(crate::Error::BadMember(
                "it isn't in the C64's own tape format: most commercial tapes load the \
                 rest with a faster loader of their own, which can't be read as files"
                    .into(),
            )),
            packed: None,
            record_len: 0,
        });
    }
    Ok(files)
}

/// A cartridge: a first row for the whole image (its CRT preview shows the
/// hardware, mode and banks), then each chip's bytes, named by type, bank
/// and addresses (`ROM BANK 03 8000-9FFF`). A damaged packet ends the list
/// with a row saying why.
fn crt_files(bytes: &[u8]) -> Result<Vec<ListedFile>> {
    let crt = crate::crt::parse_crt(bytes)?;
    let mut files = vec![ListedFile {
        name: if crt.name.is_empty() {
            "CARTRIDGE".into()
        } else {
            crt.name.clone()
        },
        kind: "crt",
        data: Ok(bytes.to_vec()),
        packed: None,
        record_len: 0,
    }];
    for c in &crt.chips {
        let end = usize::from(c.load) + c.data.len().max(1) - 1;
        files.push(ListedFile {
            name: format!(
                "{} BANK {:02} {:04X}-{:04X}",
                c.kind_name().to_uppercase(),
                c.bank,
                c.load,
                end
            ),
            kind: match c.kind {
                0 => "rom",
                1 => "ram",
                2 => "flash",
                3 => "eeprom",
                _ => "chip",
            },
            data: Ok(c.data.clone()),
            packed: None,
            record_len: 0,
        });
    }
    for n in crt.notes {
        files.push(ListedFile {
            name: "(damaged)".into(),
            kind: "",
            data: Err(crate::Error::BadMember(n)),
            packed: None,
            record_len: 0,
        });
    }
    Ok(files)
}

/// A ZIP's files, folders left out.
fn zip_files(bytes: &[u8]) -> Result<Vec<ListedFile>> {
    Ok(crate::zip::parse_zip(bytes)?
        .into_iter()
        .map(|m| ListedFile {
            kind: member_kind(&m.name),
            data: m.data.map_err(crate::Error::BadMember),
            name: m.name,
            packed: None,
            record_len: 0,
        })
        .collect())
}

/// The one disk image or archive in a ZIP (its name and bytes), when there
/// is exactly one: then it's what opening the ZIP should show.
pub fn zip_inner(bytes: &[u8]) -> Option<(String, Vec<u8>)> {
    let only = crate::zip::only_member(bytes, opens)?;
    Some((only.name, only.data.ok()?))
}

/// A SID file as a listing of one: the tune, named by its title, with the
/// whole file (header included) as its bytes.
fn sid_file(bytes: &[u8]) -> Result<Vec<ListedFile>> {
    let info = crate::sid::parse_sid(bytes)?;
    let name = if info.title.is_empty() {
        "SID TUNE".to_string()
    } else {
        info.title
    };
    Ok(vec![ListedFile {
        name,
        kind: "sid",
        data: Ok(bytes.to_vec()),
        packed: None,
        record_len: 0,
    }])
}

fn stored(files: Vec<ImportFile>) -> Vec<ListedFile> {
    files
        .into_iter()
        .map(|f| ListedFile {
            name: f.name,
            kind: f.file_type.mnemonic(),
            data: Ok(f.data),
            packed: None,
            record_len: f.record_len,
        })
        .collect()
}

fn arc_files(bytes: &[u8]) -> Result<Vec<ListedFile>> {
    // A self-dissolving archive is a BASIC program, loading at $0801.
    let entries = if bytes.starts_with(&[0x01, 0x08]) {
        crate::parse_sda(bytes)?
    } else {
        crate::parse_arc(bytes)?
    };
    Ok(entries
        .into_iter()
        .map(|e| ListedFile {
            kind: e.file_type.mnemonic(),
            data: e.decode(),
            packed: Some((e.packed.len(), e.method.label().to_string())),
            record_len: 0,
            name: e.name,
        })
        .collect())
}

fn lha_files(bytes: &[u8]) -> Result<Vec<ListedFile>> {
    Ok(crate::parse_lha(bytes)?
        .into_iter()
        .map(|e| ListedFile {
            kind: "",
            data: e.decode_checked(),
            packed: Some((e.compressed_size as usize, e.method_str().to_string())),
            record_len: 0,
            name: e.name,
        })
        .collect())
}

fn wr3_files(bytes: &[u8]) -> Result<Vec<ListedFile>> {
    // Members share one sliding window, so the whole archive is decoded.
    Ok(crate::decompress_wr3(bytes)?
        .into_iter()
        .map(|f| ListedFile {
            name: f.name,
            kind: "",
            data: Ok(f.content),
            packed: None,
            record_len: 0,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{write_p00, write_t64, FileType};

    #[test]
    fn reads_disks_and_archives_alike() {
        let data = vec![0x01, 0x08, 0xAA];
        let mut disk = Disk::format("D", "D1");
        disk.write_file("ONE", FileType::Prg, &data).unwrap();
        let file = ImportFile {
            name: "ONE".into(),
            file_type: FileType::Prg,
            data: data.clone(),
            record_len: 0,
        };
        let t64 = read_archive("T64", &write_t64(std::slice::from_ref(&file)));
        let p00 = read_archive("p00", &write_p00(&file));
        let lists = [
            disk_files(&disk).unwrap(),
            t64.unwrap().unwrap().files,
            p00.unwrap().unwrap().files,
        ];
        for files in lists {
            assert_eq!(files.len(), 1);
            assert_eq!((files[0].name.as_str(), files[0].kind), ("ONE", "prg"));
            assert_eq!(files[0].data.as_ref().unwrap(), &data);
        }
    }

    #[test]
    fn unknown_extensions_are_not_archives() {
        for ext in ["", "txt", "p0", "p0x", "x00", "p000"] {
            assert!(read_archive(ext, b"").is_none(), "{ext}");
        }
        assert!(read_archive("t64", b"junk").unwrap().is_err());
    }

    #[test]
    fn zipcode_part_names() {
        let parts = zipcode_parts(Path::new("some/dir/3!GAME")).unwrap();
        assert_eq!(parts, ["1!GAME", "2!GAME", "3!GAME", "4!GAME"]);
        for name in ["5!GAME", "1!", "GAME", "1GAME"] {
            assert!(zipcode_parts(Path::new(name)).is_none(), "{name}");
        }
    }
}

#[cfg(test)]
mod zip_tests {
    use super::*;

    #[test]
    fn names_that_open_and_zip_badges() {
        assert!(opens("games/Elite.D64") && opens("x.lha") && opens("tune.sid") && opens("y.zip"));
        assert!(!opens("readme.txt") && !opens("d64") && !opens("prog.prg"));
        assert_eq!(numbered("GAME.D64", 2), "GAME (2).D64");
        assert_eq!(numbered("a.prg", 3), "a (3).prg");
        assert_eq!(numbered("Font.cvt", 2), "Font (2).cvt");
        assert_eq!(numbered("GAME V1.2", 2), "GAME V1.2 (2)");
        assert_eq!(numbered(".d64", 2), ".d64 (2)");
        assert_eq!(numbered("x", 1), "x");
        assert_eq!(member_kind("A/B.PRG"), "prg");
        assert_eq!(member_kind("disk.d81"), "d81");
        assert_eq!(member_kind("notes.txt"), "");
    }
}
