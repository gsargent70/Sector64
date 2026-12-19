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
        let last = p.file_name().map(|n| n.to_string_lossy().into_owned());
        if p.is_dir() {
            let before = out.len();
            sector64::anyfile::walk(&p, recursive, &keep, &mut out)?;
            if out.len() == before {
                return Err(format!("{}: no {what} in it", p.display()));
            }
        } else if let Some(pat) =
            last.filter(|n| !p.exists() && (n.contains('*') || n.contains('?')))
        {
            let dir = match p.parent() {
                Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
                _ => PathBuf::from("."),
            };
            let mut found: Vec<PathBuf> = std::fs::read_dir(&dir)
                .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
                .flatten()
                .filter(|e| wildcard(&pat, &e.file_name().to_string_lossy()))
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .collect();
            if found.is_empty() {
                return Err(format!("{}: no files match", p.display()));
            }
            found.sort_by_key(|p| p.to_string_lossy().to_lowercase());
            out.extend(found);
        } else {
            out.push(p);
        }
    }
    Ok(out)
}

/// Whether `name` matches `pattern`, where `*` is any run of characters and
/// `?` any one, letters in either case (as Windows matches).
fn wildcard(pattern: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (
        pattern.to_lowercase().chars().collect(),
        name.to_lowercase().chars().collect(),
    );
    let (mut pi, mut ni, mut star, mut mark) = (0, 0, None, 0);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}
