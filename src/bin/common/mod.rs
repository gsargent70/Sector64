//! Shared output helpers for the command-line tools.
//!
//! `println!` panics when stdout is a pipe whose reader has gone away (e.g.
//! `s64ls disk.d64 | head -1`). The tools instead stop quietly with status 0
//! in that case, as a normal Unix tool killed by SIGPIPE would appear to the
//! user, without needing `unsafe` signal handling. Any other stdout error is
//! reported on stderr with status 1.
//!
//! Cargo only builds `src/bin/*.rs` and `src/bin/*/main.rs` as binaries, so
//! this directory module is shared, not a tool of its own.

#![allow(dead_code)] // not every tool uses every helper

use std::io::{self, Write};

/// `println!` that treats a closed stdout pipe as a quiet, successful exit.
#[allow(unused_macros)] // not every tool prints text
macro_rules! outln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        if let Err(e) = writeln!(std::io::stdout(), $($arg)*) {
            $crate::common::stdout_failed(e)
        }
    }};
}

/// The flags every tool takes as its first argument: `-h`/`--help` prints
/// what the tool is for and its usage, `-V`/`--version` its version, and the
/// tool exits 0. Any other first argument is the tool's own to handle.
pub fn help_and_version(tool: &str, about: &str, usage: &str) {
    match std::env::args_os().nth(1).as_ref().and_then(|a| a.to_str()) {
        Some("-h" | "--help") => {
            outln!("{tool} — {about}\n\n{usage}\n\nSee man {tool}, or CLI.md.");
            std::process::exit(0);
        }
        Some("-V" | "--version") => {
            outln!("{tool} {}", env!("CARGO_PKG_VERSION"));
            std::process::exit(0);
        }
        _ => {}
    }
}

/// Write raw bytes (an extracted file) to stdout, with the same handling.
pub fn write_stdout(data: &[u8]) {
    let mut out = io::stdout().lock();
    if let Err(e) = out.write_all(data).and_then(|()| out.flush()) {
        stdout_failed(e)
    }
}

/// End the process after a failed stdout write.
pub fn stdout_failed(e: io::Error) -> ! {
    if is_broken_pipe(&e) {
        std::process::exit(0);
    }
    let tool = std::env::args()
        .next()
        .as_deref()
        .and_then(|a| {
            std::path::Path::new(a)
                .file_stem()?
                .to_str()
                .map(String::from)
        })
        .unwrap_or_else(|| "sector64".into());
    eprintln!("{tool}: cannot write to stdout: {e}");
    std::process::exit(1);
}

fn is_broken_pipe(e: &io::Error) -> bool {
    // Windows reports a closed pipe as ERROR_NO_DATA (232), which std maps to
    // BrokenPipe, or sometimes ERROR_PIPE_NOT_CONNECTED (233), which it doesn't.
    e.kind() == io::ErrorKind::BrokenPipe
        || (cfg!(windows) && matches!(e.raw_os_error(), Some(232 | 233)))
}

#[allow(unused_imports)]
pub use sector64::anyfile::{load_any, lone_prg, Loaded};

/// The partition `--partition=N` asked for (0: none). One per run, so it's
/// kept here instead of being handed to every function that loads a disk.
#[allow(dead_code)]
static PARTITION: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Take `arg` if it's `--partition=N`: `None` when it's something else,
/// and an error when N isn't a partition number.
#[allow(dead_code)]
pub fn partition_option(arg: &str) -> Option<Result<(), String>> {
    let n = arg.strip_prefix("--partition=")?;
    Some(match n.parse::<u8>() {
        Ok(n @ 1..=254) => {
            PARTITION.store(n, std::sync::atomic::Ordering::Relaxed);
            Ok(())
        }
        _ => Err(format!(
            "--partition takes a number from 1 to 254, not '{n}'"
        )),
    })
}

/// `disk`, or the partition of its image that `--partition=N` asked for.
#[allow(dead_code)]
pub fn chosen_partition(disk: sector64::Disk, shown: &str) -> Result<sector64::Disk, String> {
    match PARTITION.load(std::sync::atomic::Ordering::Relaxed) {
        0 => Ok(disk),
        _ if disk.partition().is_none() => Err(format!(
            "{shown}: --partition is for CMD images with partitions (D1M, D2M, D4M, DHD)"
        )),
        n => disk.open_partition(n).map_err(|e| format!("{shown}: {e}")),
    }
}

/// [`load_any`], then [`chosen_partition`] for a disk.
#[allow(dead_code)]
pub fn load_chosen(path: &std::path::Path) -> Result<Loaded, String> {
    match load_any(path)? {
        Loaded::Disk(d) => chosen_partition(d, &path.display().to_string()).map(Loaded::Disk),
        other => Ok(other),
    }
}

