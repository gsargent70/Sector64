//! `s64extract` — extract one file from a D64 image to stdout.
//!
//! Usage: `s64extract [--list[=v2|3.5|4.0|7.0|simons] | --text | --asm[=64tass|acme]] <image> <name>`
//!        `s64extract [-r] -d <outdir> <disk, archive or folder>...`
//!
//! The second form writes every file of each input to
//! `<outdir>/<the input's name>/`, named as the window's Extract names them
//! (a GEOS VLIR file as `NAME.cvt`).
//!
//! `<name>` is matched case-insensitively against the displayed directory
//! name. The raw file bytes (including the two-byte PRG load address, if any)
//! are written to stdout, so redirect to a file:
//!
//! ```sh
//! s64extract disk.d64 GAME > game.prg
//! ```
//!
//! With `--list`, a BASIC program is listed as text instead, the way `LIST`
//! shows it on a C64. The dialect (BASIC V2, 3.5, 4.0, 7.0 or Simons'
//! BASIC) is detected, or given, as in `--list=3.5`. With `--text`, a text file (a SEQ, say) is converted
//! from PETSCII to readable text, as `petcat -text` does. With `--asm`, a
//! program is written as assembler source for 64tass (or ACME, with
//! `--asm=acme`) that builds back to the same bytes.

#[macro_use]
mod common;

use std::process::ExitCode;

use sector64::{BasicDialect, Disk};

const ABOUT: &str = "extract one file to stdout";

const USAGE: &str =
    "usage: s64extract [--list[=v2|3.5|4.0|7.0|simons] | --text | --asm[=64tass|acme]] [--partition=N] <image> <name>\n       \
                     s64extract [--partition=N] [-r] -d <outdir> <disk, archive or folder>...";

/// What to write: the raw bytes, or a BASIC listing (in a given dialect, or
/// detected when `None`).
enum Output {
    Raw,
    List(Option<BasicDialect>),
    /// PETSCII text as readable text.
    Text,
    /// A program as assembler source.
    Source(sector64::asm::Assembler),
}

fn main() -> ExitCode {
    common::help_and_version("s64extract", ABOUT, USAGE);
    let mut output = Output::Raw;
    let (mut outdir, mut recursive) = (None, false);
    let mut positional = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let opt = arg.to_str().filter(|a| a.starts_with('-') && a.len() > 1);
        match opt {
            Some("-r" | "--recursive") => recursive = true,
            Some(o) if o.starts_with("--partition=") => {
                if let Some(Err(e)) = common::partition_option(o) {
                    eprintln!("s64extract: {e}");
                    return ExitCode::from(2);
                }
            }
            Some("-d") => match args.next() {
                Some(d) => outdir = Some(d),
                None => {
                    eprintln!("s64extract: -d needs a folder\n{USAGE}");
                    return ExitCode::from(2);
                }
            },
            Some("--list") => output = Output::List(None),
            Some("--text") => output = Output::Text,
            Some("--asm") => output = Output::Source(sector64::asm::Assembler::Tass),
            Some(o) if o.starts_with("--asm=") => {
                let name = &o["--asm=".len()..];
                let Some(a) = sector64::asm::Assembler::parse(name) else {
                    eprintln!("s64extract: unknown assembler \"{name}\" (use 64tass or acme)");
                    return ExitCode::from(2);
                };
                output = Output::Source(a);
            }
            Some(o) if o.starts_with("--list=") => {
                let name = &o["--list=".len()..];
                let Some(d) = BasicDialect::parse(name) else {
                    eprintln!(
                        "s64extract: unknown BASIC dialect \"{name}\" \
                         (use v2, 3.5, 4.0, 7.0 or simons)"
                    );
                    return ExitCode::from(2);
                };
                output = Output::List(Some(d));
            }
            Some(o) => {
                eprintln!("s64extract: unknown option {o}\n{USAGE}");
                return ExitCode::from(2);
            }
            None => positional.push(arg),
        }
    }
    if outdir.is_some() || recursive {
        let Some(outdir) = outdir else {
            eprintln!("s64extract: -r goes with -d <outdir>\n{USAGE}");
            return ExitCode::from(2);
        };
        if !matches!(output, Output::Raw) || positional.is_empty() {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
        return extract_all(&positional, std::path::Path::new(&outdir), recursive);
    }
    let [path, name] = &positional[..] else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let name = name.to_string_lossy().into_owned();

    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("s64extract: cannot read {}: {e}", path.to_string_lossy());
            return ExitCode::FAILURE;
        }
    };
    let shown = path.to_string_lossy();
    let disk = Disk::load(bytes).map_err(|e| e.to_string());
    let disk = match disk.and_then(|d| common::chosen_partition(d, &shown)) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("s64extract: {e}");
            return ExitCode::FAILURE;
        }
    };

    // A file in a CMD subdirectory is named by its path, DIR/NAME.
    let entry = match disk.find_entry(&name).and_then(|e| match e {
        Some(e) => Ok(Some(e)),
        None => disk.find_path(&name),
    }) {
        Ok(Some(e)) => e,
        Ok(None) => {
            eprintln!("s64extract: no file named \"{name}\" on this disk");
            return ExitCode::FAILURE;
        }
        Err(e) => {
            eprintln!("s64extract: {e}");
            return ExitCode::FAILURE;
        }
    };

    // A GEOS VLIR file comes out whole, as a CVT.
    let data = match disk.read_whole(&entry) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("s64extract: reading \"{name}\": {e}");
            return ExitCode::FAILURE;
        }
    };

    if let Output::Text = output {
        let text = sector64::petscii::petscii_to_text(&data);
        common::write_stdout(text.as_bytes());
        eprintln!(
            "s64extract: \"{}\" as text ({} bytes)",
            entry.name,
            data.len()
        );
        return ExitCode::SUCCESS;
    }

    if let Output::Source(asm) = output {
        match sector64::asm::source(&data, &entry.name, asm) {
            Ok(src) => common::write_stdout(src.as_bytes()),
            Err(why) => {
                eprintln!("s64extract: \"{}\" can't be source: {why}", entry.name);
                return ExitCode::FAILURE;
            }
        }
        eprintln!(
            "s64extract: \"{}\" as {} source; build it with {}",
            entry.name,
            asm.name(),
            asm.command("FILE.asm", "FILE.prg")
        );
        return ExitCode::SUCCESS;
    }

    if let Output::List(dialect) = output {
        let listing = match dialect {
            Some(d) => sector64::detokenize_basic_as(&data, d),
            None => sector64::detokenize_basic(&data),
        };
        let Some(l) = listing else {
            eprintln!("s64extract: \"{}\" is not a BASIC program", entry.name);
            return ExitCode::FAILURE;
        };
        outln!("{}", l.text.trim_end_matches('\n'));
        let mut note = format!(
            "s64extract: listed \"{}\" as {}",
            entry.name,
            l.dialect.name()
        );
        if l.trailing_bytes > 0 {
            note.push_str(&format!(
                "; {} bytes of machine code or data follow the program",
                l.trailing_bytes
            ));
        }
        eprintln!("{note}");
        return ExitCode::SUCCESS;
    }

    common::write_stdout(&data);
    let kind = if disk.is_vlir(&entry) {
        "a GEOS VLIR file, as a CVT"
    } else {
        entry.file_type.mnemonic()
    };
    eprintln!(
        "s64extract: {} bytes from \"{}\" ({kind})",
        data.len(),
        entry.name
    );
    ExitCode::SUCCESS
}

