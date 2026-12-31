//! `s64write` — create and edit D64 images from the shell.
//!
//! ```text
//! s64write format    <image> <disk name> <id> [d64|d64-40|speeddos|dolphindos|d71|d81|d80|d82]
//! s64write add       <image> <cbm name> <host file> [prg|seq|usr|text]
//! s64write delete    <image> <entry>
//! s64write rename    <image> <entry> <new name>
//! s64write name      <image> <disk name> <id>
//! s64write lock      <image> <entry>
//! s64write unlock    <image> <entry>
//! s64write move      <image> <entry> <position|last>
//! s64write separator <image> [<after entry>]
//! s64write menu      <image> [<name>]
//! s64write type      <image> <entry> <prg|seq|usr|del>
//! s64write address   <image> <entry> <$hex|decimal>
//! s64write deleted   <image>
//! s64write undelete  <image> <scratched> [prg|seq|usr]
//! s64write import    <image> <archive.t64|.lnx|.lbr|.p00|.r00|.cvt>
//! s64write unzip     <out.d64> <zipcode base>
//! s64write build     <image> <folder|manifest> [--force]
//! ```
//!
//! `add` stores the host file's raw bytes (for a PRG, that includes its two-byte
//! load address). Edits are written back to the same image file. An `<entry>`
//! is a file's name (the first with it, any case) or `#N`, the Nth entry in
//! directory order: separators share a name, so `#N` picks one.

#[macro_use]
mod common;

use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use sector64::bam::DosFormat;
use sector64::{Disk, FileType};

const ABOUT: &str = "create and edit disk images";
const USAGE: &str = "usage:\n  \
    s64write format    <image> <disk name> <id> [d64|d64-40|speeddos|dolphindos|d71|d81|d80|d82]\n  \
    s64write add       <image> <cbm name> <host file> [prg|seq|usr|text]\n  \
    s64write delete    <image> <entry>\n  \
    s64write rename    <image> <entry> <new name>\n  \
    s64write name      <image> <disk name> <id>\n  \
    s64write lock      <image> <entry>\n  \
    s64write unlock    <image> <entry>\n  \
    s64write move      <image> <entry> <position|last>\n  \
    s64write separator <image> [<after entry>]\n  \
    s64write menu      <image> [<name>]\n  \
    s64write type      <image> <entry> <prg|seq|usr|del>\n  \
    s64write address   <image> <entry> <$hex|decimal>\n  \
    s64write deleted   <image>\n  \
    s64write undelete  <image> <scratched> [prg|seq|usr]\n  \
    s64write import    <image> <archive.t64|.lnx|.lbr|.p00|.r00|.cvt>\n  \
    s64write unzip     <out.d64> <zipcode base>   (reads 1!base..4!base)\n  \
    s64write build     <image> <folder|manifest> [--force]\n\
    An <entry> is a file's name or #N, the Nth entry in directory order.\n\
    With --partition=N before the command, <image> is partition N of a CMD\n\
    image (D1M, D2M, D4M or DHD).";

