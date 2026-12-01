//! New files are laid out on the disk as VICE's `c1541` lays them out (EDIT-18):
//! the same files written and scratched in the same order, by `c1541` and by
//! Sector64, give the same disk, byte for byte: each file's blocks in the
//! same places, the directory blocks too, and the same BAM. Skipped (not
//! failed) when `c1541` is not on `PATH`.

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use sector64::{BamState, Disk, FileType};

fn c1541_available() -> bool {
    Command::new("c1541")
        .arg("-help")
        .output()
        .map(|o| o.status.success() || !o.stdout.is_empty() || !o.stderr.is_empty())
        .unwrap_or(false)
}

fn tmp(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A small deterministic random number generator.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        self.0 >> 8
    }
    fn below(&mut self, n: usize) -> usize {
        self.next() as usize % n
    }
    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next() as u8).collect()
    }
}

fn blank(kind: &str) -> Disk {
    match kind {
        "d64" => Disk::format("ALLOC", "AL"),
        "d71" => Disk::format_d71("ALLOC", "AL"),
        "d81" => Disk::format_d81("ALLOC", "AL"),
        "d80" => Disk::format_d80("ALLOC", "AL"),
        "d82" => Disk::format_d82("ALLOC", "AL"),
        _ => unreachable!(),
    }
}

/// Where block (`t`, `s`) starts in the image.
fn offset(disk: &Disk, t: u8, s: u8) -> usize {
    let before: usize = (1..t)
        .map(|t| disk.geometry().sector_count(t).unwrap() as usize)
        .sum();
    (before + s as usize) * 256
}

/// The first offset where two images differ, as track and sector.
fn first_difference(disk: &Disk, theirs: &[u8]) -> String {
    let ours = disk.as_bytes();
    let Some(at) = (0..ours.len().min(theirs.len())).find(|&i| ours[i] != theirs[i]) else {
        return format!("lengths {} and {}", ours.len(), theirs.len());
    };
    let (mut t, mut block) = (1u8, at / 256);
    while let Some(n) = disk.geometry().sector_count(t) {
        if block < n as usize {
            break;
        }
        block -= n as usize;
        t += 1;
    }
    format!(
        "track {t} sector {block} byte {}: ours {:#04x}, c1541's {:#04x}",
        at % 256,
        ours[at],
        theirs[at]
    )
}

