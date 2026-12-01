//! `s64tap` — summarise a Commodore **TAP** datasette image.
//!
//! Usage: `s64tap <file.tap>`
//!
//! Prints the header and pulse-stream statistics. A TAP records raw tape
//! pulses, not files: the bit encoding is loader-specific (most commercial
//! tapes use custom turbo loaders), so there is no general file extraction.

#[macro_use]
mod common;

use std::process::ExitCode;

use sector64::parse_tap;

const ABOUT: &str = "summarise a TAP tape image";
const USAGE: &str = "usage: s64tap <file.tap>";

fn main() -> ExitCode {
    common::help_and_version("s64tap", ABOUT, USAGE);
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("s64tap: cannot read {path}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let tap = match parse_tap(&bytes) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("s64tap: {e}");
            return ExitCode::FAILURE;
        }
    };

    let platform = match tap.platform {
        0 => "C64",
        1 => "VIC-20",
        2 => "C16/plus4",
        _ => "unknown",
    };
    let video = match tap.video {
        0 => "PAL",
        1 => "NTSC",
        2 => "old NTSC",
        _ => "unknown",
    };
    outln!("version:   {}", tap.version);
    outln!("platform:  {platform}");
    outln!("video:     {video}");
    outln!("pulses:    {}", tap.pulses.len());
    outln!("cycles:    {}", tap.total_cycles());
    outln!("duration:  {:.1} s", tap.duration_secs());
    let found = sector64::tapdecode::tape_files(&tap);
    for f in &found.files {
        let kind = match f.kind {
            1 => "BASIC",
            3 => "machine code",
            _ => "data",
        };
        let what = match &f.data {
            Ok(d) => format!("{} bytes", d.len() - 2),
            Err(e) => format!("can't be read: {e}"),
        };
        outln!(
            "file:      \"{}\" {kind}, ${:04X}-${:04X}, {what}",
            f.name,
            f.start,
            f.end
        );
    }
    if found.files.is_empty() {
        outln!("files:     none in the C64's own tape format");
    }
    ExitCode::SUCCESS
}
