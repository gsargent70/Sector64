//! `s64ls` — list disk images and archives.
//!
//! Usage: `s64ls [--json | --petscii] [-r] <disk, archive, zip or folder>...`
//!
//! A disk lists in the classic CBM layout (header, entries, blocks free);
//! an archive (T64, LNX, ARC, LHA, ZIP, …) lists each file with its size
//! and type, and for a compressed one its packed size and method. A folder
//! lists every disk image and archive in it (`-r`: in its folders too).
//! With more than one, each listing follows a `==> path <==` line, and
//! `--json` gives an array of listings, each with its `path`. `--petscii`
//! writes a disk's listing as the bytes a C64 prints it with (`LOAD"$",8`,
//! then `LIST`), reverse-video codes and RETURNs included.

#[macro_use]
mod common;

use std::path::Path;
use std::process::ExitCode;

use common::Json;
use sector64::Disk;

const ABOUT: &str = "list disks and archives";

const USAGE: &str = "usage: s64ls [--json | --petscii] [--partitions | --partition=N] [-r] <disk, archive, zip or folder>...";

fn main() -> ExitCode {
    common::help_and_version("s64ls", ABOUT, USAGE);
    let (mut json, mut recursive, mut petscii) = (false, false, false);
    let mut partitions = false;
    let mut inputs = Vec::new();
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("--json") => json = true,
            Some("--petscii") => petscii = true,
            Some("--partitions") => partitions = true,
            Some(a) if a.starts_with("--partition=") => {
                if let Some(Err(e)) = common::partition_option(a) {
                    eprintln!("s64ls: {e}");
                    return ExitCode::from(2);
                }
            }
            Some("-r" | "--recursive") => recursive = true,
            Some(a) if a.starts_with('-') && a.len() > 1 => {
                eprintln!("s64ls: unknown option {a}\n{USAGE}");
                return ExitCode::from(2);
            }
            _ => inputs.push(arg),
        }
    }
    if inputs.is_empty() || (json && petscii) {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let paths = match common::expand_inputs(&inputs, recursive) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("s64ls: {e}");
            return ExitCode::from(2);
        }
    };
    let many = paths.len() > 1;
    let mut failed = false;
    let mut listings = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        if many && !json && !petscii {
            if i > 0 {
                outln!();
            }
            outln!("==> {} <==", path.display());
        }
        if partitions {
            match partition_list(path, json) {
                Ok(Some(j)) if many => listings.push(j),
                Ok(Some(j)) => outln!("{}", j.render()),
                Ok(None) => {}
                Err(e) => {
                    eprintln!("s64ls: {e}");
                    failed = true;
                }
            }
            continue;
        }
        if petscii {
            match common::load_chosen(path) {
                Ok(common::Loaded::Disk(d)) => match sector64::dirlisting::c64_listing(&d) {
                    Ok(lines) => common::write_stdout(&sector64::dirlisting::to_petscii(&lines)),
                    Err(e) => {
                        eprintln!("s64ls: {}: {e}", path.display());
                        failed = true;
                    }
                },
                Ok(common::Loaded::Archive(..)) => {
                    eprintln!("s64ls: {}: --petscii lists disks only", path.display());
                    failed = true;
                }
                Err(e) => {
                    eprintln!("s64ls: {e}");
                    failed = true;
                }
            }
            continue;
        }
        match list(path, json) {
            Ok(Some(mut j)) => {
                if many {
                    if let Json::Obj(items) = &mut j {
                        items.insert(0, ("path", Json::str(path.display().to_string())));
                    }
                    listings.push(j);
                } else {
                    outln!("{}", j.render());
                }
            }
            Ok(None) => {}
            Err(e) => {
                eprintln!("s64ls: {e}");
                failed = true;
            }
        }
    }
    if many && json {
        outln!("{}", Json::Arr(listings).render());
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// List a CMD image's partitions: printed, or (`json`) returned.
fn partition_list(path: &Path, json: bool) -> Result<Option<Json>, String> {
    let table = match common::load_any(path) {
        Ok(common::Loaded::Disk(d)) => d.partitions(),
        Ok(_) => None,
        // An image whose partitions hold no disk still has a table.
        Err(e) => match std::fs::read(path)
            .ok()
            .and_then(|b| sector64::partition::table(&b))
        {
            Some(t) => Some(t),
            None => return Err(e),
        },
    };
    let Some(table) = table else {
        return Err(format!(
            "{}: not a CMD image with partitions (D1M, D2M, D4M, DHD)",
            path.display()
        ));
    };
    if json {
        let parts = table
            .partitions
            .iter()
            .map(|p| {
                Json::Obj(vec![
                    ("number", Json::num(p.number)),
                    ("type", Json::str(p.kind.name())),
                    ("name", Json::str(p.name.clone())),
                    ("blocks", Json::num(p.blocks)),
                ])
            })
            .collect();
        return Ok(Some(Json::Obj(vec![
            ("image", Json::str(table.kind.name())),
            ("partitions", Json::Arr(parts)),
        ])));
    }
    let n = table.partitions.len();
    outln!(
        "{} image, {n} partition{}",
        table.kind.name(),
        if n == 1 { "" } else { "s" }
    );
    for p in &table.partitions {
        outln!(
            "{:>3}  {:<12}  {:>6} blocks  \"{}\"",
            p.number,
            p.kind.name(),
            p.blocks,
            p.name
        );
    }
    Ok(None)
}

/// List one disk or archive: printed, or (`json`) returned.
fn list(path: &Path, json: bool) -> Result<Option<Json>, String> {
    let disk = match common::load_chosen(path)? {
        common::Loaded::Disk(d) => d,
        common::Loaded::Archive(name, label, files) => {
            if json {
                return Ok(Some(archive_json(&name, label, &files)));
            }
            print_archive(&name, label, &files);
            return Ok(None);
        }
    };
    let shown = |e: sector64::Error| format!("{}: {e}", path.display());
    if json {
        disk_json(&disk).map(Some).map_err(shown)
    } else {
        print_listing(&disk).map(|()| None).map_err(shown)
    }
}

fn print_listing(disk: &Disk) -> sector64::Result<()> {
    let header = disk.header()?;
    // Reverse-video header line, as `LOAD"$",8` would show it.
    outln!(
        "0 \"{:<16}\" {} {}",
        header.name,
        header.id,
        header.dos_type
    );

    // A CMD subdirectory's files follow it, by their paths.
    for t in disk.tree()? {
        let e = &t.entry;
        let (splat, lock) = e.flags();
        // blocks, then "name" in quotes, then the type with its flags.
        let quoted = format!("\"{}\"", t.path);
        outln!(
            "{:<5}{:<18}{}{}{}",
            e.blocks,
            quoted,
            splat,
            e.file_type.mnemonic(),
            lock
        );
    }

    match disk.blocks_free() {
        Ok(free) => outln!("{free} blocks free."),
        Err(sector64::Error::UnsupportedGeometry) => {
            outln!("(blocks free: not available for this image)")
        }
        Err(e) => return Err(e),
    }
    Ok(())
}

/// The listing as JSON: the header, blocks free (`null` where a format
/// doesn't keep the count), and each entry with its raw name bytes, its
/// start block and its size in bytes (`null` if it can't be read).
fn disk_json(disk: &Disk) -> sector64::Result<Json> {
    use common::hex_string;
    let header = disk.header()?;
    let files = disk
        .tree()?
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let e = &t.entry;
            Json::Obj(vec![
                ("index", Json::num(i + 1)),
                ("name", Json::str(&e.name)),
                ("path", Json::str(&t.path)),
                ("depth", Json::num(t.depth)),
                ("name_hex", Json::str(hex_string(&e.name_raw))),
                ("type", Json::str(e.file_type.mnemonic())),
                ("blocks", Json::num(e.blocks)),
                ("closed", Json::Bool(e.closed)),
                ("locked", Json::Bool(e.locked)),
                ("track", Json::num(e.first_track)),
                ("sector", Json::num(e.first_sector)),
                (
                    "size",
                    Json::opt(disk.read_whole(e).ok(), |d| Json::num(d.len())),
                ),
            ])
        })
        .collect();
    let free = match disk.blocks_free() {
        Ok(n) => Json::num(n),
        Err(sector64::Error::UnsupportedGeometry) => Json::Null,
        Err(e) => return Err(e),
    };
    let out = Json::Obj(vec![
        ("name", Json::str(header.name)),
        ("id", Json::str(header.id)),
        ("dos_type", Json::str(header.dos_type)),
        ("blocks_free", free),
        ("files", Json::Arr(files)),
    ]);
    Ok(out)
}

