//! `s64conv` — convert a disk image or archive to another format in one step.
//!
//! ```text
//! s64conv [--force] [--names path|name] <input> <output.d64|.g64|.d71|.d81|.d80|.d82|.t64|.lnx|.lbr|.tap>
//! s64conv [--force] [--names path|name] [-r] -d <outdir> --to <format> <input or folder>...
//! ```
//!
//! The second form converts many at once, each to `<outdir>/<its name>.<format>`.
//!
//! The input is any disk image (D64, D71, D81, G64, D2M, a Zip-Code set) or
//! archive Sector64 reads. The output's extension picks its format. Disk to
//! disk keeps every entry exactly (names, types, lock flags, separators) and
//! the disk's name and ID; an archive made into a disk is named after the
//! archive. A 1541 disk made into a G64 is written whole, with the bad
//! sectors in its error table. A TAP holds the programs only, as a C64 saves
//! them to tape. A `.prg` file is taken too, as a listing of one. Files in
//! CMD subdirectories come along named by their paths (`DIR/NAME`), or with `--names name` by their own names. Files that can't
//! go across are listed on stderr with the reason.
//!
//! Exit status: 0 when every file went across, 1 when some were left out,
//! 2 when nothing was written.

#[macro_use]
mod common;

use std::ffi::OsStr;
use std::path::Path;
use std::process::ExitCode;

use common::Loaded;
use sector64::cmddir::FlatNames;
use sector64::convert::{convert_disk_with, convert_files, Converted, Target};

const ABOUT: &str = "convert a disk or archive to another format";

const USAGE: &str = "usage: s64conv [--force] [--names path|name] <input> \
                     <output.d64|.g64|.d71|.d81|.d80|.d82|.t64|.lnx|.lbr|.tap>\n       \
                     s64conv [--force] [--names path|name] [-r] -d <outdir> --to <format> \
                     <input or folder>...";

const TROUBLE: u8 = 2;

fn main() -> ExitCode {
    common::help_and_version("s64conv", ABOUT, USAGE);
    let mut force = false;
    let mut names = FlatNames::Path;
    let (mut outdir, mut to_fmt, mut recursive) = (None, None, false);
    let mut positional = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str().filter(|a| a.starts_with('-') && a.len() > 1) {
            Some("--force") => force = true,
            Some("-r" | "--recursive") => recursive = true,
            Some(o @ ("-d" | "--to")) => {
                let Some(v) = args.next() else {
                    eprintln!("s64conv: {o} needs a value\n{USAGE}");
                    return ExitCode::from(TROUBLE);
                };
                if o == "-d" {
                    outdir = Some(v);
                } else {
                    to_fmt = Some(v.to_string_lossy().into_owned());
                }
            }
            Some("--names") => {
                names = match args.next().as_ref().and_then(|a| a.to_str()) {
                    Some("path") => FlatNames::Path,
                    Some("name") => FlatNames::Name,
                    _ => {
                        eprintln!("s64conv: --names takes path or name\n{USAGE}");
                        return ExitCode::from(TROUBLE);
                    }
                };
            }
            Some(o) => {
                eprintln!("s64conv: unknown option {o}\n{USAGE}");
                return ExitCode::from(TROUBLE);
            }
            None => positional.push(arg),
        }
    }
    if outdir.is_some() || to_fmt.is_some() || recursive {
        return batch(&positional, outdir, to_fmt, recursive, force, names);
    }
    let [input, output] = &positional[..] else {
        eprintln!("{USAGE}");
        return ExitCode::from(TROUBLE);
    };
    let (input, output) = (Path::new(input), Path::new(output));
    let ext = output
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or_default();
    let Some(to) = Target::from_ext(ext) else {
        eprintln!(
            "s64conv: {}: the output must end in .d64, .g64, .d71, .d81, .d80, .d82, .t64, .lnx, .lbr or .tap",
            output.display()
        );
        return ExitCode::from(TROUBLE);
    };
    if output.exists() && !force {
        eprintln!(
            "s64conv: {} already exists (--force replaces it)",
            output.display()
        );
        return ExitCode::from(TROUBLE);
    }
    let converted = match convert(input, to, names) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("s64conv: {e}");
            return ExitCode::from(TROUBLE);
        }
    };
    if let Err(e) = std::fs::write(output, &converted.bytes) {
        eprintln!("s64conv: cannot write {}: {e}", output.display());
        return ExitCode::from(TROUBLE);
    }
    for (name, why) in &converted.skipped {
        eprintln!("s64conv: left out \"{name}\": {why}");
    }
    for (name, how) in &converted.notes {
        eprintln!("s64conv: \"{name}\" {how}");
    }
    let (n, left) = (converted.copied.len(), converted.skipped.len());
    let files = if n == 1 { "file" } else { "files" };
    if left == 0 {
        outln!("wrote {}: {n} {files}", output.display());
        ExitCode::SUCCESS
    } else {
        outln!("wrote {}: {n} {files}, {left} left out", output.display());
        ExitCode::FAILURE
    }
}

