//! `s64val --repair`, run as the real binary on disks damaged on purpose.

use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::{Disk, FileType};

fn dir(tag: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("cli_repair")
        .join(tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn val(args: &[&str], image: &Path) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_s64val"))
        .args(args)
        .arg(image)
        .output()
        .unwrap();
    let mut text = String::from_utf8(o.stdout).unwrap();
    text += &String::from_utf8(o.stderr).unwrap();
    (o.status.code(), text)
}

fn data(seed: u8, len: usize) -> Vec<u8> {
    (0..len).map(|i| (i as u8).wrapping_mul(7) ^ seed).collect()
}

fn good() -> Disk {
    let mut d = Disk::format("REPAIR", "R1");
    for (i, len) in [600usize, 254, 2000, 1, 5000].into_iter().enumerate() {
        d.write_file(&format!("F{i}"), FileType::Prg, &data(i as u8, len))
            .unwrap();
    }
    d
}

/// Flip a 1541 block's bit in the BAM (track 18, sector 0).
fn flip(d: &mut Disk, (t, s): (u8, u8)) {
    let byte = 4 + 4 * (t as usize - 1) + 1 + s as usize / 8;
    d.block_mut(18, 0).unwrap()[byte] ^= 1 << (s % 8);
}

/// A disk whose BAM is wrong: one used block listed free, one free block
/// listed used. Both fixes are safe.
fn bad_bam() -> Disk {
    let mut d = good();
    let e = d.find_entry("F2").unwrap().unwrap();
    let used = d.file_block_chain(e.first_track, e.first_sector).unwrap();
    flip(&mut d, used[1]);
    flip(&mut d, (30, 5));
    d
}

#[test]
fn a_rel_file_gets_its_side_sectors_back() {
    let at = dir("rel");
    let mut d = good();
    let records: Vec<u8> = (0..150 * 80).map(|i| (i % 251) as u8).collect();
    d.write_rel("CARDS", 80, &records).unwrap();
    let e = d.find_entry("CARDS").unwrap().unwrap();
    d.block_mut(e.side_track, e.side_sector).unwrap().fill(0);
    let image = at.join("rel.d64");
    std::fs::write(&image, d.as_bytes()).unwrap();

    let (code, text) = val(&["--repair"], &image);
    assert_eq!(
        text.lines().next(),
        Some(
            "  fixed      \"CARDS\": write its side sectors again (its side sectors don't list its \
             data blocks)"
        ),
        "{text}"
    );
    assert_eq!(code, Some(0), "{text}");
    let fixed = Disk::load(std::fs::read(&image).unwrap()).unwrap();
    let e = fixed.find_entry("CARDS").unwrap().unwrap();
    assert!(fixed.read_rel(&e).unwrap().records.concat() == records);
    assert!(fixed.validate().unwrap().is_clean());
}

#[test]
fn safe_fixes_are_applied_and_the_image_written_back() {
    let at = dir("bam");
    let p = at.join("bad.d64");
    std::fs::write(&p, bad_bam().as_bytes()).unwrap();

    // A dry run lists the fixes and writes nothing.
    let (code, out) = val(&["--repair", "--dry-run"], &p);
    assert_eq!(code, Some(1), "{out}");
    assert!(
        out.contains("would fix  Mark 1 block in use but listed as free"),
        "{out}"
    );
    assert!(
        out.contains("would fix  Free 1 block that nothing uses"),
        "{out}"
    );
    assert!(out.contains("Dry run: nothing written."), "{out}");
    assert_eq!(std::fs::read(&p).unwrap(), bad_bam().as_bytes());

    let (code, out) = val(&["--repair"], &p);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("fixed      Mark 1 block in use"), "{out}");
    assert!(out.contains("OK: the disk is clean."), "{out}");
    assert_eq!(std::fs::read(&p).unwrap(), good().as_bytes());

    // Now there's nothing to do, and the plain check agrees.
    let (code, out) = val(&["--repair"], &p);
    assert_eq!(code, Some(0));
    assert!(out.starts_with("Nothing to fix."), "{out}");
    assert_eq!(val(&[], &p).0, Some(0));
}

#[test]
fn fixes_that_can_lose_data_need_all() {
    let at = dir("unclosed");
    let p = at.join("bad.d64");
    let mut d = good();
    d.block_mut(18, 1).unwrap()[2] = 0x02; // F0: PRG, never closed
    let bad = d.as_bytes().to_vec();
    std::fs::write(&p, &bad).unwrap();

    let (code, out) = val(&["--repair"], &p);
    assert_eq!(code, Some(1), "{out}");
    assert!(
        out.contains("skipped    \"F0\": remove from the directory (it was never closed)"),
        "{out}"
    );
    assert!(out.contains("add --all"), "{out}");
    assert_eq!(
        std::fs::read(&p).unwrap(),
        bad,
        "nothing applied, nothing written"
    );

    // --all with -o: the copy is repaired (the entry removed and the
    // blocks only it used freed); the original is left alone.
    let fixed = at.join("fixed.d64");
    let (code, out) = val(&["--repair", "--all", "-o", fixed.to_str().unwrap()], &p);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("fixed      \"F0\": remove"), "{out}");
    assert_eq!(std::fs::read(&p).unwrap(), bad);
    let d = Disk::load(std::fs::read(&fixed).unwrap()).unwrap();
    assert_eq!(d.directory().unwrap().len(), 4);
    assert!(d.validate().unwrap().is_clean());
    let f4 = d.find_entry("F4").unwrap().unwrap();
    assert_eq!(d.read_entry(&f4).unwrap(), data(4, 5000));
}