/// An archive's listing: its name and kind, then each file's size, name
/// and type (and packed size and method, or why it can't be read).
fn print_archive(name: &str, label: &str, files: &[sector64::listing::ListedFile]) {
    outln!("\"{name}\" {label}");
    for f in files {
        let quoted = format!("\"{}\"", f.name);
        let size = f
            .data
            .as_ref()
            .map_or_else(|_| "?".to_string(), |d| d.len().to_string());
        let mut line = format!("{size:<8}{quoted:<18} {}", f.kind);
        if let Some((packed, method)) = &f.packed {
            line += &format!("  packed {packed} ({method})");
        }
        if let Err(e) = &f.data {
            line += &format!("  can't be read: {e}");
        }
        outln!("{}", line.trim_end());
    }
    let n = files.len();
    outln!("{n} file{}.", if n == 1 { "" } else { "s" });
}

/// An archive's listing as JSON: `name`, `format`, and `files`, each with
/// `index`, `name`, `type` (empty where the format keeps none), `size`
/// (`null` if it can't be read), `packed` (`{size, method}` or `null`) and
/// `error` (why it can't be read, or `null`).
fn archive_json(name: &str, label: &str, files: &[sector64::listing::ListedFile]) -> Json {
    let files = files
        .iter()
        .enumerate()
        .map(|(i, f)| {
            Json::Obj(vec![
                ("index", Json::num(i + 1)),
                ("name", Json::str(&f.name)),
                ("type", Json::str(f.kind)),
                (
                    "size",
                    Json::opt(f.data.as_ref().ok(), |d| Json::num(d.len())),
                ),
                (
                    "packed",
                    Json::opt(f.packed.as_ref(), |(size, method)| {
                        Json::Obj(vec![
                            ("size", Json::num(*size)),
                            ("method", Json::str(method)),
                        ])
                    }),
                ),
                (
                    "error",
                    Json::opt(f.data.as_ref().err(), |e| Json::str(e.to_string())),
                ),
            ])
        })
        .collect();
    Json::Obj(vec![
        ("name", Json::str(name)),
        ("format", Json::str(label)),
        ("files", Json::Arr(files)),
    ])
}
