//! A file's bytes edited in place (EDIT-15), checked against VICE's
//! `c1541`: it must read each rewritten file back as written, and
//! validating must leave every byte as it was.
//!
//! Skipped (not failed) when `c1541` is not on `PATH`.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use sector64::{Disk, FileType};

fn c1541_available() -> bool {
    Command::new("c1541")
        .arg("-help")
        .output()
        .map(|o| o.status.success() || !o.stdout.is_empty() || !o.stderr.is_empty())
        .unwrap_or(false)
}

#[test]
fn c1541_reads_and_validates_rewritten_files() {
    if !c1541_available() {
        eprintln!("skipping: c1541 (VICE) not found on PATH");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("c1541_rewrite");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let bytes = |n: usize, k: u8| -> Vec<u8> { (0..n).map(|b| (b as u8) ^ k).collect() };
    for (ext, mut disk) in [
        ("d64", Disk::format("rewrite", "01")),
        ("d71", Disk::format_d71("rewrite", "01")),
        ("d81", Disk::format_d81("rewrite", "01")),
    ] {
        for i in 0..4 {
            disk.write_file(&format!("file{i}"), FileType::Prg, &bytes(500 * (i + 1), 0))
                .unwrap();
        }
        // Same length, longer, shorter, and exactly one block.
        let new = [
            bytes(500, 0x55),
            bytes(5000, 0x33),
            bytes(300, 0x11),
            bytes(254, 0x77),
        ];
        for (i, data) in new.iter().enumerate() {
            disk.rewrite_entry(i, data).unwrap();
        }
        let img = dir.join(format!("edited.{ext}"));
        fs::write(&img, disk.as_bytes()).unwrap();
        for (i, data) in new.iter().enumerate() {
            let out = dir.join(format!("file{i}.{ext}.prg"));
            let status = Command::new("c1541")
                .arg(&img)
                .arg("-read")
                .arg(format!("file{i}"))
                .arg(&out)
                .output()
                .unwrap();
            assert!(status.status.success(), "{ext} file{i}");
            assert_eq!(&fs::read(&out).unwrap(), data, "{ext} file{i}");
        }
        let validated = dir.join(format!("validated.{ext}"));
        fs::copy(&img, &validated).unwrap();
        Command::new("c1541")
            .arg(&validated)
            .arg("-validate")
            .output()
            .unwrap();
        assert!(
            fs::read(&validated).unwrap() == disk.as_bytes(),
            "{ext}: c1541's validate changed the disk"
        );
    }
}
