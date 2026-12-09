//! 40- and 42-track D64s (FMT-26) checked against VICE's `c1541`.
//!
//! Sector64 formats a 40-track disk with a SpeedDOS or DolphinDOS BAM and
//! writes files big enough to run onto tracks 36-40; `c1541` (which follows
//! a file's block chain wherever it goes) reads each one back byte for
//! byte. The same for a 42-track image, where Sector64 must keep off tracks
//! 41 and 42. `c1541` itself knows neither extended BAM (it formats a
//! 40-track image with the stock one), so the BAM layouts are checked in
//! the core's own tests, from the published format. Skipped (not failed)
//! when `c1541` isn't on `PATH`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::bam::DosFormat;
use sector64::{Disk, FileType};

fn c1541_available() -> bool {
    Command::new("c1541")
        .arg("-help")
        .output()
        .map(|o| o.status.success() || !o.stdout.is_empty() || !o.stderr.is_empty())
        .unwrap_or(false)
}

fn c1541_read(img: &Path, name: &str, out: &Path) -> Vec<u8> {
    let _ = fs::remove_file(out);
    let res = Command::new("c1541")
        .arg(img)
        .args(["-read", name])
        .arg(out)
        .output()
        .unwrap();
    assert!(
        res.status.success() && out.exists(),
        "c1541 -read {name}: {}",
        String::from_utf8_lossy(&res.stderr)
    );
    fs::read(out).unwrap()
}

#[test]
fn c1541_reads_files_written_onto_tracks_36_to_40() {
    if !c1541_available() {
        eprintln!("skipping: c1541 (VICE) not found on PATH");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("c1541_extended");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for (dos, tracks) in [
        (DosFormat::Speed, 40),
        (DosFormat::Dolphin, 40),
        (DosFormat::Speed, 42),
        (DosFormat::Dolphin, 42),
    ] {
        let mut disk = Disk::format_40("extended", "xt", dos);
        if tracks == 42 {
            let mut bytes = disk.as_bytes().to_vec();
            bytes.resize(205312, 0);
            disk = Disk::load(bytes).unwrap();
        }
        // Three files using 690 of the 749 blocks the BAM covers: tracks
        // 1-35 hold 664, so some have to go on tracks 36-40. Some stay free
        // there: on a disk whose tracks 36-40 are full, the BAM no longer
        // shows which DOS made it (see the core's full-disk test).
        let files: Vec<(&str, Vec<u8>)> = vec![
            ("ONE", (0..300 * 254).map(|i| (i * 7 % 251) as u8).collect()),
            (
                "TWO",
                (0..350 * 254).map(|i| (i * 13 % 241) as u8).collect(),
            ),
            (
                "THREE",
                (0..40 * 254 - 100).map(|i| (i % 233) as u8).collect(),
            ),
        ];
        for (name, data) in &files {
            disk.write_file(name, FileType::Prg, data).unwrap();
        }
        assert_eq!(disk.blocks_free().unwrap(), 59, "{dos:?} {tracks}");
        let bam = disk.bam().unwrap();
        let used: usize = (36..=40)
            .map(|t| 17 - usize::from(bam.free_count(t).unwrap()))
            .sum();
        assert!(
            used > 0 && used < 85,
            "{dos:?} {tracks}: {used} used on 36-40"
        );
        let img = dir.join(format!("{dos:?}-{tracks}.d64"));
        fs::write(&img, disk.as_bytes()).unwrap();
        for (name, data) in &files {
            let got = c1541_read(&img, &name.to_lowercase(), &dir.join("out"));
            assert!(
                got == *data,
                "{dos:?} {tracks}: c1541 read {name} differently"
            );
        }
        // Sector64 reads its own image back the same way, and still sees
        // the DOS it was made with.
        let again = Disk::load(fs::read(&img).unwrap()).unwrap();
        assert_eq!(again.dos(), dos);
        assert!(again.validate().unwrap().is_clean());
    }
}