fn main() -> ExitCode {
    common::help_and_version("s64write", ABOUT, USAGE);
    let mut args: Vec<OsString> = std::env::args_os().skip(1).collect();
    // `--partition=N`, before the command.
    if let Some(r) = args
        .first()
        .and_then(|a| a.to_str())
        .and_then(common::partition_option)
    {
        if let Err(e) = r {
            eprintln!("s64write: {e}");
            return ExitCode::from(2);
        }
        args.remove(0);
    }
    let strs: Vec<String> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();

    let result = match strs.first().map(String::as_str) {
        Some("format") if strs.len() == 4 || strs.len() == 5 => cmd_format(
            &strs[1],
            &strs[2],
            &strs[3],
            strs.get(4).map(String::as_str),
        ),
        Some("add") if strs.len() == 4 || strs.len() == 5 => cmd_add(
            &strs[1],
            &strs[2],
            &strs[3],
            strs.get(4).map(String::as_str),
        ),
        Some("delete") if strs.len() == 3 => cmd_delete(&strs[1], &strs[2]),
        Some("rename") if strs.len() == 4 => cmd_rename(&strs[1], &strs[2], &strs[3]),
        Some("name") if strs.len() == 4 => cmd_name(&strs[1], &strs[2], &strs[3]),
        Some(c @ ("lock" | "unlock")) if strs.len() == 3 => {
            cmd_lock(&strs[1], &strs[2], c == "lock")
        }
        Some("move") if strs.len() == 4 => cmd_move(&strs[1], &strs[2], &strs[3]),
        Some("separator") if strs.len() == 2 || strs.len() == 3 => {
            cmd_separator(&strs[1], strs.get(2).map(String::as_str))
        }
        Some("type") if strs.len() == 4 => cmd_type(&strs[1], &strs[2], &strs[3]),
        Some("address") if strs.len() == 4 => cmd_address(&strs[1], &strs[2], &strs[3]),
        Some("menu") if strs.len() == 2 || strs.len() == 3 => {
            cmd_menu(&strs[1], strs.get(2).map_or("MENU", String::as_str))
        }
        Some("deleted") if strs.len() == 2 => cmd_deleted(&strs[1]),
        Some("undelete") if strs.len() == 3 || strs.len() == 4 => {
            cmd_undelete(&strs[1], &strs[2], strs.get(3).map(String::as_str))
        }
        Some("import") if strs.len() == 3 => cmd_import(&strs[1], &strs[2]),
        Some("unzip") if strs.len() == 3 => cmd_unzip(&strs[1], &strs[2]),
        Some("build") if strs.len() == 3 || (strs.len() == 4 && strs[3] == "--force") => {
            cmd_build(&strs[1], &strs[2], strs.len() == 4)
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };

    match result {
        Ok(msg) => {
            outln!("{msg}");
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("s64write: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn parse_type(s: Option<&str>) -> Result<FileType, String> {
    match s.map(str::to_ascii_lowercase).as_deref() {
        None | Some("prg") => Ok(FileType::Prg),
        Some("seq") => Ok(FileType::Seq),
        Some("usr") => Ok(FileType::Usr),
        Some(other) => Err(format!(
            "unknown file type '{other}' (use prg, seq, or usr)"
        )),
    }
}

fn load(image: &str) -> Result<Disk, String> {
    let bytes = std::fs::read(image).map_err(|e| format!("cannot read {image}: {e}"))?;
    let disk = Disk::load(bytes).map_err(|e| format!("{image}: {e}"))?;
    common::chosen_partition(disk, image)
}

fn save(image: &str, disk: &Disk) -> Result<(), String> {
    // It loads as its decoded sectors, so writing it back would lose the
    // raw tracks, copy protection and all.
    if let Some(format) = disk.raw_format() {
        return Err(format!(
            "{image}: a {format} can't be edited; make a D64 of it first \
             (s64conv <image> <output.d64>)"
        ));
    }
    sector64::savefile::save(image.as_ref(), disk.as_bytes())
        .map_err(|e| format!("cannot write {image}: {e}"))
}

fn cmd_format(image: &str, name: &str, id: &str, kind: Option<&str>) -> Result<String, String> {
    if Path::new(image).exists() {
        return Err(format!("{image} already exists; refusing to overwrite"));
    }
    let disk = match kind.map(str::to_ascii_lowercase).as_deref() {
        None | Some("d64") => Disk::format(name, id),
        // 40 tracks: stock (36-40 outside the BAM), or the BAM where
        // SpeedDOS or DolphinDOS keeps them (FMT-26).
        Some("d64-40") => Disk::format_40(name, id, DosFormat::Cbm),
        Some("speeddos") => Disk::format_40(name, id, DosFormat::Speed),
        Some("dolphindos") => Disk::format_40(name, id, DosFormat::Dolphin),
        Some("d71") => Disk::format_d71(name, id),
        Some("d81") => Disk::format_d81(name, id),
        Some("d80") => Disk::format_d80(name, id),
        Some("d82") => Disk::format_d82(name, id),
        Some(other) => {
            return Err(format!(
                "unknown disk kind '{other}' (use d64, d64-40, speeddos, dolphindos, d71, d81, d80 or d82)"
            ))
        }
    };
    save(image, &disk)?;
    Ok(format!(
        "formatted {image}: \"{name}\" {id}, {} blocks free",
        disk.blocks_free().unwrap_or(0)
    ))
}

fn cmd_add(image: &str, name: &str, host: &str, ty: Option<&str>) -> Result<String, String> {
    // `text`: a host text file, converted to PETSCII and stored as a SEQ.
    let text = ty.is_some_and(|t| t.eq_ignore_ascii_case("text"));
    let file_type = if text { FileType::Seq } else { parse_type(ty)? };
    let mut data = std::fs::read(host).map_err(|e| format!("cannot read {host}: {e}"))?;
    if text {
        data = sector64::petscii::text_to_petscii(&String::from_utf8_lossy(&data));
    }
    let mut disk = load(image)?;
    disk.write_file(name, file_type, &data)
        .map_err(|e| format!("writing \"{name}\": {e}"))?;
    save(image, &disk)?;
    Ok(format!(
        "added \"{name}\" ({} bytes, {}), {} blocks free",
        data.len(),
        file_type.mnemonic(),
        disk.blocks_free().unwrap_or(0)
    ))
}

/// The directory index an `<entry>` argument names: `#N` (1-based) or the
/// first entry with that name, in any case.
fn entry_index(disk: &Disk, entry: &str) -> Result<usize, String> {
    let dir = disk.directory().map_err(|e| e.to_string())?;
    if let Some(n) = entry
        .strip_prefix('#')
        .and_then(|n| n.parse::<usize>().ok())
    {
        return match n {
            1.. if n <= dir.len() => Ok(n - 1),
            _ => Err(format!(
                "there's no entry #{n}: the directory has {}",
                dir.len()
            )),
        };
    }
    let want = entry.to_ascii_uppercase();
    dir.iter()
        .position(|e| e.name.to_ascii_uppercase() == want)
        .ok_or_else(|| format!("no file named \"{entry}\""))
}

/// The name an entry's messages use.
fn entry_name(disk: &Disk, index: usize) -> String {
    disk.directory()
        .ok()
        .and_then(|d| d.get(index).map(|e| e.name.clone()))
        .unwrap_or_default()
}

fn cmd_delete(image: &str, entry: &str) -> Result<String, String> {
    let mut disk = load(image)?;
    let i = entry_index(&disk, entry)?;
    let name = entry_name(&disk, i);
    let freed = disk
        .scratch_entry(i)
        .map_err(|e| format!("deleting \"{name}\": {e}"))?;
    save(image, &disk)?;
    Ok(format!(
        "deleted \"{name}\", freed {freed} blocks, {} blocks free",
        disk.blocks_free().unwrap_or(0)
    ))
}

/// A PC64 container extension is a type letter followed by two digits
/// (`.p00`, `.s07`, …); map the letter to a CBM file type.
fn p00_file_type(lower: &str) -> Option<FileType> {
    let ext = lower.rsplit('.').next()?;
    let b = ext.as_bytes();
    if b.len() != 3 || !b[1].is_ascii_digit() || !b[2].is_ascii_digit() {
        return None;
    }
    match b[0] {
        b'p' => Some(FileType::Prg),
        b's' => Some(FileType::Seq),
        b'u' => Some(FileType::Usr),
        b'r' => Some(FileType::Rel),
        b'd' => Some(FileType::Del),
        _ => None,
    }
}

fn cmd_import(image: &str, archive: &str) -> Result<String, String> {
    let bytes = std::fs::read(archive).map_err(|e| format!("cannot read {archive}: {e}"))?;
    let lower = archive.to_ascii_lowercase();
    // One GEOS file, whole, or one REL file with its record length.
    let special = if lower.ends_with(".cvt") {
        Some(None)
    } else if p00_file_type(&lower) == Some(FileType::Rel) {
        let len = sector64::p00_record_length(&bytes)
            .ok_or_else(|| format!("{archive}: its PC64 header gives no record length"))?;
        Some(Some(len))
    } else {
        None
    };
    if let Some(rel) = special {
        let mut disk = load(image)?;
        let name = match rel {
            None => {
                let name = sector64::cvt::parse_cvt(&bytes)
                    .map_err(|_| format!("{archive}: not a GEOS CVT file"))?
                    .name;
                disk.write_cvt(&bytes)
                    .map_err(|e| format!("importing \"{name}\": {e}"))?;
                name
            }
            Some(len) => {
                let f = sector64::parse_p00(&bytes).map_err(|e| format!("{archive}: {e}"))?;
                disk.write_rel(&f.name, len, &f.data)
                    .map_err(|e| format!("importing \"{}\": {e}", f.name))?;
                f.name
            }
        };
        save(image, &disk)?;
        return Ok(format!(
            "imported \"{name}\" from {archive}, {} blocks free",
            disk.blocks_free().unwrap_or(0)
        ));
    }
    let files = if lower.ends_with(".t64") {
        sector64::parse_t64(&bytes).map_err(|e| format!("{archive}: {e}"))?
    } else if lower.ends_with(".lnx") {
        sector64::parse_lnx(&bytes).map_err(|e| format!("{archive}: {e}"))?
    } else if lower.ends_with(".lbr") {
        sector64::parse_lbr(&bytes).map_err(|e| format!("{archive}: {e}"))?
    } else if let Some(ft) = p00_file_type(&lower) {
        let mut f = sector64::parse_p00(&bytes).map_err(|e| format!("{archive}: {e}"))?;
        f.file_type = ft; // the CBM type comes from the extension, not the file
        vec![f]
    } else {
        return Err(format!(
            "unsupported archive '{archive}' (expected .t64, .lnx, .lbr, .cvt or .p00/.s00/.u00/.r00/.d00)"
        ));
    };
    let mut disk = load(image)?;
    let mut n = 0;
    for f in &files {
        // A REL file with its record length (from an LNX) gets side sectors;
        // a GEOS file kept as its CVT goes back whole onto a GEOS disk.
        let put = if f.file_type == FileType::Rel && f.record_len != 0 {
            disk.write_rel(&f.name, f.record_len, &f.data)
        } else if disk.is_geos() && sector64::vlir::is_cvt(&f.data) {
            disk.write_cvt(&f.data)
        } else {
            disk.write_file(&f.name, f.file_type, &f.data)
        };
        put.map_err(|e| format!("importing \"{}\": {e}", f.name))?;
        n += 1;
    }
    save(image, &disk)?;
    Ok(format!(
        "imported {n} file(s) from {archive}, {} blocks free",
        disk.blocks_free().unwrap_or(0)
    ))
}

fn cmd_unzip(out_image: &str, base: &str) -> Result<String, String> {
    if Path::new(out_image).exists() {
        return Err(format!("{out_image} already exists; refusing to overwrite"));
    }
    let p = Path::new(base);
    let name = p
        .file_name()
        .ok_or_else(|| format!("invalid zipcode base '{base}'"))?
        .to_string_lossy();
    let parent = p.parent().unwrap_or_else(|| Path::new("."));
    let mut data = Vec::new();
    for i in 1..=4u8 {
        let path = parent.join(format!("{i}!{name}"));
        data.push(
            std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?,
        );
    }
    let d64 = sector64::parse_zipcode([&data[0], &data[1], &data[2], &data[3]])
        .map_err(|e| format!("decoding zipcode '{base}': {e}"))?;
    sector64::savefile::save(out_image.as_ref(), &d64)
        .map_err(|e| format!("cannot write {out_image}: {e}"))?;
    Ok(format!(
        "unzipped {base} to {out_image} ({} bytes)",
        d64.len()
    ))
}

fn cmd_rename(image: &str, entry: &str, new: &str) -> Result<String, String> {
    let mut disk = load(image)?;
    let i = entry_index(&disk, entry)?;
    let old = entry_name(&disk, i);
    disk.rename_entry(i, new)
        .map_err(|e| format!("renaming \"{old}\": {e}"))?;
    save(image, &disk)?;
    Ok(format!("renamed \"{old}\" to \"{new}\""))
}

fn cmd_name(image: &str, name: &str, id: &str) -> Result<String, String> {
    let mut disk = load(image)?;
    disk.set_header(name, id).map_err(|e| e.to_string())?;
    save(image, &disk)?;
    Ok(format!("named the disk \"{name}\", ID {id}"))
}

fn cmd_lock(image: &str, entry: &str, lock: bool) -> Result<String, String> {
    let mut disk = load(image)?;
    let i = entry_index(&disk, entry)?;
    disk.set_locked(i, lock).map_err(|e| e.to_string())?;
    save(image, &disk)?;
    let done = if lock { "locked" } else { "unlocked" };
    Ok(format!("{done} \"{}\"", entry_name(&disk, i)))
}

fn cmd_move(image: &str, entry: &str, to: &str) -> Result<String, String> {
    let mut disk = load(image)?;
    let i = entry_index(&disk, entry)?;
    let n = disk.directory().map_err(|e| e.to_string())?.len();
    let to = match to {
        "last" => n,
        _ => to
            .parse::<usize>()
            .ok()
            .filter(|p| (1..=n).contains(p))
            .ok_or_else(|| format!("the position must be 1 to {n}, or last"))?,
    };
    disk.move_entry(i, to - 1).map_err(|e| e.to_string())?;
    save(image, &disk)?;
    Ok(format!("moved \"{}\" to #{to}", entry_name(&disk, to - 1)))
}

fn cmd_separator(image: &str, after: Option<&str>) -> Result<String, String> {
    let mut disk = load(image)?;
    let after = match after {
        Some(entry) => Some(entry_index(&disk, entry)?),
        // At the end of the directory.
        None => disk
            .directory()
            .map_err(|e| e.to_string())?
            .len()
            .checked_sub(1),
    };
    let at = disk
        .add_separator(sector64::SEPARATOR, after)
        .map_err(|e| e.to_string())?;
    save(image, &disk)?;
    Ok(format!("added a separator at #{}", at + 1))
}

/// List the scratched files the directory still remembers, numbered for
/// `undelete`, with whether each can come back.
fn cmd_deleted(image: &str) -> Result<String, String> {
    let disk = load(image)?;
    let found = disk.scratched().map_err(|e| e.to_string())?;
    if found.is_empty() {
        return Ok("no scratched files in the directory".into());
    }
    let lines: Vec<String> = found
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let quoted = format!("\"{}\"", f.name);
            let state = match &f.chain {
                Ok(_) => "can be undeleted".to_string(),
                Err(why) => format!("lost: {why}"),
            };
            format!("#{:<3} {:<4} {quoted:<18} {state}", i + 1, f.blocks)
        })
        .collect();
    Ok(lines.join("\n"))
}

/// Bring a scratched file back: `#N` from `deleted`'s list, or the first
/// scratched file with that name.
fn cmd_undelete(image: &str, which: &str, ty: Option<&str>) -> Result<String, String> {
    let file_type = parse_type(ty)?;
    let mut disk = load(image)?;
    let found = disk.scratched().map_err(|e| e.to_string())?;
    let i = match which
        .strip_prefix('#')
        .and_then(|n| n.parse::<usize>().ok())
    {
        Some(n) if (1..=found.len()).contains(&n) => n - 1,
        Some(n) => {
            return Err(format!(
                "there's no scratched file #{n}: the directory remembers {}",
                found.len()
            ))
        }
        None => {
            let want = which.to_ascii_uppercase();
            found
                .iter()
                .position(|f| f.name.to_ascii_uppercase() == want)
                .ok_or_else(|| format!("no scratched file named \"{which}\""))?
        }
    };
    if let Err(why) = &found[i].chain {
        return Err(format!("\"{}\" can't be undeleted: {why}", found[i].name));
    }
    disk.undelete(i, file_type).map_err(|e| e.to_string())?;
    save(image, &disk)?;
    Ok(format!(
        "undeleted \"{}\" as {} ({} blocks), {} blocks free",
        found[i].name,
        file_type.mnemonic(),
        found[i].blocks,
        disk.blocks_free().unwrap_or(0)
    ))
}

/// Add a boot menu: a BASIC program, first on the disk, that lists the
/// disk's programs and loads the one picked.
fn cmd_menu(image: &str, name: &str) -> Result<String, String> {
    let mut disk = load(image)?;
    let n = disk.add_boot_menu(name).map_err(|e| match e {
        sector64::Error::FileExists => format!("there's already a file named \"{name}\""),
        sector64::Error::FileNotFound => "there are no programs on the disk to list".into(),
        e => e.to_string(),
    })?;
    save(image, &disk)?;
    let more = disk
        .directory()
        .map(|d| {
            d.iter()
                .filter(|e| e.file_type == sector64::FileType::Prg)
                .count()
                - 1
        })
        .unwrap_or(n)
        .saturating_sub(n);
    let note = if more > 0 {
        format!(
            " (the first {}; {more} more aren't listed)",
            sector64::bootmenu::MENU_MAX
        )
    } else {
        String::new()
    };
    Ok(format!(
        "added \"{name}\" first on the disk, listing {n} program(s){note}"
    ))
}

/// Change an entry's file type (not to or from REL).
fn cmd_type(image: &str, entry: &str, ty: &str) -> Result<String, String> {
    let file_type = match ty.to_ascii_lowercase().as_str() {
        "del" => FileType::Del,
        other => parse_type(Some(other))?,
    };
    let mut disk = load(image)?;
    let i = entry_index(&disk, entry)?;
    disk.set_type(i, file_type).map_err(|_| {
        "REL files can't change type (their side sectors would be lost)".to_string()
    })?;
    save(image, &disk)?;
    Ok(format!(
        "\"{}\" is now {}",
        entry_name(&disk, i),
        file_type.mnemonic()
    ))
}

/// Change an entry's load address (its first two bytes).
fn cmd_address(image: &str, entry: &str, address: &str) -> Result<String, String> {
    let addr = sector64::diredit::parse_address(address)
        .ok_or_else(|| format!("'{address}' isn't an address (use $0801, 0x0801 or 2049)"))?;
    let mut disk = load(image)?;
    let i = entry_index(&disk, entry)?;
    disk.set_load_address(i, addr).map_err(|_| {
        format!(
            "\"{}\" is too short to have a load address",
            entry_name(&disk, i)
        )
    })?;
    save(image, &disk)?;
    Ok(format!(
        "\"{}\" now loads at ${addr:04X}",
        entry_name(&disk, i)
    ))
}

/// Make a disk from a folder's files (in name order) or from a manifest
/// (see `sector64::build`). The image's extension picks the disk kind.
fn cmd_build(image: &str, from: &str, force: bool) -> Result<String, String> {
    use sector64::build::{build, folder_manifest, parse_manifest};
    use sector64::convert::Target;
    let out = Path::new(image);
    if out.exists() && !force {
        return Err(format!("{image} already exists (--force replaces it)"));
    }
    let ext = out.extension().and_then(|e| e.to_str()).unwrap_or_default();
    let to = Target::from_ext(ext)
        .filter(|t| t.is_disk() && *t != Target::G64)
        .ok_or_else(|| format!("{image}: the image must end in .d64, .d71, .d81, .d80 or .d82"))?;
    let src = Path::new(from);
    let stem = |p: &Path| {
        p.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("DISK")
            .to_uppercase()
    };
    let (manifest, base) = if src.is_dir() {
        let mut names = Vec::new();
        let mut skipped = 0;
        for e in std::fs::read_dir(src).map_err(|e| format!("cannot read {from}: {e}"))? {
            let e = e.map_err(|e| format!("cannot read {from}: {e}"))?;
            if e.file_type().is_ok_and(|t| t.is_file()) {
                names.push(e.file_name().to_string_lossy().into_owned());
            } else {
                skipped += 1;
            }
        }
        if skipped > 0 {
            eprintln!("s64write: {from}: {skipped} folder(s) inside left out");
        }
        let folder = src
            .canonicalize()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "DISK".into());
        (folder_manifest(&folder, &names), src.to_path_buf())
    } else {
        let text = std::fs::read_to_string(src).map_err(|e| format!("cannot read {from}: {e}"))?;
        let m = parse_manifest(&text, &stem(out)).map_err(|e| format!("{from} {e}"))?;
        (m, src.parent().map(Path::to_path_buf).unwrap_or_default())
    };
    let built = build(&manifest, to, from, |p| std::fs::read(base.join(p)))?;
    save(image, &built.disk)?;
    let n = built.files.len();
    Ok(format!(
        "built {image}: {n} file{}, {} blocks free",
        if n == 1 { "" } else { "s" },
        built.disk.blocks_free().unwrap_or(0)
    ))
}
