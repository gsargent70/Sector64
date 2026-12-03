//! `s64cmp` — compare two disks or archives, file by file.
//!
//! Usage: `s64cmp [--all] [--bytes] [--json] <left> <right>`
//!
//! Each side can be any disk image or archive Sector64 reads. Files are
//! matched by name; the ones that differ, or are on only one side, are
//! listed (`--all` lists the matching ones too), then a summary line.
//! `--bytes` shows the bytes that differ, side by side in hex. Like
//! `cmp` and `diff`, it exits with 0 when the two hold the same files, 1
//! when they don't, and 2 when they couldn't be compared.

#[macro_use]
mod common;

use std::path::Path;
use std::process::ExitCode;

use sector64::compare::{bytes_differing, compare, hex_diff, hex_diff_text, summarize, Item, Status};
use sector64::listing::ListedFile;

const ABOUT: &str = "compare two disks or archives";

const USAGE: &str = "usage: s64cmp [--all] [--bytes] [--json] <left> <right>";

/// Couldn't compare: bad arguments, or a file that can't be read.
const TROUBLE: u8 = 2;

fn main() -> ExitCode {
    common::help_and_version("s64cmp", ABOUT, USAGE);
    let (mut all, mut json, mut bytes) = (false, false, false);
    let mut positional = Vec::new();
    for arg in std::env::args_os().skip(1) {
        match arg.to_str().filter(|a| a.starts_with("--")) {
            Some("--all") => all = true,
            Some("--json") => json = true,
            Some("--bytes") => bytes = true,
            Some(o) => {
                eprintln!("s64cmp: unknown option {o}\n{USAGE}");
                return ExitCode::from(TROUBLE);
            }
            None => positional.push(arg),
        }
    }
    let [left, right] = &positional[..] else {
        eprintln!("{USAGE}");
        return ExitCode::from(TROUBLE);
    };
    if bytes && json {
        eprintln!("s64cmp: --bytes is for reading; --json gives each file's differing byte count");
        return ExitCode::from(TROUBLE);
    }
    let mut sides = Vec::with_capacity(2);
    for path in [left, right] {
        match load(Path::new(path)) {
            Ok(files) => sides.push(files),
            Err(e) => {
                eprintln!("s64cmp: {e}");
                return ExitCode::from(TROUBLE);
            }
        }
    }
    let (left, right) = (&sides[0], &sides[1]);
    let rows = compare(&items(left), &items(right));
    let summary = summarize(&rows);
    if json {
        outln!("{}", json_report(&rows, left, right, &summary).render());
    } else {
        for row in &rows {
            if row.status == Status::Same && !all {
                continue;
            }
            let l = row.left.map(|i| &left[i]);
            let r = row.right.map(|i| &right[i]);
            let quoted = format!("\"{}\"", row.name);
            outln!(
                "{} {quoted:<18} {:>8} {:>8}  {}",
                row.status.mark(),
                size(l),
                size(r),
                row.status.describe([l.map(|f| f.kind), r.map(|f| f.kind)])
            );
            if let (true, Status::Differs(d), Some(a), Some(b)) =
                (bytes, row.status, data(l), data(r))
            {
                if d.first.is_some() {
                    outln!(
                        "  {} byte(s) differ:\n{}",
                        bytes_differing(a, b),
                        indent(&hex_diff_text(&hex_diff(a, b, 1)))
                    );
                }
            }
        }
        outln!("{summary}");
    }
    if summary.identical() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The comparison as JSON: every row (same ones too), with each side's type
/// and size, and the counts.
fn json_report(
    rows: &[sector64::compare::Row],
    left: &[ListedFile],
    right: &[ListedFile],
    summary: &sector64::compare::Summary,
) -> common::Json {
    use common::Json;
    let side = |f: Option<&ListedFile>| {
        Json::opt(f, |f| {
            Json::Obj(vec![
                ("type", Json::str(f.kind)),
                (
                    "size",
                    Json::opt(f.data.as_ref().ok(), |d| Json::num(d.len())),
                ),
            ])
        })
    };
    let files = rows
        .iter()
        .map(|row| {
            let (l, r) = (row.left.map(|i| &left[i]), row.right.map(|i| &right[i]));
            let (status, type_differs, first) = match &row.status {
                Status::Same => ("same", false, None),
                Status::Differs(d) => ("differs", d.kind, d.first),
                Status::Unreadable => ("unreadable", false, None),
                Status::OnlyLeft => ("only_left", false, None),
                Status::OnlyRight => ("only_right", false, None),
            };
            Json::Obj(vec![
                ("name", Json::str(&row.name)),
                ("status", Json::str(status)),
                ("left", side(l)),
                ("right", side(r)),
                ("type_differs", Json::Bool(type_differs)),
                ("first_difference", Json::opt(first, Json::num)),
                (
                    "bytes_differing",
                    Json::opt(
                        first.and(data(l).zip(data(r))),
                        |(a, b)| Json::num(bytes_differing(a, b)),
                    ),
                ),
                (
                    "description",
                    Json::str(row.status.describe([l.map(|f| f.kind), r.map(|f| f.kind)])),
                ),
            ])
        })
        .collect();
    Json::Obj(vec![
        ("identical", Json::Bool(summary.identical())),
        (
            "counts",
            Json::Obj(vec![
                ("same", Json::num(summary.same)),
                ("differ", Json::num(summary.differ)),
                ("unreadable", Json::num(summary.unreadable)),
                ("only_left", Json::num(summary.only_left)),
                ("only_right", Json::num(summary.only_right)),
            ]),
        ),
        ("summary", Json::str(summary.to_string())),
        ("files", Json::Arr(files)),
    ])
}

fn items(files: &[ListedFile]) -> Vec<Item<'_>> {
    files
        .iter()
        .map(|f| Item {
            name: &f.name,
            kind: f.kind,
            data: f.data.as_deref().ok(),
        })
        .collect()
}

/// A file's bytes, if it's there and could be read.
fn data(file: Option<&ListedFile>) -> Option<&[u8]> {
    file.and_then(|f| f.data.as_deref().ok())
}

/// Text indented by four spaces, without a trailing newline.
fn indent(text: &str) -> String {
    text.lines()
        .map(|l| format!("    {l}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A file's size in bytes, `?` if it can't be read, `-` if it isn't there.
fn size(file: Option<&ListedFile>) -> String {
    match file.map(|f| &f.data) {
        Some(Ok(d)) => d.len().to_string(),
        Some(Err(_)) => "?".into(),
        None => "-".into(),
    }
}

/// The files in the disk image or archive at `path`. Any part of a Zip-Code
/// set stands for the whole set.
fn load(path: &Path) -> Result<Vec<ListedFile>, String> {
    common::load_any(path)?.files()
}
