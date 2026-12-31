//! `s64conv` — convert a disk image or archive to another format in one step.
//!
//! ```text
//! s64conv [--force] [--names path|name] <input> <output.d64|.g64|.d71|.d81|.d80|.d82|.t64|.lnx|.lbr|.tap>
//! s64conv [--force] [--names path|name] [-r] -d <outdir> --to <format> <input or folder>...
//! s64conv [--force] [--program NAME] [--start ADDRESS] <input> <output.crt>
//! s64conv [--force] [--program NAME]... --easyflash <input or folder>... <output.crt>
//! s64conv [--force] [-r] [--browser PRG] -d <outdir> --for <device> <input or folder>...
//! ```
//!
//! The second form converts many at once, each to `<outdir>/<its name>.<format>`.
//! The third makes a cartridge of one program. The fourth makes an EasyFlash
//! cartridge of many, with a menu (`sector64::easyflash`). The fifth copies a
//! collection for an SD2IEC, a Pi1541 or a Kung Fu Flash (`sector64::device`).
//!
//! The input is any disk image (D64, D71, D81, G64, D2M, a Zip-Code set) or
//! archive Sector64 reads. The output's extension picks its format. Disk to
//! disk keeps every entry exactly (names, types, lock flags, separators) and
//! the disk's name and ID; an archive made into a disk is named after the
//! archive. A 1541 disk made into a G64 is written whole, with the bad
//! sectors in its error table. A TAP holds the programs only, as a C64 saves
//! them to tape. A `.prg` file is taken too, as a listing of one. Files in
//! CMD subdirectories come along named by their paths (`DIR/NAME`), or with
//! `--names name` by their own names. Files that can't go across are listed
//! on stderr with the reason.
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
use sector64::device::{self, Device, Outcome};

const ABOUT: &str = "convert a disk or archive to another format";

const USAGE: &str = "usage: s64conv [--force] [--partition=N] [--names path|name] <input> \
                     <output.d64|.g64|.d71|.d81|.d80|.d82|.t64|.lnx|.lbr|.tap>\n       \
                     s64conv [--force] [--partition=N] [--names path|name] [-r] -d <outdir> --to <format> \
                     <input or folder>...\n       \
                     s64conv [--force] [--program NAME] [--start ADDRESS] <input> <output.crt>\n       \
                     s64conv [--force] [--program NAME]... --easyflash <input or folder>... <output.crt>\n       \
                     s64conv [--force] [-r] [--browser PRG] -d <outdir> --for <device> \
                     <input or folder>...";

const TROUBLE: u8 = 2;

