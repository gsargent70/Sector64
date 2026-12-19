//! `s64cat` — keep a catalog of a collection: search it, find duplicates.
//!
//! ```text
//! s64cat update [--forget FOLDER] <catalog> [<folder>...]
//! s64cat find   [--json] <catalog> <name>
//! s64cat dups   [--files] [--json] <catalog>
//! s64cat list   [--json] <catalog>
//! ```
//!
//! `update` makes the catalog (a text file), or brings it up to date,
//! reading only the images that are new or changed. The others read the
//! catalog alone, so they work with the collection's drive unplugged.
//!
//! Exit status: `update` ends with 0, or 1 when some images can't be read;
//! `find` and `dups` with 0 when they found something and 1 when not; all
//! with 2 on an error.

#[macro_use]
mod common;

use std::io::{IsTerminal as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use common::Json;
use sector64::catalog::{Catalog, Found, Image};

const ABOUT: &str = "keep a catalog of a collection";

const USAGE: &str = "usage: s64cat update [--forget FOLDER] <catalog> [<folder>...]\n       \
                     s64cat find   [--json] <catalog> <name>\n       \
                     s64cat dups   [--files] [--json] <catalog>\n       \
                     s64cat list   [--json] <catalog>";

const TROUBLE: u8 = 2;

fn main() -> ExitCode {
    common::help_and_version("s64cat", ABOUT, USAGE);
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("s64cat: {e}");
            ExitCode::from(TROUBLE)
        }
    }
}

fn run() -> Result<ExitCode, String> {
    let mut args = std::env::args_os().skip(1);
    let command = args.next().ok_or(USAGE)?;
    let command = command.to_str().unwrap_or_default();
    if !["update", "find", "dups", "list"].contains(&command) {
        return Err(format!(
            "the first word is update, find, dups or list\n{USAGE}"
        ));
    }
    let (mut json, mut files, mut forget) = (false, false, Vec::new());
    let mut rest = Vec::new();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--json") if command != "update" => json = true,
            Some("--files") if command == "dups" => files = true,
            Some("--forget") if command == "update" => {
                let folder = args.next().ok_or("--forget needs a folder")?;
                forget.push(full(Path::new(&folder))?);
            }
            Some(o) if o.starts_with('-') && o.len() > 1 && rest.is_empty() => {
                return Err(format!("{command} has no option {o}\n{USAGE}"));
            }
            _ => rest.push(PathBuf::from(arg)),
        }
    }
    let (catalog, rest) = rest.split_first().ok_or(USAGE)?;
    match (command, rest) {
        ("update", folders) => update(catalog, folders, &forget),
        ("find", [name]) => {
            let cat = Catalog::load(catalog)?;
            let found = cat.find(&name.to_string_lossy());
            if json {
                let found = found.iter().map(|f| found_json(&cat, f)).collect();
                outln!("{}", Json::Obj(vec![("found", Json::Arr(found))]).render());
            } else {
                for f in &found {
                    outln!("{}", found_line(&cat, f));
                }
            }
            Ok(any(!found.is_empty()))
        }
        ("dups", []) => {
            let cat = Catalog::load(catalog)?;
            Ok(any(if files {
                same_files(&cat, json)
            } else {
                same_images(&cat, json)
            }))
        }
        ("list", []) => {
            let cat = Catalog::load(catalog)?;
            list(&cat, json);
            Ok(ExitCode::SUCCESS)
        }
        _ => Err(USAGE.into()),
    }
}