#[test]
fn files_land_where_c1541_puts_them() {
    if !c1541_available() {
        eprintln!("skipping: c1541 not found");
        return;
    }
    let dir = tmp("c1541_alloc");
    let mut runs = 0;
    for kind in ["d64", "d71", "d81", "d80", "d82"] {
        for seed in 1..=8u32 {
            let mut rng = Rng(seed * 7919 + kind.len() as u32);
            let img = dir.join(format!("theirs-{seed}.{kind}"));
            let mut args: Vec<OsString> = vec![
                "-format".into(),
                "alloc,al".into(),
                kind.into(),
                img.clone().into(),
            ];
            let mut disk = blank(kind);
            let mut live: Vec<String> = Vec::new();
            let mut ends: Vec<(u8, u8)> = Vec::new();
            // Fill most of the disk, scratching some files on the way, so
            // later files fill the gaps and run onto every track.
            for i in 0..60 {
                if !live.is_empty() && rng.below(4) == 0 {
                    let name = live.remove(rng.below(live.len()));
                    disk.scratch(&name).unwrap();
                    args.extend(["-delete".into(), name.to_lowercase().into()]);
                }
                let free = disk.blocks_free().unwrap() as usize;
                // Mostly small files, some big enough to cross tracks.
                let blocks = match rng.below(5) {
                    0 => 1,
                    1 | 2 => 1 + rng.below(20),
                    _ => 1 + rng.below(free / 6 + 1),
                };
                if blocks + 1 > free {
                    break;
                }
                let len = (blocks - 1) * 254 + 1 + rng.below(254);
                let data = rng.bytes(len);
                let name = format!("F{i}");
                let host = dir.join(format!("{kind}-{seed}-{i}.bin"));
                fs::write(&host, &data).unwrap();
                disk.write_file(&name, FileType::Prg, &data).unwrap();
                let e = disk.find_entry(&name).unwrap().unwrap();
                let chain = disk
                    .file_block_chain(e.first_track, e.first_sector)
                    .unwrap();
                ends.push(*chain.last().unwrap());
                args.extend(["-write".into(), host.into(), name.to_lowercase().into()]);
                live.push(name);
            }
            let out = Command::new("c1541").args(&args).output().unwrap();
            assert!(
                out.status.success(),
                "c1541: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let mut theirs = fs::read(&img).unwrap();
            // c1541 leaves whatever was there after the last byte of a
            // file's last block; Sector64 writes zeros. Compare the rest.
            // Scratched files' last blocks too, unless another file has
            // reused them since.
            for &(t, s) in &ends {
                let at = offset(&disk, t, s);
                if disk.as_bytes()[at] == 0 && theirs[at] == 0 {
                    let used = theirs[at + 1] as usize;
                    theirs[at + used + 1..at + 256].fill(0);
                }
            }
            fs::write(dir.join(format!("ours-{seed}.{kind}")), disk.as_bytes()).unwrap();
            assert!(
                disk.as_bytes() == &theirs[..],
                "{kind} seed {seed}: {}",
                first_difference(&disk, &theirs)
            );
            runs += 1;
        }
    }
    eprintln!("{runs} disks laid out as c1541 lays them out");
}

/// A re-laid disk (DISK-11) is the disk `c1541` makes writing the same
/// files, in the same order, onto a blank one: every used block the same
/// (but for the slack after each file's last byte) and the same BAM.
#[test]
fn a_relaid_disk_is_the_files_written_afresh() {
    if !c1541_available() {
        eprintln!("skipping: c1541 not found");
        return;
    }
    let dir = tmp("c1541_relay");
    let mut runs = 0;
    for kind in ["d64", "d71", "d81", "d80", "d82"] {
        for seed in 1..=3u32 {
            // A disk c1541 fragmented: files written and scratched.
            let mut rng = Rng(seed * 104729 + kind.len() as u32);
            let worn = dir.join(format!("worn-{seed}.{kind}"));
            let mut args: Vec<OsString> = vec![
                "-format".into(),
                "relay,rl".into(),
                kind.into(),
                worn.clone().into(),
            ];
            let mut model = blank(kind);
            let mut live: Vec<String> = Vec::new();
            for i in 0..40 {
                if !live.is_empty() && rng.below(3) == 0 {
                    let name = live.remove(rng.below(live.len()));
                    model.scratch(&name).unwrap();
                    args.extend(["-delete".into(), name.to_lowercase().into()]);
                }
                let free = model.blocks_free().unwrap() as usize;
                let blocks = 1 + rng.below(free / 8 + 1);
                if blocks + 1 > free {
                    break;
                }
                let len = (blocks - 1) * 254 + 1 + rng.below(254);
                let data = rng.bytes(len);
                let name = format!("F{i}");
                let host = dir.join(format!("{kind}-{seed}-{i}.bin"));
                fs::write(&host, &data).unwrap();
                model.write_file(&name, FileType::Prg, &data).unwrap();
                args.extend(["-write".into(), host.into(), name.to_lowercase().into()]);
                live.push(name);
            }
            let out = Command::new("c1541").args(&args).output().unwrap();
            assert!(out.status.success());
            let src = Disk::load(fs::read(&worn).unwrap()).unwrap();
            let relaid = src.relaid().unwrap().disk;

            // c1541 writes the same files, in directory order, afresh.
            let fresh = dir.join(format!("fresh-{seed}.{kind}"));
            let mut args: Vec<OsString> = vec![
                "-format".into(),
                "relay,rl".into(),
                kind.into(),
                fresh.clone().into(),
            ];
            for (j, e) in src.directory().unwrap().iter().enumerate() {
                let host = dir.join(format!("{kind}-{seed}-fresh{j}.bin"));
                fs::write(&host, src.read_entry(e).unwrap()).unwrap();
                args.extend(["-write".into(), host.into(), e.name.to_lowercase().into()]);
            }
            let out = Command::new("c1541").args(&args).output().unwrap();
            assert!(out.status.success());
            let theirs = Disk::load(fs::read(&fresh).unwrap()).unwrap();

            let ends: Vec<(u8, u8)> = relaid
                .directory()
                .unwrap()
                .iter()
                .map(|e| {
                    *relaid
                        .file_block_chain(e.first_track, e.first_sector)
                        .unwrap()
                        .last()
                        .unwrap()
                })
                .collect();
            let (ours_map, theirs_map) = (relaid.block_map(), theirs.block_map());
            for t in 1..=relaid.track_count() {
                for s in 0..relaid.geometry().sector_count(t).unwrap() as u8 {
                    let used = ours_map.get(t, s).unwrap().bam;
                    assert_eq!(
                        used,
                        theirs_map.get(t, s).unwrap().bam,
                        "{kind} seed {seed}: BAM at {t}/{s}"
                    );
                    if used != BamState::Allocated {
                        continue;
                    }
                    let (a, b) = (relaid.block(t, s).unwrap(), theirs.block(t, s).unwrap());
                    let n = if ends.contains(&(t, s)) {
                        a[1] as usize + 1
                    } else {
                        256
                    };
                    assert!(a[..n] == b[..n], "{kind} seed {seed}: block {t}/{s}");
                }
            }
            runs += 1;
        }
    }
    eprintln!("{runs} re-laid disks match c1541's fresh ones");
}