/// `name`, or with the first number that makes it none of `taken` (capitals
/// don't count, as they don't on Windows and macOS).
fn untaken(name: &str, taken: &[String]) -> String {
    (1..)
        .map(|n| sector64::listing::numbered(name, n))
        .find(|n| !taken.iter().any(|t| t.eq_ignore_ascii_case(n)))
        .expect("numbers don't run out")
}

/// `-d OUTDIR`: every file of each input (folders expanded) to
/// `OUTDIR/<input name>/`, a name already taken there getting ` (2)`, ` (3)`
/// and so on.
fn extract_all(
    inputs: &[std::ffi::OsString],
    outdir: &std::path::Path,
    recursive: bool,
) -> ExitCode {
    let paths = match common::expand_inputs(inputs, recursive) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("s64extract: {e}");
            return ExitCode::from(2);
        }
    };
    let mut trouble = false;
    let mut folders: Vec<String> = Vec::new();
    for input in &paths {
        let files = match common::load_chosen(input) {
            Ok(common::Loaded::Disk(d)) => match sector64::listing::disk_files(&d) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("s64extract: {}: {e}", input.display());
                    trouble = true;
                    continue;
                }
            },
            Ok(common::Loaded::Archive(_, _, files)) => files,
            Err(e) => {
                eprintln!("s64extract: {e}");
                trouble = true;
                continue;
            }
        };
        let name = input
            .file_name()
            .unwrap_or(input.as_os_str())
            .to_string_lossy();
        // Two inputs can have the same name, in different folders.
        let folder = untaken(&sector64::listing::host_safe(&name), &folders);
        let dir = outdir.join(&folder);
        folders.push(folder);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            eprintln!("s64extract: cannot make {}: {e}", dir.display());
            return ExitCode::from(2);
        }
        let mut taken: Vec<String> = Vec::new();
        let mut n = 0;
        for f in files {
            let data = match &f.data {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("s64extract: {}: \"{}\": {e}", input.display(), f.name);
                    trouble = true;
                    continue;
                }
            };
            let host = untaken(&sector64::listing::host_name(&f.name, data), &taken);
            if let Err(e) = std::fs::write(dir.join(&host), data) {
                eprintln!(
                    "s64extract: cannot write {}: {e}",
                    dir.join(&host).display()
                );
                return ExitCode::from(2);
            }
            taken.push(host);
            n += 1;
        }
        outln!(
            "{}: {n} file{} to {}",
            input.display(),
            if n == 1 { "" } else { "s" },
            dir.display()
        );
    }
    if trouble {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