fn any(found: bool) -> ExitCode {
    if found {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// A folder's whole path, so the catalog can be updated from anywhere.
fn full(folder: &Path) -> Result<PathBuf, String> {
    // Without `.` and a last `/`, so one folder is one path.
    std::path::absolute(folder)
        .map(|p| p.components().collect())
        .map_err(|e| format!("{}: {e}", folder.display()))
}

fn update(catalog: &Path, folders: &[PathBuf], forget: &[PathBuf]) -> Result<ExitCode, String> {
    let mut cat = if catalog.exists() {
        Catalog::load(catalog)?
    } else {
        Catalog::default()
    };
    for folder in forget {
        if !cat.roots.contains(folder) {
            return Err(format!("{} isn't in this catalog", folder.display()));
        }
        cat.roots.retain(|r| r != folder);
    }
    for folder in folders {
        let folder = full(folder)?;
        if !cat.roots.contains(&folder) {
            cat.roots.push(folder);
        }
    }
    if cat.roots.is_empty() && forget.is_empty() {
        return Err(format!("say which folders to catalog\n{USAGE}"));
    }
    let shown = std::io::stderr().is_terminal();
    let (new, changes) = cat.update(|p| {
        if shown && p.total > 0 {
            eprint!("\rreading {} of {}", p.done, p.total);
            let _ = std::io::stderr().flush();
        }
        true
    })?;
    if shown && changes.read > 0 {
        eprintln!();
    }
    new.save(catalog)?;
    for why in &changes.skipped {
        eprintln!("s64cat: {why} (what was known of it is kept)");
    }
    let bad: Vec<&Image> = new.images.iter().filter(|i| i.error.is_some()).collect();
    for i in &bad {
        let why = i.error.as_deref().unwrap_or_default();
        eprintln!("s64cat: {}: {why}", i.path.display());
    }
    outln!(
        "{}: {} images, {} files ({} read, {} gone)",
        catalog.display(),
        new.images.len(),
        new.file_count(),
        changes.read,
        changes.gone
    );
    Ok(any(bad.is_empty() && changes.skipped.is_empty()))
}

/// Where a file is: its image, and the one inside that when it's a ZIP.
fn place(cat: &Catalog, f: &Found) -> String {
    let image = &cat.images[f.image];
    match f.file.map(|k| image.files[k].within.as_str()) {
        Some(within) if !within.is_empty() => format!("{} ({within})", image.path.display()),
        _ => image.path.display().to_string(),
    }
}

fn found_line(cat: &Catalog, f: &Found) -> String {
    let image = &cat.images[f.image];
    let place = place(cat, f);
    match f.file.map(|k| &image.files[k]) {
        Some(file) if file.unread() => {
            format!("{place}: \"{}\" {}, can't be read", file.name, file.kind)
        }
        Some(file) => format!("{place}: \"{}\" {} {}", file.name, file.kind, file.size),
        None if image.title.is_empty() => place,
        None => format!("{place}: disk \"{}\"", image.title),
    }
}

fn found_json(cat: &Catalog, f: &Found) -> Json {
    let image = &cat.images[f.image];
    let mut fields = vec![
        ("image", Json::str(image.path.to_string_lossy())),
        ("title", Json::str(&image.title)),
    ];
    let file = f.file.map(|k| file_json(&image.files[k]));
    fields.push(("file", file.unwrap_or(Json::Null)));
    Json::Obj(fields)
}

fn file_json(f: &sector64::catalog::File) -> Json {
    Json::Obj(vec![
        ("within", Json::str(&f.within)),
        ("name", Json::str(&f.name)),
        ("type", Json::str(&f.kind)),
        ("size", Json::num(f.size)),
        (
            "sha1",
            Json::opt((!f.unread()).then_some(&f.sha1), |s| {
                Json::str(common::hex_string(s).to_lowercase())
            }),
        ),
    ])
}

fn image_json(i: &Image, files: bool) -> Json {
    let mut fields = vec![
        ("path", Json::str(i.path.to_string_lossy())),
        ("type", Json::str(&i.label)),
        ("title", Json::str(&i.title)),
        ("size", Json::num(i.size)),
        (
            "sha1",
            Json::str(common::hex_string(&i.sha1).to_lowercase()),
        ),
        ("error", Json::opt(i.error.as_ref(), Json::str)),
    ];
    if files {
        fields.push(("files", Json::Arr(i.files.iter().map(file_json).collect())));
    }
    Json::Obj(fields)
}

/// Print the images that hold the same files; whether there were any.
fn same_images(cat: &Catalog, json: bool) -> bool {
    let groups = cat.same_images();
    if json {
        let groups = groups
            .iter()
            .map(|g| {
                Json::Arr(
                    g.iter()
                        .map(|&n| image_json(&cat.images[n], false))
                        .collect(),
                )
            })
            .collect();
        outln!(
            "{}",
            Json::Obj(vec![("images", Json::Arr(groups))]).render()
        );
    } else {
        for g in &groups {
            let first = &cat.images[g[0]];
            let files = first.files.len();
            let s = if files == 1 { "" } else { "s" };
            outln!("{} images with the same {files} file{s}:", g.len());
            for &n in g {
                let i = &cat.images[n];
                let same = n != g[0] && i.sha1 == first.sha1;
                let note = if same {
                    " (identical to the first)"
                } else {
                    ""
                };
                outln!("  {}{note}", i.path.display());
            }
        }
    }
    !groups.is_empty()
}

/// Print the files there's more than one of; whether there were any.
fn same_files(cat: &Catalog, json: bool) -> bool {
    let groups = cat.same_files();
    if json {
        let groups = groups
            .iter()
            .map(|g| Json::Arr(g.iter().map(|f| found_json(cat, f)).collect()))
            .collect();
        outln!("{}", Json::Obj(vec![("files", Json::Arr(groups))]).render());
    } else {
        for g in &groups {
            let file = |f: &Found| &cat.images[f.image].files[f.file.unwrap_or(0)];
            outln!("{} copies of {} bytes:", g.len(), file(&g[0]).size);
            for f in g {
                outln!("  {}: \"{}\" {}", place(cat, f), file(f).name, file(f).kind);
            }
        }
    }
    !groups.is_empty()
}

fn list(cat: &Catalog, json: bool) {
    if json {
        let images = cat.images.iter().map(|i| image_json(i, true)).collect();
        outln!(
            "{}",
            Json::Obj(vec![
                (
                    "folders",
                    Json::Arr(
                        cat.roots
                            .iter()
                            .map(|r| Json::str(r.to_string_lossy()))
                            .collect()
                    )
                ),
                ("images", Json::Arr(images)),
            ])
            .render()
        );
        return;
    }
    for i in &cat.images {
        let files = i.files.len();
        let s = if files == 1 { "" } else { "s" };
        let title = if i.title.is_empty() {
            String::new()
        } else {
            format!(", \"{}\"", i.title)
        };
        match &i.error {
            Some(e) => outln!("{}: can't be read: {e}", i.path.display()),
            None => outln!("{}: {}{title}, {files} file{s}", i.path.display(), i.label),
        }
    }
}