fn main() -> ExitCode {
    common::help_and_version("s64conv", ABOUT, USAGE);
    let mut force = false;
    let mut names = FlatNames::Path;
    let (mut outdir, mut to_fmt, mut recursive) = (None, None, false);
    let (mut programs, mut start) = (Vec::new(), None);
    let mut easyflash = false;
    let (mut device, mut browser) = (None, None);
    let mut positional = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str().filter(|a| a.starts_with('-') && a.len() > 1) {
            Some("--force") => force = true,
            Some("--easyflash") => easyflash = true,
            Some(o) if o.starts_with("--partition=") => {
                if let Some(Err(e)) = common::partition_option(o) {
                    eprintln!("s64conv: {e}");
                    return ExitCode::from(TROUBLE);
                }
            }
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
            Some("--for") => {
                device = args
                    .next()
                    .as_ref()
                    .and_then(|a| a.to_str())
                    .and_then(Device::from_key);
                if device.is_none() {
                    eprintln!("s64conv: --for takes sd2iec, pi1541 or kungfuflash");
                    return ExitCode::from(TROUBLE);
                }
            }
            Some("--browser") => {
                browser = args.next().map(std::path::PathBuf::from);
                if browser.is_none() {
                    eprintln!("s64conv: --browser needs a program file\n{USAGE}");
                    return ExitCode::from(TROUBLE);
                }
            }
            Some("--program") => match args.next().and_then(|a| a.into_string().ok()) {
                Some(name) => programs.push(name),
                None => {
                    eprintln!("s64conv: --program needs a program's name\n{USAGE}");
                    return ExitCode::from(TROUBLE);
                }
            },
            Some("--start") => {
                start = args
                    .next()
                    .as_ref()
                    .and_then(|a| a.to_str())
                    .and_then(parse_address);
                if start.is_none() {
                    eprintln!("s64conv: --start takes an address: 49152, $C000 or 0xC000");
                    return ExitCode::from(TROUBLE);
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
    if easyflash {
        if start.is_some()
            || device.is_some()
            || browser.is_some()
            || to_fmt.is_some()
            || outdir.is_some()
        {
            eprintln!("s64conv: --easyflash takes --program, inputs and a .crt output\n{USAGE}");
            return ExitCode::from(TROUBLE);
        }
        return easyflash_of(&positional, &programs, recursive, force);
    }
    if programs.len() > 1 {
        eprintln!("s64conv: a cartridge holds one program; --easyflash makes one of several");
        return ExitCode::from(TROUBLE);
    }
    let program = programs.pop();
    let for_crt = program.is_some() || start.is_some();
    if device.is_some() || browser.is_some() {
        let (Some(device), Some(out), false, None) = (device, &outdir, for_crt, &to_fmt) else {
            eprintln!("s64conv: exporting takes --for <device> and -d <outdir>\n{USAGE}");
            return ExitCode::from(TROUBLE);
        };
        if positional.is_empty() {
            eprintln!("{USAGE}");
            return ExitCode::from(TROUBLE);
        }
        let opts = device::Options {
            device,
            out: out.into(),
            browser,
            replace: force,
        };
        return export(&opts, &positional, recursive);
    }
    if outdir.is_some() || to_fmt.is_some() || recursive {
        if for_crt {
            eprintln!("s64conv: --program and --start are for making one cartridge\n{USAGE}");
            return ExitCode::from(TROUBLE);
        }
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
    let to_crt = ext.eq_ignore_ascii_case("crt");
    if for_crt && !to_crt {
        eprintln!("s64conv: --program and --start are for a .crt output\n{USAGE}");
        return ExitCode::from(TROUBLE);
    }
    if to_crt {
        return cartridge(input, output, program.as_deref(), start, force);
    }
    let Some(to) = Target::from_ext(ext) else {
        eprintln!(
            "s64conv: {}: the output must end in .d64, .g64, .d71, .d81, .d80, .d82, .t64, .lnx, .lbr, .tap or .crt",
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
    if let Err(e) = sector64::savefile::save(output, &converted.bytes) {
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
    match common::load_chosen(path)? {
        Loaded::Disk(disk) => {
            convert_disk_with(&disk, to, names).map_err(|e| format!("{}: {e}", path.display()))
        }
        Loaded::Archive(title, _, files) => Ok(convert_files(&title.to_uppercase(), &files, to)),
    }
}

/// `--for DEVICE`: copy the inputs to the output folder for the device,
/// saying what each became.
fn export(opts: &device::Options, inputs: &[std::ffi::OsString], recursive: bool) -> ExitCode {
    let (mut written, mut same, mut left) = (0, 0, 0);
    let files = common::expand_patterns(inputs)
        .and_then(|paths| device::inputs(&paths, recursive, &opts.out));
    let done = files.and_then(|files| {
        if files.is_empty() {
            return Err("no disk images, archives or programs in it".into());
        }
        device::export(opts, &files, |from, outcome| {
            match outcome {
                Outcome::Written(to, note) => {
                    written += 1;
                    let note = if note.is_empty() {
                        note
                    } else {
                        format!(" ({note})")
                    };
                    outln!("{from} -> {}{note}", to.display());
                }
                Outcome::Same(_) => same += 1,
                Outcome::LeftOut(why) => {
                    left += 1;
                    eprintln!("s64conv: left out {from}: {why}");
                }
            }
            true
        })
    });
    if let Err(e) = done {
        eprintln!("s64conv: {e}");
        return ExitCode::from(TROUBLE);
    }
    outln!(
        "for {}: {written} written, {same} there already, {left} left out",
        opts.device.name()
    );
    match (left, written + same) {
        (0, _) => ExitCode::SUCCESS,
        (_, 0) => ExitCode::from(TROUBLE),
        _ => ExitCode::FAILURE,
    }
}

/// An address as it's usually written: `49152`, `$C000` or `0xC000`.
fn parse_address(s: &str) -> Option<u16> {
    match s.strip_prefix('$').or_else(|| s.strip_prefix("0x")) {
        Some(hex) => u16::from_str_radix(hex, 16).ok(),
        None => s.parse().ok(),
    }
}

/// Make a cartridge of `input`'s program: the one named, or its only one.
fn cartridge(
    input: &Path,
    output: &Path,
    program: Option<&str>,
    start: Option<u16>,
    force: bool,
) -> ExitCode {
    let made = one_program(input, program).and_then(|(name, prg)| {
        let c = sector64::cartridge::make(&name, &prg, start)
            .map_err(|e| format!("can't make a cartridge of \"{name}\": {e}"))?;
        if output.exists() && !force {
            return Err(format!(
                "{} already exists (--force replaces it)",
                output.display()
            ));
        }
        sector64::savefile::save(output, &c.crt)
            .map_err(|e| format!("cannot write {}: {e}", output.display()))?;
        Ok((name, c))
    });
    match made {
        Ok((name, c)) => {
            outln!(
                "wrote {}: \"{name}\" in {} {}K cartridge, {}",
                output.display(),
                if c.kib == 8 { "an" } else { "a" },
                c.kib,
                c.start
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("s64conv: {e}");
            ExitCode::from(TROUBLE)
        }
    }
}

/// `--easyflash`: a cartridge with a menu of the inputs' programs, or of the
/// ones named, in the order given. The last argument is the output.
fn easyflash_of(
    args: &[std::ffi::OsString],
    wanted: &[String],
    recursive: bool,
    force: bool,
) -> ExitCode {
    let Some((output, inputs)) = args.split_last().filter(|(_, i)| !i.is_empty()) else {
        eprintln!("{USAGE}");
        return ExitCode::from(TROUBLE);
    };
    let output = Path::new(output);
    let made = (|| {
        let is_crt = output
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("crt"));
        if !is_crt {
            return Err(format!("{}: the output must end in .crt", output.display()));
        }
        if output.exists() && !force {
            return Err(format!(
                "{} already exists (--force replaces it)",
                output.display()
            ));
        }
        let mut programs = Vec::new();
        let mut skipped = Vec::new();
        for input in common::expand_program_inputs(inputs, recursive)? {
            for f in program_files(&input)? {
                match f.data {
                    Ok(data) => programs.push((f.name, data)),
                    Err(e) => skipped.push((f.name, e.to_string())),
                }
            }
        }
        if !wanted.is_empty() {
            let mut picked = Vec::new();
            for w in wanted {
                let found = programs.iter().find(|(n, _)| n.eq_ignore_ascii_case(w));
                picked.push(found.cloned().ok_or(format!("no program called \"{w}\""))?);
            }
            programs = picked;
            skipped.clear();
        }
        let title = output
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().to_uppercase());
        let mut c = sector64::easyflash::make(&title, &programs)?;
        skipped.append(&mut c.skipped);
        c.skipped = skipped;
        sector64::savefile::save(output, &c.crt)
            .map_err(|e| format!("cannot write {}: {e}", output.display()))?;
        Ok(c)
    })();
    let c = match made {
        Ok(c) => c,
        Err(e) => {
            eprintln!("s64conv: {e}");
            return ExitCode::from(TROUBLE);
        }
    };
    for (name, why) in &c.skipped {
        eprintln!("s64conv: left out \"{name}\": {why}");
    }
    let (n, left) = (c.programs.len(), c.skipped.len());
    outln!(
        "wrote {}: {n} program{} in an EasyFlash cartridge, {} of its 64 banks{}",
        output.display(),
        if n == 1 { "" } else { "s" },
        c.banks,
        if left == 0 {
            String::new()
        } else {
            format!(", {left} left out")
        }
    );
    if left == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The programs in a `.prg`, a disk or an archive. Archives that record no
/// types hold programs, as everywhere here.
fn program_files(input: &Path) -> Result<Vec<sector64::listing::ListedFile>, String> {
    let files = match common::lone_prg(input)? {
        Some(file) => vec![file],
        None => common::load_any(input)?.files()?,
    };
    Ok(files
        .into_iter()
        .filter(|f| matches!(f.kind, "prg" | ""))
        .collect())
}

/// The program called `wanted` in `input`, or its only one: name and bytes.
fn one_program(input: &Path, wanted: Option<&str>) -> Result<(String, Vec<u8>), String> {
    let programs = program_files(input)?;
    let shown = input.display();
    let at = match wanted {
        Some(w) => programs
            .iter()
            .position(|f| f.name.eq_ignore_ascii_case(w))
            .ok_or_else(|| format!("{shown}: no program called \"{w}\" in it"))?,
        None if programs.len() == 1 => 0,
        None if programs.is_empty() => return Err(format!("{shown}: no programs in it")),
        None => {
            return Err(format!(
                "{shown}: {} programs in it, and a cartridge holds one: name it with --program, or \
                 make an --easyflash of them all",
                programs.len()
            ))
        }
    };
    let file = programs.into_iter().nth(at).ok_or("no such program")?;
    match file.data {
        Ok(data) => Ok((file.name, data)),
        Err(e) => Err(format!("{shown}: \"{}\": {e}", file.name)),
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
    if fmt == "crt" {
        eprintln!("s64conv: a cartridge holds one program: make each with its own command, or an --easyflash of them all");
        return ExitCode::from(TROUBLE);
    }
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
        let stem = input
            .file_stem()
            .unwrap_or(input.as_os_str())
            .to_string_lossy();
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
            eprintln!(
                "s64conv: {} already exists (--force replaces it)",
                output.display()
            );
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
        if let Err(e) = sector64::savefile::save(&output, &converted.bytes) {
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
