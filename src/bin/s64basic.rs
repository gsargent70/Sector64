//! `s64basic` — turn a BASIC program's text into a runnable PRG.
//!
//! Usage: `s64basic [--dialect=v2|3.5|4.0|7.0|simons] [--load=HEX]
//! [--renumber=START,STEP] [--keep-code <prg file>] <text> <out.prg>`
//!
//! The text is one program line per line, as `s64extract --list` or VICE's
//! `petcat` writes it. The dialect is V2 unless given; the load address is
//! the dialect's usual one ($0801; $1001 for BASIC 3.5, $0401 for 4.0, $1C01
//! for 7.0) unless given or named in a petcat heading. Problems are reported by line and nothing is
//! written.
//!
//! `--renumber=START,STEP` gives the lines new numbers (in tens when there's
//! no step) and changes the `GOTO`s to match. `--keep-code <prg>` puts the
//! machine code that follows the BASIC in another program after this one, at
//! the address it had there: for changing the BASIC part of such a program.

#[macro_use]
mod common;

use std::process::ExitCode;

use sector64::tokenize::tokenize;
use sector64::BasicDialect;

const ABOUT: &str = "turn BASIC text into a program";

const USAGE: &str = "usage: s64basic [--dialect=v2|3.5|4.0|7.0|simons] [--load=HEX] [--renumber=START,STEP] [--keep-code <prg file>] <text> <out.prg>";

fn main() -> ExitCode {
    common::help_and_version("s64basic", ABOUT, USAGE);
    let mut dialect = BasicDialect::V2;
    let mut load = None;
    let mut numbering = None;
    let mut keep = None;
    let mut positional = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let Some(opt) = arg.to_str().filter(|a| a.starts_with("--")) else {
            positional.push(arg);
            continue;
        };
        if let Some(d) = opt.strip_prefix("--dialect=") {
            dialect = match BasicDialect::parse(d) {
                Some(d) => d,
                None => {
                    eprintln!(
                        "s64basic: unknown dialect \"{d}\" (use v2, 3.5, 4.0, 7.0 or simons)"
                    );
                    return ExitCode::from(2);
                }
            };
        } else if let Some(hex) = opt.strip_prefix("--load=") {
            let digits = hex.trim_start_matches('$').trim_start_matches("0x");
            match u16::from_str_radix(digits, 16) {
                Ok(a) => load = Some(a),
                Err(_) => {
                    eprintln!("s64basic: \"{hex}\" isn't a hex address");
                    return ExitCode::from(2);
                }
            }
        } else if let Some(n) = opt.strip_prefix("--renumber=") {
            let (start, step) = n.split_once(',').unwrap_or((n, "10"));
            match (start.parse::<u16>(), step.parse::<u16>()) {
                (Ok(start), Ok(step)) => numbering = Some((start, step)),
                _ => {
                    eprintln!("s64basic: \"{n}\" isn't a first line number, or one and a step (100 or 100,5)");
                    return ExitCode::from(2);
                }
            }
        } else if opt == "--keep-code" {
            let Some(prg) = args.next() else {
                eprintln!("s64basic: --keep-code needs a program to take the code from\n{USAGE}");
                return ExitCode::from(2);
            };
            keep = Some(std::path::PathBuf::from(prg));
        } else {
            eprintln!("s64basic: unknown option {opt}\n{USAGE}");
            return ExitCode::from(2);
        }
    }
    let [path, out] = &positional[..] else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };

    let shown = path.to_string_lossy();
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("s64basic: cannot read {shown}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let t = match tokenize(&String::from_utf8_lossy(&bytes), dialect, load) {
        Ok(t) => t,
        Err(problems) => {
            for p in problems {
                eprintln!("s64basic: {shown}: {p}");
            }
            return ExitCode::FAILURE;
        }
    };
    for w in &t.warnings {
        eprintln!("s64basic: {shown}: warning: {w}");
    }
    let mut prg = t.prg;
    let mut notes = String::new();
    if let Some((start, step)) = numbering {
        match sector64::renumber::renumber(&prg, dialect, start, step) {
            Ok(r) => {
                for u in &r.unresolved {
                    eprintln!("s64basic: {shown}: warning: {u}");
                }
                notes += &format!(", renumbered from {start} in steps of {step}");
                prg = r.prg;
            }
            Err(e) => {
                eprintln!("s64basic: {shown}: can't renumber: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    if let Some(from) = keep {
        let from_path = from;
        let from = from_path.to_string_lossy();
        let other = match std::fs::read(&from_path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("s64basic: cannot read {from}: {e}");
                return ExitCode::FAILURE;
            }
        };
        let Some((address, code)) = sector64::basic::tail(&other) else {
            eprintln!(
                "s64basic: {from} has nothing after its BASIC to keep (or isn't a BASIC program)"
            );
            return ExitCode::FAILURE;
        };
        match sector64::basic::with_tail(&prg, address, code) {
            Ok(whole) => {
                notes += &format!(", with {} bytes from {from} at ${address:04X}", code.len());
                prg = whole;
            }
            Err(over) => {
                eprintln!(
                    "s64basic: {shown}: the BASIC is {over} byte{} too long: what follows it in {from} has to stay at ${address:04X}",
                    if over == 1 { "" } else { "s" }
                );
                return ExitCode::FAILURE;
            }
        }
    }
    if let Err(e) = sector64::savefile::save(out.as_ref(), &prg) {
        eprintln!("s64basic: cannot write {}: {e}", out.to_string_lossy());
        return ExitCode::FAILURE;
    }
    outln!(
        "wrote {} ({} line{}, {} bytes, {}, loads at ${:04X}{notes})",
        out.to_string_lossy(),
        t.lines,
        if t.lines == 1 { "" } else { "s" },
        prg.len(),
        dialect.name(),
        t.load_address
    );
    ExitCode::SUCCESS
}