/// A JSON value, for the tools' `--json` output. The core library has no
/// dependencies, so this is a small writer of its own.
pub enum Json {
    Null,
    Bool(bool),
    Num(i64),
    Str(String),
    Arr(Vec<Json>),
    /// An object, its keys in the order given.
    Obj(Vec<(&'static str, Json)>),
}

impl Json {
    /// A string value.
    pub fn str(s: impl Into<String>) -> Json {
        Json::Str(s.into())
    }

    /// A number value.
    pub fn num(n: impl TryInto<i64>) -> Json {
        n.try_into().map_or(Json::Null, Json::Num)
    }

    /// `v` as a value, or `null`.
    pub fn opt<T>(v: Option<T>, f: impl FnOnce(T) -> Json) -> Json {
        v.map_or(Json::Null, f)
    }

    /// The value as JSON text, indented two spaces a level.
    pub fn render(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, 0);
        out
    }

    fn write(&self, out: &mut String, depth: usize) {
        let pad = |out: &mut String, d: usize| {
            out.push('\n');
            out.push_str(&"  ".repeat(d));
        };
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) => out.push_str(&n.to_string()),
            Json::Str(s) => write_json_str(out, s),
            Json::Arr(items) if items.is_empty() => out.push_str("[]"),
            Json::Obj(items) if items.is_empty() => out.push_str("{}"),
            Json::Arr(items) => {
                out.push('[');
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    pad(out, depth + 1);
                    v.write(out, depth + 1);
                }
                pad(out, depth);
                out.push(']');
            }
            Json::Obj(items) => {
                out.push('{');
                for (i, (k, v)) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    pad(out, depth + 1);
                    write_json_str(out, k);
                    out.push_str(": ");
                    v.write(out, depth + 1);
                }
                pad(out, depth);
                out.push('}');
            }
        }
    }
}

/// `s` as a JSON string: quotes, backslashes and control characters
/// escaped; everything else as UTF-8.
fn write_json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Bytes as upper-case hex with no spaces ("48454C4C4F").
pub fn hex_string(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

/// The inputs a tool was given, expanded (CLI-11): a folder stands for the
/// disk images and archives in it (by their names), in name order, and with
/// `recursive` those in its folders too; a name with `*` or `?` in its last
/// part (as a Windows shell leaves it) stands for the files it matches.
/// Anything else is taken as given. A folder or pattern with nothing in it
/// is an error, named.
#[allow(dead_code)]
pub fn expand_inputs(
    args: &[std::ffi::OsString],
    recursive: bool,
) -> Result<Vec<std::path::PathBuf>, String> {
    expand(
        args,
        recursive,
        sector64::listing::opens,
        "disk images or archives",
    )
}

/// As [`expand_inputs`], but a folder stands for the disk images in it
/// only (CLI-13: `s64val` checks disks, and the archives in a collection
/// made every folder fail). Files named or matched are still taken as
/// given.
#[allow(dead_code)]
pub fn expand_disk_inputs(
    args: &[std::ffi::OsString],
    recursive: bool,
) -> Result<Vec<std::path::PathBuf>, String> {
    expand(
        args,
        recursive,
        sector64::listing::is_disk_image,
        "disk images",
    )
}

/// As [`expand_inputs`], but a folder's `.prg` files count too.
#[allow(dead_code)]
pub fn expand_program_inputs(
    args: &[std::ffi::OsString],
    recursive: bool,
) -> Result<Vec<std::path::PathBuf>, String> {
    let keep = |name: &str| {
        name.to_ascii_lowercase().ends_with(".prg") || sector64::listing::opens(name)
    };
    expand(args, recursive, keep, "programs, disk images or archives")
}

/// As [`expand_inputs`], but a folder stands for every file in it (hidden
/// ones aside): a DAT can list anything.
#[allow(dead_code)]
pub fn expand_all_inputs(
    args: &[std::ffi::OsString],
    recursive: bool,
) -> Result<Vec<std::path::PathBuf>, String> {
    expand(args, recursive, |_| true, "files")
}

#[allow(dead_code)]
fn expand(
    args: &[std::ffi::OsString],
    recursive: bool,
    keep: fn(&str) -> bool,
    what: &str,
) -> Result<Vec<std::path::PathBuf>, String> {
    use std::path::PathBuf;
    let mut out = Vec::new();
    for arg in args {
        let p = PathBuf::from(arg);
        if p.is_dir() {
            let before = out.len();
            sector64::anyfile::walk(&p, recursive, &keep, &mut out)?;
            if out.len() == before {
                return Err(format!("{}: no {what} in it", p.display()));
            }
        } else if let Some(found) = matches(&p) {
            out.extend(found?);
        } else {
            out.push(p);
        }
    }
    Ok(out)
}

/// Inputs with each name holding `*` or `?` replaced by the files it
/// matches. Folders are kept, for a tool that looks in them itself.
#[allow(dead_code)]
pub fn expand_patterns(args: &[std::ffi::OsString]) -> Result<Vec<std::path::PathBuf>, String> {
    let mut out = Vec::new();
    for arg in args {
        let p = std::path::PathBuf::from(arg);
        match matches(&p) {
            Some(found) => out.extend(found?),
            None => out.push(p),
        }
    }
    Ok(out)
}

/// The files a path with `*` or `?` in its last part matches, in name
/// order; `None` when it's no pattern, or there's a file of that very name.
#[allow(dead_code)]
fn matches(p: &std::path::Path) -> Option<Result<Vec<std::path::PathBuf>, String>> {
    let pat = p.file_name()?.to_string_lossy().into_owned();
    if !pat.contains(['*', '?']) || p.exists() {
        return None;
    }
    let dir = match p.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => std::path::Path::new("."),
    };
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => return Some(Err(format!("cannot read {}: {e}", dir.display()))),
    };
    let mut found: Vec<_> = entries
        .flatten()
        .filter(|e| sector64::anyfile::wildcard(&pat, &e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    if found.is_empty() {
        return Some(Err(format!("{}: no files match", p.display())));
    }
    found.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    Some(Ok(found))
}
