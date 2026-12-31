//! `s64lha` — list or extract a Commodore **LHA** archive (`.lzh`/`.sfx`).
//!
//! Usage:
//!   `s64lha list <archive.lzh|.sfx>`              list the entries
//!   `s64lha extract <archive.lzh|.sfx> <name>`    extract one file to stdout
//!
//! A self-extracting `.sfx` is handled by locating the first archive header
//! past its loader stub. Stored (`-lh0-`) and `-lh1-` entries decode; an entry
//! using a method that is not implemented reports that method instead. A
//! damaged entry is still written, with a warning and a failing exit code.

#[macro_use]
mod common;

use std::process::ExitCode;

use sector64::{parse_lha, LhaEntry};

const ABOUT: &str = "list or extract LHA archives";
const USAGE: &str =
    "usage:\n  s64lha list <archive.lzh|.sfx>\n  s64lha extract <archive.lzh|.sfx> <name>";

fn main() -> ExitCode {
    common::help_and_version("s64lha", ABOUT, USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, path] if cmd == "list" => run_list(path),
        [cmd, path, name] if cmd == "extract" => run_extract(path, name),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn load(path: &str) -> Result<Vec<LhaEntry>, ExitCode> {
    let bytes = std::fs::read(path).map_err(|e| {
        eprintln!("s64lha: cannot read {path}: {e}");
        ExitCode::FAILURE
    })?;
    parse_lha(&bytes).map_err(|e| {
        eprintln!("s64lha: {e}");
        ExitCode::FAILURE
    })
}

fn run_list(path: &str) -> ExitCode {
    let entries = match load(path) {
        Ok(e) => e,
        Err(c) => return c,
    };
    outln!("{:<18} {:<4} {:>8} {:>8}  method", "name", "type", "orig", "packed");
    for e in &entries {
        outln!(
            "{:<18} {:<4} {:>8} {:>8}  {}",
            format!("\"{}\"", e.name),
            e.file_type.mnemonic(),
            e.original_size,
            e.compressed_size,
            e.method_str(),
        );
    }
    outln!("{} file(s)", entries.len());
    ExitCode::SUCCESS
}

fn run_extract(path: &str, name: &str) -> ExitCode {
    let entries = match load(path) {
        Ok(e) => e,
        Err(c) => return c,
    };
    let Some(entry) = entries.iter().find(|e| e.name.eq_ignore_ascii_case(name)) else {
        eprintln!("s64lha: no entry named {name:?}");
        return ExitCode::FAILURE;
    };
    match entry.decode() {
        Ok(data) => {
            common::write_stdout(&data);
            if !entry.verify_crc(&data) {
                eprintln!(
                    "s64lha: warning: \"{}\" is damaged: it fails its CRC check",
                    entry.name
                );
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("s64lha: {e}");
            ExitCode::FAILURE
        }
    }
}
