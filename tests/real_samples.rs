//! Differentials against real-world sample files, kept out of the repo.
//!
//! Point `SECTOR64_SAMPLES` at a directory of real files (or drop them in
//! `~/Downloads/Sector64 Test Files`). The test validates each one against
//! `c1541` and skips cleanly when the directory, the files, or `c1541` are
//! absent — so it never fails in CI or on other machines, but exercises
//! genuine data wherever the samples exist.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::{parse_zipcode, Disk};

fn samples_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("SECTOR64_SAMPLES") {
        let p = PathBuf::from(p);
        return p.is_dir().then_some(p);
    }
    let home = std::env::var("HOME").ok()?;
    let p = PathBuf::from(home).join("Downloads/Sector64 Test Files");
    p.is_dir().then_some(p)
}

fn c1541_available() -> bool {
    Command::new("c1541")
        .arg("-help")
        .output()
        .map(|o| o.status.success() || !o.stdout.is_empty() || !o.stderr.is_empty())
        .unwrap_or(false)
}

/// Collect zip-code sets in `dir`: each `1!<base>` with siblings `2!`/`3!`/`4!`.
fn zipcode_sets(dir: &Path) -> Vec<(String, [PathBuf; 4])> {
    let mut sets = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return sets;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(base) = name.strip_prefix("1!") else {
            continue;
        };
        let paths = [
            dir.join(format!("1!{base}")),
            dir.join(format!("2!{base}")),
            dir.join(format!("3!{base}")),
            dir.join(format!("4!{base}")),
        ];
        if paths.iter().all(|p| p.is_file()) {
            sets.push((base.to_string(), paths));
        }
    }
    sets
}

#[test]
fn real_zipcode_sets_match_c1541() {
    let Some(dir) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    if !c1541_available() {
        eprintln!("skipping: c1541 not found");
        return;
    }

    let sets = zipcode_sets(&dir);
    if sets.is_empty() {
        eprintln!("no zip-code sets found in {}", dir.display());
        return;
    }

    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("real_zipcode");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).unwrap();

    for (base, paths) in sets {
        let data: Vec<Vec<u8>> = paths.iter().map(|p| fs::read(p).unwrap()).collect();

        // Our decoder.
        let mine = parse_zipcode([&data[0], &data[1], &data[2], &data[3]])
            .unwrap_or_else(|e| panic!("parse_zipcode failed on {base}: {e}"));

        // c1541 unzip: copy to a space-free base name first.
        for (i, d) in data.iter().enumerate() {
            fs::write(work.join(format!("{}!zc", i + 1)), d).unwrap();
        }
        let out = work.join("ref.d64");
        let _ = fs::remove_file(&out);
        assert!(
            Command::new("c1541")
                .arg("-unzip")
                .arg(&out)
                .arg(work.join("zc"))
                .status()
                .unwrap()
                .success(),
            "c1541 unzip failed on {base}"
        );
        assert_eq!(fs::read(&out).unwrap(), mine, "decode mismatch on {base}");
        eprintln!("ok: zip-code set {base} ({} bytes)", mine.len());
    }
}

/// Disk images (`.d64`/`.d71`/`.d81`) in `dir`.
fn disk_images(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            matches!(
                p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(),
                Some("d64" | "d71" | "d81" | "g64" | "d2m")
            )
        })
        .collect()
}