#[test]
fn json_lists_each_fix() {
    let at = dir("json");
    let p = at.join("bad.d64");
    std::fs::write(&p, bad_bam().as_bytes()).unwrap();
    let (code, out) = val(&["--repair", "--json"], &p);
    assert_eq!(code, Some(0), "{out}");
    for want in [
        "\"fix\": \"Free 1 block that nothing uses\"",
        "\"safe\": true",
        "\"applied\": true",
        "\"clean\": true",
    ] {
        assert!(out.contains(want), "{want} in {out}");
    }
    assert!(out.contains("bad.d64"), "the file written: {out}");
}

#[test]
fn misused_options_are_refused() {
    let at = dir("usage");
    let p = at.join("ok.d64");
    std::fs::write(&p, good().as_bytes()).unwrap();
    assert_eq!(val(&["--all"], &p).0, Some(2));
    assert_eq!(val(&["--dry-run"], &p).0, Some(2));
    assert_eq!(val(&["--map", "--repair"], &p).0, Some(2));
    assert_eq!(val(&["--repair", "-o"], &p).0, Some(2));
}

/// A G64 can't be written back in place (it'd become a D64 under a .g64
/// name); -o is required. Skipped without the sample.
#[test]
fn a_g64_needs_somewhere_else_to_go() {
    let dir_s = std::env::var("SECTOR64_SAMPLES")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").unwrap_or_default())
                .join("Downloads/Sector64 Test Files")
        });
    let src = dir_s.join("9 to 5 Typing (1984)(Epyx).g64");
    if !src.exists() {
        eprintln!("skipping: G64 sample not found");
        return;
    }
    let at = dir("g64");
    let p = at.join("disk.g64");
    std::fs::copy(&src, &p).unwrap();
    let before = std::fs::read(&p).unwrap();
    let (code, out) = val(&["--repair"], &p);
    assert_eq!(code, Some(2), "{out}");
    assert!(out.contains("-o"), "{out}");
    assert_eq!(std::fs::read(&p).unwrap(), before);
    // A dry run is fine: it writes nothing.
    let (code, _) = val(&["--repair", "--dry-run"], &p);
    assert!(matches!(code, Some(0 | 1)));
}

/// `--health`: a clean disk passes; read errors in the error table fail it,
/// and the JSON says the same.
#[test]
fn health_reports_read_errors_and_exits_non_zero_for_them() {
    let at = dir("health");
    let clean = at.join("clean.d64");
    std::fs::write(&clean, good().as_bytes()).unwrap();
    let (code, text) = val(&["--health"], &clean);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.starts_with("\"REPAIR\" R1\n"), "{text}");
    assert!(text.contains("No signs of copy protection."), "{text}");

    let mut bytes = good().as_bytes().to_vec();
    let mut table = vec![1u8; 683];
    table[682] = 0x05; // 35/16: error 23
    bytes.extend_from_slice(&table);
    let errors = at.join("errors.d64");
    std::fs::write(&errors, &bytes).unwrap();
    let (code, text) = val(&["--health"], &errors);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("track 35, sector 16: error 23, data checksum error (no file)"));
    let (code, json) = val(&["--health", "--json"], &errors);
    assert_eq!(code, Some(1));
    assert!(json.contains("\"level\": \"warning\""), "{json}");
    assert!(json.contains("\"copy_protection\": ["), "{json}");

    let (code, text) = val(&["--health", "--map"], &clean);
    assert_eq!(code, Some(2), "{text}");
}

/// `--relay`: a fragmented disk is written again with its files laid out
/// as the drive lays them out; a dry run writes nothing, and a damaged
/// disk is refused.
#[test]
fn relay_lays_out_files_afresh_and_refuses_a_damaged_disk() {
    let at = dir("relay");
    let p = at.join("worn.d64");
    let mut d = good();
    d.scratch("F0").unwrap();
    d.scratch("F2").unwrap();
    d.write_file("LATE", FileType::Seq, &data(9, 254 * 30))
        .unwrap();
    let before = d.as_bytes().to_vec();
    std::fs::write(&p, &before).unwrap();

    let (code, out) = val(&["--relay", "--dry-run"], &p);
    assert_eq!(code, Some(0), "{out}");
    assert!(
        out.contains("would move") && out.contains("\"LATE\""),
        "{out}"
    );
    assert!(std::fs::read(&p).unwrap() == before);

    let q = at.join("relaid.d64");
    let (code, out) = val(&["--relay", "-o", q.to_str().unwrap()], &p);
    assert_eq!(code, Some(0), "{out}");
    let n = Disk::load(std::fs::read(&q).unwrap()).unwrap();
    let e = n.find_entry("LATE").unwrap().unwrap();
    assert_eq!(n.read_entry(&e).unwrap(), data(9, 254 * 30));
    assert!(n.validate().unwrap().is_clean());
    assert!(
        std::fs::read(&p).unwrap() == before,
        "-o leaves the original"
    );

    // Done once, there's nothing more to do.
    let (code, out) = val(&["--relay"], &q);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("nothing to do"), "{out}");

    let b = at.join("bad.d64");
    std::fs::write(&b, bad_bam().as_bytes()).unwrap();
    let (code, out) = val(&["--relay"], &b);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("Validate / Repair it first"), "{out}");
}
