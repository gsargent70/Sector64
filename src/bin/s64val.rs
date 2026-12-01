//! `s64val` — validate a D64 image against its BAM.
//!
//! Usage: `s64val [--map] <image>`
//!
//! Walks every file's block chain and compares it to the Block Availability
//! Map, reporting cross-linked blocks and blocks used but marked free. Exits
//! non-zero if the disk is inconsistent or structurally broken.
//!
//! With `--map`, prints a text disk map instead: every block by track and
//! sector, marked with the file (or DOS structure) that owns it, then a
//! legend. The map carries on through damage; it exits non-zero only if a
//! block is in conflict or a chain is broken.
//!
//! With `--health`, prints a health report instead: read errors from the
//! image's error table (a G64's undecodable sectors count), data on tracks
//! 36-40, lost blocks, interleave, the DOS type and block counts, then any
//! signs of copy protection. Exits non-zero if a check warns (blocks that
//! can't be read, or a broken structure).
//!
//! With `--repair`, lists what can be fixed and applies the fixes that are
//! safe (the ones the GUI's Repair starts with ticked), writing the image
//! back, or to `-o FILE`. `--all` applies every fix, including those that
//! can lose data; `--dry-run` only lists them. Exits non-zero if the disk
//! still isn't clean afterwards.
//!
//! With `--relay`, writes every file again, laid out as the drive lays out
//! a new file, and writes the image back (or to `-o FILE`; `--dry-run`
//! only lists the files that would move). Exits non-zero if the disk can't
//! be re-laid.

#[macro_use]
mod common;

use std::process::ExitCode;

use sector64::Disk;

const ABOUT: &str = "validate, repair and re-lay a disk";

const USAGE: &str =
    "usage: s64val [--map | --json] <image>\n       s64val --health [--json] <image>\n       s64val --repair [--all] [--dry-run] [--json] [-o out] <image>\n       s64val --relay [--dry-run] [-o out] <image>";

fn main() -> ExitCode {
    common::help_and_version("s64val", ABOUT, USAGE);
    let (mut map, mut json, mut health) = (false, false, false);
    let (mut repair, mut all, mut dry_run, mut relay) = (false, false, false, false);
    let mut out: Option<std::ffi::OsString> = None;
    let mut path = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--map") => map = true,
            Some("--health") => health = true,
            Some("--json") => json = true,
            Some("--repair") => repair = true,
            Some("--relay") => relay = true,
            Some("--all") => all = true,
            Some("--dry-run") => dry_run = true,
            Some("-o" | "--output") => match args.next() {
                Some(o) => out = Some(o),
                None => {
                    eprintln!("s64val: -o needs a file name\n{USAGE}");
                    return ExitCode::from(2);
                }
            },
            Some(a) if a.starts_with("--") => {
                eprintln!("s64val: unknown option {a}\n{USAGE}");
                return ExitCode::from(2);
            }
            _ if path.is_none() => path = Some(arg),
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Some(path) = path else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if map && json {
        eprintln!("s64val: --map draws a picture; it has no JSON form\n{USAGE}");
        return ExitCode::from(2);
    }
    if [map, repair, health, relay].iter().filter(|&&x| x).count() > 1 {
        eprintln!("s64val: use one of --map, --health, --repair and --relay\n{USAGE}");
        return ExitCode::from(2);
    }
    if (!(repair || relay) && (dry_run || out.is_some())) || (!repair && all) {
        eprintln!("s64val: --dry-run and -o go with --repair or --relay, --all with --repair\n{USAGE}");
        return ExitCode::from(2);
    }
    if relay && json {
        eprintln!("s64val: --relay has no JSON form\n{USAGE}");
        return ExitCode::from(2);
    }

    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("s64val: cannot read {}: {e}", path.to_string_lossy());
            return ExitCode::FAILURE;
        }
    };
    // A G64 loads as its decoded sectors; writing those back would turn the
    // file into a D64 with the wrong name.
    let is_g64 = bytes.starts_with(b"GCR-1541");
    let disk = match Disk::load(bytes) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("s64val: {e}");
            return ExitCode::FAILURE;
        }
    };

    if map {
        return print_map(&disk);
    }
    if health {
        return print_health(&disk, json);
    }
    if repair || relay {
        let target = match (&out, is_g64 && !dry_run) {
            (Some(o), _) => o.clone(),
            (None, true) => {
                eprintln!(
                    "s64val: a G64 can't be written back as it was read; \
                     give a .d64 to write to with -o"
                );
                return ExitCode::from(2);
            }
            (None, false) => path.clone(),
        };
        if relay {
            return run_relay(&disk, dry_run, &target);
        }
        return run_repair(disk, all, dry_run, json, &target);
    }

    let report = match disk.validate() {
        Ok(r) => r,
        Err(e) => {
            // A structural fault (bad link, cycle) stops the walk.
            eprintln!("s64val: structural error: {e}");
            return ExitCode::FAILURE;
        }
    };

    if json {
        use common::Json;
        let blocks = |list: &[(u8, u8)]| {
            Json::Arr(
                list.iter()
                    .map(|&(t, s)| {
                        Json::Obj(vec![("track", Json::num(t)), ("sector", Json::num(s))])
                    })
                    .collect(),
            )
        };
        let out = Json::Obj(vec![
            ("clean", Json::Bool(report.is_clean())),
            ("blocks_used", Json::num(report.blocks_used)),
            ("blocks_free", Json::num(report.blocks_free)),
            ("cross_linked", blocks(&report.cross_linked)),
            ("used_but_free", blocks(&report.used_but_free)),
        ]);
        outln!("{}", out.render());
        return if report.is_clean() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    outln!(
        "{} blocks used by files, {} free in BAM",
        report.blocks_used,
        report.blocks_free
    );
    for (t, s) in &report.cross_linked {
        outln!("  cross-linked block {t}/{s}");
    }
    for (t, s) in &report.used_but_free {
        outln!("  used but marked free in BAM: {t}/{s}");
    }

    if report.is_clean() {
        outln!("OK: no inconsistencies found.");
        ExitCode::SUCCESS
    } else {
        outln!(
            "FAIL: {} cross-linked, {} used-but-free.",
            report.cross_linked.len(),
            report.used_but_free.len()
        );
        ExitCode::FAILURE
    }
}