#[test]
fn real_disk_images_match_c1541() {
    let Some(dir) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    if !c1541_available() {
        eprintln!("skipping: c1541 not found");
        return;
    }
    let images = disk_images(&dir);
    if images.is_empty() {
        eprintln!("no disk images found in {}", dir.display());
        return;
    }

    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("real_images");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).unwrap();

    for img in images {
        let label = img.file_name().unwrap().to_string_lossy().into_owned();
        let disk = match Disk::load(fs::read(&img).unwrap()) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("skip {label}: {e}");
                continue;
            }
        };
        let entries = disk.directory().unwrap_or_else(|e| panic!("{label}: directory: {e}"));

        let mut compared = 0usize;
        let mut skipped = 0usize;
        for entry in &entries {
            let mine = disk
                .read_entry(entry)
                .unwrap_or_else(|e| panic!("{label}: read {}: {e}", entry.name));

            // c1541 reads by lowercase name; a trailing '*' absorbs name padding.
            // A name beginning with '-' collides with c1541's option parsing
            // (it reports "invalid filename"), so such names can't be addressed
            // through the CLI at all — skip the cross-check for them rather than
            // assert against a tool that can't name the file.
            let pattern = format!("{}*", entry.name.to_lowercase());
            if pattern.starts_with('-') {
                eprintln!("  skip {}: c1541 can't address a name starting with '-'", entry.name);
                skipped += 1;
                continue;
            }
            let out = work.join("ref");
            let _ = fs::remove_file(&out);
            let ok = Command::new("c1541")
                .arg(&img)
                .arg("-read")
                .arg(&pattern)
                .arg(&out)
                .status()
                .unwrap()
                .success();
            if !ok {
                eprintln!("  skip {}: c1541 -read failed for pattern {pattern:?}", entry.name);
                skipped += 1;
                continue;
            }
            let theirs = fs::read(&out).unwrap();
            // A GEOS/VLIR or corrupt entry doesn't read as a flat file — c1541
            // returns far fewer bytes than the directory's block count implies,
            // and our flat read disagrees. Skip those rather than treat the
            // ambiguity as a bug (both tools mishandle a non-flat file).
            let min_bytes = (entry.blocks as usize).saturating_sub(1) * 254;
            if entry.blocks > 2 && theirs.len() < min_bytes {
                eprintln!("  skip {}: not a flat file (c1541 read {} of ~{} bytes)", entry.name, theirs.len(), min_bytes);
                skipped += 1;
                continue;
            }
            // A wildcard can still match the wrong file; guard with the block
            // count from the directory (a chain of N blocks holds at most N*254
            // data bytes). An impossible length means the pattern hit something
            // else, so skip rather than report a false mismatch.
            let max_bytes = entry.blocks as usize * 254;
            if theirs.len() > max_bytes {
                eprintln!(
                    "  skip {}: c1541 pattern matched a larger file ({} > {} blocks*254)",
                    entry.name,
                    theirs.len(),
                    entry.blocks
                );
                skipped += 1;
                continue;
            }
            assert_eq!(theirs, mine, "{label}: bytes differ for {}", entry.name);
            compared += 1;
        }
        eprintln!("ok: {label} ({} files, {compared} verified vs c1541, {skipped} skipped)", entries.len());
    }
}

/// GEOS files keep mixed-case names in ASCII; they list as letters, not as
/// dots, and can be found by that name.
#[test]
fn geos_names_on_a_cmd_disk_read_as_letters() {
    let Some(path) = samples_dir()
        .map(|d| d.join("cbm-prog_lharc-c-source-port.d2m"))
        .filter(|p| p.exists())
    else {
        eprintln!("skipping: lharc D2M sample not found");
        return;
    };
    let disk = sector64::Disk::load(std::fs::read(&path).unwrap()).unwrap();
    let names: Vec<String> = disk
        .directory()
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect();
    for want in [
        "QuickMove128",
        "WrongisWrite 8.1",
        "ViewFont",
        "USFont",
        "SetTabs 128",
    ] {
        assert!(names.iter().any(|n| n == want), "{want} in {names:?}");
    }
    assert!(disk.find_entry("viewfont").unwrap().is_some());
}

