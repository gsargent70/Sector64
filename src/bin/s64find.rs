//! `s64find` — search the files of disks and archives for text or bytes.
//!
//! ```text
//! s64find [--hex] [-l] [--max N] [--json] [-r] <pattern> <disk, archive or folder>...
//! ```
//!
//! Text matches the way a C64 shows it: letters in either case, whichever
//! character set wrote them, and a file whose name contains the text is
//! listed too. `--hex` takes bytes such as `A9 00 8D`, with `??` for any
//! byte. Each file with a match gets a line with its offsets (and, on a
//! disk, the track and sector of the first); `-l` prints only the names,
//! and `--json` prints the matches as JSON instead. A folder stands for the
//! disks and archives in it (`-r`: in its folders too).
//!
//! Exit status, like `grep`: 0 when something matched, 1 when nothing did,
//! 2 on an error.

#[macro_use]
mod common;

use std::path::Path;
use std::process::ExitCode;

use common::Loaded;
use sector64::search::{block_of_offset, Pattern};

const ABOUT: &str = "search disks and archives for text or bytes";

const USAGE: &str =
    "usage: s64find [--hex] [-l] [--max N] [--json] [-r] <pattern> <disk, archive or folder>...";

const TROUBLE: u8 = 2;

/// One file that matched.
struct Hit {
    /// The disk or archive, as given.
    input: String,
    name: String,
    kind: &'static str,
    /// The pattern is in the file's name (text searches only).
    in_name: bool,
    /// Where it matches, the first `--max`.
    offsets: Vec<usize>,
    /// How many times it matches in all.
    total: usize,
    /// On a disk: the track, sector and byte of the first match.
    block: Option<(u8, u8, usize)>,
}

fn main() -> ExitCode {
    common::help_and_version("s64find", ABOUT, USAGE);
    let (mut hex, mut names_only, mut json, mut max) = (false, false, false, 8usize);
    let mut recursive = false;
    let mut positional = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--hex") => hex = true,
            Some("-l") => names_only = true,
            Some("-r" | "--recursive") if positional.is_empty() => recursive = true,
            Some("--json") => json = true,
            Some("--max") => match args.next().and_then(|n| n.to_str()?.parse().ok()) {
                Some(n) if n > 0 => max = n,
                _ => {
                    eprintln!("s64find: --max takes a number of offsets, 1 or more\n{USAGE}");
                    return ExitCode::from(TROUBLE);
                }
            },
            Some(o) if o.starts_with('-') && o.len() > 1 && positional.is_empty() => {
                eprintln!("s64find: unknown option {o}\n{USAGE}");
                return ExitCode::from(TROUBLE);
            }
            _ => positional.push(arg),
        }
    }
    let Some((query, inputs)) = positional
        .split_first()
        .filter(|(_, rest)| !rest.is_empty())
    else {
        eprintln!("{USAGE}");
        return ExitCode::from(TROUBLE);
    };
    let query = query.to_string_lossy();
    let pattern = if hex {
        Pattern::hex(&query)
    } else {
        Pattern::text(&query)
    };
    let pattern = match pattern {
        Ok(p) => p,
        Err(e) => {
            eprintln!("s64find: {e}");
            return ExitCode::from(TROUBLE);
        }
    };
    let inputs = match common::expand_inputs(inputs, recursive) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("s64find: {e}");
            return ExitCode::from(TROUBLE);
        }
    };
    let (mut hits, mut trouble) = (Vec::new(), false);
    for input in &inputs {
        let path = Path::new(input);
        match common::load_any(path) {
            Ok(loaded) => hits.extend(search(&pattern, hex, max, path, loaded)),
            Err(e) => {
                eprintln!("s64find: {e}");
                trouble = true;
            }
        }
    }
    if json {
        outln!("{}", json_report(&query, hex, &hits).render());
    } else {
        for h in &hits {
            outln!("{}", text_line(h, names_only));
        }
    }
    if trouble {
        ExitCode::from(TROUBLE)
    } else if !hits.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Search one disk or archive: the files that match.
fn search(pattern: &Pattern, hex: bool, max: usize, path: &Path, loaded: Loaded) -> Vec<Hit> {
    let shown = path.display().to_string();
    // On a disk, a match's offset maps to the block that holds it.
    let (files, chains) = match loaded {
        Loaded::Disk(disk) => {
            let chains = disk.block_map().chains;
            match sector64::listing::disk_files(&disk) {
                Ok(files) => (files, chains),
                Err(e) => {
                    eprintln!("s64find: {shown}: {e}");
                    return Vec::new();
                }
            }
        }
        Loaded::Archive(_, _, files) => (files, Vec::new()),
    };
    let mut hits = Vec::new();
    for (i, f) in files.iter().enumerate() {
        let in_name = !hex && pattern.in_name(&f.name);
        let data = match &f.data {
            Ok(d) => d,
            Err(e) => {
                eprintln!("s64find: {shown}: \"{}\" can't be read: {e}", f.name);
                continue;
            }
        };
        let offsets = pattern.find(data, max);
        if offsets.is_empty() && !in_name {
            continue;
        }
        let total = if offsets.len() < max {
            offsets.len()
        } else {
            pattern.count(data)
        };
        let block = offsets.first().and_then(|&first| {
            chains
                .get(i)
                .and_then(|c| block_of_offset(c, data.len(), first))
        });
        hits.push(Hit {
            input: shown.clone(),
            name: f.name.clone(),
            kind: f.kind,
            in_name,
            offsets,
            total,
            block,
        });
    }
    hits
}

/// A match as a line of text.
fn text_line(h: &Hit, names_only: bool) -> String {
    let quoted = format!("\"{}\"", h.name);
    if names_only {
        return format!("{}: {quoted}", h.input);
    }
    let mut line = format!("{}: {quoted:<18} {:<3}", h.input, h.kind);
    if h.in_name {
        line += "  name";
    }
    if !h.offsets.is_empty() {
        let list: Vec<String> = h.offsets.iter().map(|o| format!("${o:04X}")).collect();
        let more = if h.total > h.offsets.len() {
            format!(" (+{} more)", h.total - h.offsets.len())
        } else {
            String::new()
        };
        let matches = if h.total == 1 { "match" } else { "matches" };
        line += &format!("  {} {matches} at {}{more}", h.total, list.join(" "));
        if let Some((t, s, at)) = h.block {
            line += &format!("; first in track {t}, sector {s}, byte {at}");
        }
    }
    line
}

/// The matches as JSON.
fn json_report(query: &str, hex: bool, hits: &[Hit]) -> common::Json {
    use common::Json;
    let files = hits
        .iter()
        .map(|h| {
            Json::Obj(vec![
                ("input", Json::str(&h.input)),
                ("name", Json::str(&h.name)),
                ("type", Json::str(h.kind)),
                ("in_name", Json::Bool(h.in_name)),
                ("matches", Json::num(h.total)),
                (
                    "offsets",
                    Json::Arr(h.offsets.iter().map(|&o| Json::num(o)).collect()),
                ),
                (
                    "first_block",
                    Json::opt(h.block, |(t, s, b)| {
                        Json::Obj(vec![
                            ("track", Json::num(t)),
                            ("sector", Json::num(s)),
                            ("byte", Json::num(b)),
                        ])
                    }),
                ),
            ])
        })
        .collect();
    Json::Obj(vec![
        ("pattern", Json::str(query)),
        ("hex", Json::Bool(hex)),
        ("files", Json::Arr(files)),
    ])
}