/// `--health`: the health report, as text or JSON.
fn print_health(disk: &Disk, json: bool) -> ExitCode {
    use sector64::health::Level;
    let report = disk.health();
    let level = |l: Level| match l {
        Level::Good => "ok",
        Level::Note => "note",
        Level::Warning => "warning",
    };
    if json {
        use common::Json;
        let strs = |v: &[String]| Json::Arr(v.iter().map(|s| Json::str(s.as_str())).collect());
        let checks = report
            .checks
            .iter()
            .map(|c| {
                Json::Obj(vec![
                    ("check", Json::str(c.title)),
                    ("level", Json::str(level(c.level))),
                    ("summary", Json::str(c.summary.as_str())),
                    ("details", strs(&c.details)),
                ])
            })
            .collect();
        let out = Json::Obj(vec![
            ("level", Json::str(level(report.worst()))),
            ("checks", Json::Arr(checks)),
            ("copy_protection", strs(&report.protection)),
        ]);
        outln!("{}", out.render());
    } else {
        if let Ok(h) = disk.header() {
            outln!("\"{}\" {}", h.name, h.id);
        }
        outln!("{}", report.to_text().trim_end());
    }
    if report.worst() == Level::Warning {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// `--map`: the header line, then the text map and its legend.
fn print_map(disk: &Disk) -> ExitCode {
    match disk.header() {
        Ok(h) => outln!("0 \"{}\" {} {}", h.name, h.id, h.dos_type),
        Err(e) => outln!("(header unreadable: {e})"),
    }
    let map = disk.block_map();
    outln!("{}", map.to_text().trim_end());
    let (.., conflict) = map.counts();
    if conflict == 0 && map.problems.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `--repair`: list the fixes, apply the chosen ones and write the image to
/// `target` (unless it's a dry run), then check the result. A fix can leave
/// more to do (a removed file's blocks are then lost), so it plans again,
/// up to a few passes, until nothing more is applied.
fn run_repair(
    mut disk: Disk,
    all: bool,
    dry_run: bool,
    json: bool,
    target: &std::ffi::OsStr,
) -> ExitCode {
    // Every fix offered, whether it was on by default (the safe ones), and
    // whether it was applied; and the notes.
    let mut fixes: Vec<(String, bool, bool)> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut applied = 0;
    for _ in 0..4 {
        let mut plan = disk.repair_plan();
        for n in &plan.notes {
            if !notes.contains(n) {
                notes.push(n.clone());
            }
        }
        let safe: Vec<bool> = plan.choices.iter().map(|c| c.apply).collect();
        if all {
            plan.choices.iter_mut().for_each(|c| c.apply = true);
        }
        let go = !dry_run && plan.choices.iter().any(|c| c.apply);
        if go {
            match disk.repair(&plan) {
                Ok(n) => applied += n,
                Err(e) => {
                    eprintln!("s64val: repair failed, nothing written: {e}");
                    return ExitCode::FAILURE;
                }
            }
        }
        for (c, safe) in plan.choices.iter().zip(safe) {
            let entry = (c.fix.to_string(), safe, go && c.apply);
            // A fix skipped again on a later pass is already listed.
            if !fixes.contains(&entry) {
                fixes.push(entry);
            }
        }
        if !go {
            break;
        }
    }
    let written = applied > 0;
    if written {
        if let Err(e) = std::fs::write(target, disk.as_bytes()) {
            eprintln!("s64val: cannot write {}: {e}", target.to_string_lossy());
            return ExitCode::FAILURE;
        }
    }
    let left = disk.repair_plan();
    let clean = left.choices.is_empty() && disk.validate().is_ok_and(|r| r.is_clean());

    if json {
        use common::Json;
        let list = fixes
            .iter()
            .map(|(fix, safe, done)| {
                Json::Obj(vec![
                    ("fix", Json::Str(fix.clone())),
                    ("safe", Json::Bool(*safe)),
                    ("applied", Json::Bool(*done)),
                ])
            })
            .collect();
        let out = Json::Obj(vec![
            ("fixes", Json::Arr(list)),
            (
                "notes",
                Json::Arr(notes.iter().map(|n| Json::Str(n.clone())).collect()),
            ),
            ("applied", Json::num(applied)),
            (
                "written",
                if written {
                    Json::Str(target.to_string_lossy().into_owned())
                } else {
                    Json::Null
                },
            ),
            ("clean", Json::Bool(clean)),
        ]);
        outln!("{}", out.render());
    } else {
        if fixes.is_empty() {
            outln!("Nothing to fix.");
        }
        for (fix, safe, done) in &fixes {
            let mark = match (done, dry_run, safe | all) {
                (true, ..) => "fixed    ",
                (false, true, true) => "would fix",
                _ => "skipped  ",
            };
            outln!("  {mark}  {fix}");
        }
        for n in &notes {
            outln!("  note       {n}");
        }
        if !all && fixes.iter().any(|(_, safe, _)| !safe) {
            outln!("Skipped fixes can lose data; add --all to apply them too.");
        }
        if written {
            outln!("Applied {applied}, wrote {}.", target.to_string_lossy());
        } else if dry_run && !fixes.is_empty() {
            outln!("Dry run: nothing written.");
        }
        if clean {
            outln!("OK: the disk is clean.");
        } else {
            outln!("The disk still has problems.");
        }
    }
    if clean {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `--relay`: write every file again, laid out as the drive lays out a new
/// file, and write the image to `target` (unless it's a dry run or nothing
/// moves).
fn run_relay(disk: &Disk, dry_run: bool, target: &std::ffi::OsStr) -> ExitCode {
    let relaid = match disk.relaid() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("s64val: {e}");
            return ExitCode::FAILURE;
        }
    };
    for name in &relaid.kept {
        outln!("  stays    \"{name}\" (it's on the directory track)");
    }
    if relaid.moved.is_empty() {
        outln!("Every file is already laid out as the drive lays it out; nothing to do.");
        return ExitCode::SUCCESS;
    }
    let n = relaid.moved.len();
    let verb = if dry_run { "would move" } else { "moved" };
    outln!("{n} file{} {verb}:", if n == 1 { "" } else { "s" });
    for name in &relaid.moved {
        outln!("  \"{name}\"");
    }
    if dry_run {
        outln!("Dry run: nothing written.");
        return ExitCode::SUCCESS;
    }
    if let Err(e) = std::fs::write(target, relaid.disk.as_bytes()) {
        eprintln!("s64val: cannot write {}: {e}", target.to_string_lossy());
        return ExitCode::FAILURE;
    }
    outln!("Wrote {}.", target.to_string_lossy());
    ExitCode::SUCCESS
}