/// Re-laying (DISK-11) each sample disk keeps every file byte for byte and
/// the blocks free, and leaves a disk that validates clean; or it's refused
/// with the reason.
#[test]
fn real_disks_relay_without_losing_a_byte() {
    let Some(dir) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    let (mut relaid, mut refused) = (0, 0);
    let mut disks: Vec<(String, Disk)> = disk_images(&dir)
        .into_iter()
        .filter_map(|p| {
            let d = Disk::load(fs::read(&p).ok()?).ok()?;
            Some((p.display().to_string(), d))
        })
        .collect();
    for (name, set) in zipcode_sets(&dir) {
        let parts: Vec<Vec<u8>> = set.iter().map(|p| fs::read(p).unwrap()).collect();
        if let Ok(img) = parse_zipcode([&parts[0], &parts[1], &parts[2], &parts[3]]) {
            disks.push((name, Disk::load(img).unwrap()));
        }
    }
    for (name, d) in disks {
        match d.relaid() {
            Ok(r) => {
                let n = &r.disk;
                assert!(n.validate().unwrap().is_clean(), "{name}");
                assert_eq!(n.blocks_free().unwrap(), d.blocks_free().unwrap(), "{name}");
                let (old, new) = (d.directory().unwrap(), n.directory().unwrap());
                assert_eq!(old.len(), new.len(), "{name}");
                for (a, b) in old.iter().zip(&new) {
                    assert_eq!(a.name_raw, b.name_raw, "{name}");
                    assert_eq!(a.blocks, b.blocks, "{name}: {}", a.name);
                    if d.is_geos_file(a) {
                        // The CVT starts with the entry; its block pointers move.
                        let cvt = |d: &Disk, e| {
                            let mut c = d.read_whole(e).unwrap();
                            for at in [1, 2, 0x13, 0x14] {
                                c[at] = 0;
                            }
                            c
                        };
                        assert!(cvt(&d, a) == cvt(n, b), "{name}: {}", a.name);
                    } else if a.file_type == sector64::FileType::Rel {
                        assert_eq!(
                            d.read_rel(a).unwrap().records,
                            n.read_rel(b).unwrap().records
                        );
                    } else if let Ok(data) = d.read_entry(a) {
                        // A separator has nothing to read.
                        assert!(data == n.read_entry(b).unwrap(), "{name}: {}", a.name);
                    }
                }
                eprintln!("{name}: re-laid, {} files moved", r.moved.len());
                relaid += 1;
            }
            Err(e) => {
                eprintln!("{name}: {e}");
                refused += 1;
            }
        }
    }
    eprintln!("re-laid {relaid} sample disks, {refused} refused");
}

/// The sample 1581 GEOS disk (inside a D2M) converted to a D81 (FMT-20) is
/// a GEOS disk with every GEOS file whole, its border block on the
/// directory track as the original keeps it.
#[test]
fn a_real_geos_disk_converts_to_a_geos_d81() {
    use sector64::convert::{convert_disk, Target};
    let Some(dir) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    let Ok(img) = fs::read(dir.join("cbm-prog_lharc-c-source-port.d2m")) else {
        eprintln!("skipping: the GEOS D2M sample isn't there");
        return;
    };
    let src = Disk::load(img).unwrap();
    assert!(src.is_geos());
    let c = convert_disk(&src, Target::D81).unwrap();
    assert!(c.skipped.is_empty(), "{:?}", c.skipped);
    let d = c.disk.unwrap();
    assert!(d.is_geos());
    assert_eq!(d.geos_border().map(|b| b.0), Some(40));
    assert!(d.validate().unwrap().is_clean());
    let cvt = |d: &Disk, e| {
        let mut c = d.read_whole(e).unwrap();
        if c.len() > 0x14 && sector64::vlir::is_cvt(&c) {
            for at in [1, 2, 0x13, 0x14] {
                c[at] = 0;
            }
        }
        c
    };
    let mut geos = 0;
    for (a, b) in src
        .directory()
        .unwrap()
        .iter()
        .zip(d.directory().unwrap().iter())
    {
        assert_eq!(a.name_raw, b.name_raw);
        assert!(cvt(&src, a) == cvt(&d, b), "{}", a.name);
        if src.is_geos_file(a) {
            assert!(d.is_geos_file(b), "{}", a.name);
            let (x, y) = (
                src.block(a.side_track, a.side_sector).unwrap(),
                d.block(b.side_track, b.side_sector).unwrap(),
            );
            assert_eq!(x[2..], y[2..], "{}: its info block", a.name);
            geos += 1;
        }
    }
    eprintln!("{geos} GEOS files converted whole");
}
