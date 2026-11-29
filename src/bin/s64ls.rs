//! `s64ls` — print the directory of a D64 image in the classic CBM layout.
//!
//! Usage: `s64ls <image.d64>`

#[macro_use]
mod common;

use std::process::ExitCode;

use sector64::Disk;

const USAGE: &str = "usage: s64ls [--json] <image>";

fn main() -> ExitCode {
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

    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("s64ls: cannot read {}: {e}", path.to_string_lossy());
            return ExitCode::FAILURE;
        }
    };

    let disk = match Disk::load(bytes) {
        Ok(d) => d,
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

    for e in disk.directory()? {
        let (splat, lock) = e.flags();
        // blocks, then "name" in quotes, then the type with its flags.
        let quoted = format!("\"{}\"", e.name);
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
        .directory()?
        .iter()
        .enumerate()
        .map(|(i, e)| {
            Json::Obj(vec![
                ("index", Json::num(i + 1)),
                ("name", Json::str(&e.name)),
                ("name_hex", Json::str(hex_string(&e.name_raw))),
                ("type", Json::str(e.file_type.mnemonic())),
                ("blocks", Json::num(e.blocks)),
                ("closed", Json::Bool(e.closed)),
                ("locked", Json::Bool(e.locked)),
                ("track", Json::num(e.first_track)),
                ("sector", Json::num(e.first_sector)),
                (
                    "size",
                    Json::opt(disk.read_entry(e).ok(), |d| Json::num(d.len())),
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