/// Read `path` as a disk image (or Zip-Code set) or an archive and convert it.
fn convert(path: &Path, to: Target, names: FlatNames) -> Result<Converted, String> {
    if let Some(file) = common::lone_prg(path)? {
        return Ok(convert_files(&file.name.clone(), &[file], to));
    }
    match common::load_any(path)? {
        Loaded::Disk(disk) => {
            convert_disk_with(&disk, to, names).map_err(|e| format!("{}: {e}", path.display()))
        }
        Loaded::Archive(title, _, files) => Ok(convert_files(&title.to_uppercase(), &files, to)),
    }
}

/// `-d OUTDIR --to FORMAT`: convert each input (folders expanded) to
/// `OUTDIR/<its name>.<format>`, saying what each wrote or left out.
fn batch(
    inputs: &[std::ffi::OsString],
    outdir: Option<std::ffi::OsString>,
    to_fmt: Option<String>,
    recursive: bool,
    force: bool,
    names: FlatNames,
) -> ExitCode {
    let (Some(outdir), Some(fmt)) = (outdir, to_fmt) else {
        eprintln!("s64conv: converting many takes both -d <outdir> and --to <format>\n{USAGE}");
        return ExitCode::from(TROUBLE);
    };
    let fmt = fmt.trim_start_matches('.').to_ascii_lowercase();
    let Some(to) = Target::from_ext(&fmt) else {
        eprintln!("s64conv: --to takes d64, g64, d71, d81, d80, d82, t64, lnx, lbr or tap");
        return ExitCode::from(TROUBLE);
    };
    if inputs.is_empty() {
        eprintln!("{USAGE}");
        return ExitCode::from(TROUBLE);
    }
    let paths = match common::expand_inputs(inputs, recursive) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("s64conv: {e}");
            return ExitCode::from(TROUBLE);
        }
    };
    let outdir = Path::new(&outdir);
    if let Err(e) = std::fs::create_dir_all(outdir) {
        eprintln!("s64conv: cannot make {}: {e}", outdir.display());
        return ExitCode::from(TROUBLE);
    }
    let mut written: Vec<std::path::PathBuf> = Vec::new();
    let mut partial = false;
    for input in &paths {
        let stem = input.file_stem().unwrap_or(input.as_os_str()).to_string_lossy();
        let output = outdir.join(format!("{stem}.{fmt}"));
        if written.contains(&output) {
            eprintln!(
                "s64conv: {}: another input already wrote {}",
                input.display(),
                output.display()
            );
            partial = true;
            continue;
        }
        if output.exists() && !force {
            eprintln!("s64conv: {} already exists (--force replaces it)", output.display());
            partial = true;
            continue;
        }
        let converted = match convert(input, to, names) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("s64conv: {e}");
                partial = true;
                continue;
            }
        };
        if let Err(e) = std::fs::write(&output, &converted.bytes) {
            eprintln!("s64conv: cannot write {}: {e}", output.display());
            partial = true;
            continue;
        }
        for (name, why) in &converted.skipped {
            eprintln!("s64conv: {}: left out \"{name}\": {why}", input.display());
        }
        let (n, left) = (converted.copied.len(), converted.skipped.len());
        let files = if n == 1 { "file" } else { "files" };
        if left > 0 {
            partial = true;
            outln!("wrote {}: {n} {files}, {left} left out", output.display());
        } else {
            outln!("wrote {}: {n} {files}", output.display());
        }
        written.push(output);
    }
    if partial {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
