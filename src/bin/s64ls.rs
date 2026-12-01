//! `s64ls` — list a disk image or archive.
//!
//! Usage: `s64ls [--json] <disk, archive or zip>`
//!
//! A disk lists in the classic CBM layout (header, entries, blocks free);
//! an archive (T64, LNX, ARC, LHA, ZIP, …) lists each file with its size
//! and type, and for a compressed one its packed size and method.

#[macro_use]
mod common;

use std::process::ExitCode;

use sector64::Disk;

const ABOUT: &str = "list a disk or archive";

const USAGE: &str = "usage: s64ls [--json] <disk, archive or zip>";

fn main() -> ExitCode {
    common::help_and_version("s64ls", ABOUT, USAGE);
    let mut json = false;
    let mut path = None;
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("--json") => json = true,
            Some(a) if a.starts_with("--") => {
                eprintln!("s64ls: unknown option {a}\n{USAGE}");
                return ExitCode::from(2);
            }
            _ if path.is_none() => path = Some(arg),
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Some(path) = path else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };

    let disk = match common::load_any(std::path::Path::new(&path)) {
        Ok(common::Loaded::Disk(d)) => d,
        Ok(common::Loaded::Archive(name, label, files)) => {
            if json {
                outln!("{}", archive_json(&name, label, &files).render());
            } else {
                print_archive(&name, label, &files);
            }
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("s64ls: {e}");
            return ExitCode::FAILURE;
        }
    };

    let listed = if json {
        print_json(&disk)
    } else {
        print_listing(&disk)
    };
    match listed {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("s64ls: {e}");
            ExitCode::FAILURE
        }
    }
}

fn print_listing(disk: &Disk) -> sector64::Result<()> {
    let header = disk.header()?;
    // Reverse-video header line, as `LOAD"$",8` would show it.
    outln!("0 \"{:<16}\" {} {}", header.name, header.id, header.dos_type);

    // A CMD subdirectory's files follow it, by their paths.
    for t in disk.tree()? {
        let e = &t.entry;
        let (splat, lock) = e.flags();
        // blocks, then "name" in quotes, then the type with its flags.
        let quoted = format!("\"{}\"", t.path);
        outln!("{:<5}{:<18}{}{}{}", e.blocks, quoted, splat, e.file_type.mnemonic(), lock);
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
fn print_json(disk: &Disk) -> sector64::Result<()> {
    use common::{hex_string, Json};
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
    outln!("{}", out.render());
    Ok(())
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
fn archive_json(name: &str, label: &str, files: &[sector64::listing::ListedFile]) -> common::Json {
    use common::Json;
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
