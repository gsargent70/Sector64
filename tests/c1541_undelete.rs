//! Undelete checked against VICE's `c1541`.
//!
//! `c1541` makes a disk, writes files to it and scratches some (as the
//! drive's own `S:` command would); Sector64 finds and undeletes them; then
//! `c1541` reads each one back byte for byte and validates the disk without
//! changing anything. Skipped (not failed) when `c1541` isn't on `PATH`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::{Disk, FileType};

fn c1541_available() -> bool {
    Command::new("c1541")
        .arg("-help")
        .output()
        .map(|o| o.status.success() || !o.stdout.is_empty() || !o.stderr.is_empty())
        .unwrap_or(false)
}

fn c1541(img: &Path, args: &[&str]) {
    let out = Command::new("c1541").arg(img).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "c1541 {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn c1541_reads_back_what_we_undelete() {
    if !c1541_available() {
        eprintln!("skipping: c1541 (VICE) not found on PATH");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("c1541_undelete");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let img = dir.join("disk.d64");
    let out = Command::new("c1541")
        .args(["-format", "undelete,u1", "d64"])
        .arg(&img)
        .output()
        .unwrap();
    assert!(out.status.success());

    // Three files of different sizes; c1541 scratches the 1st and 3rd.
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("first", (0..700u32).map(|i| (i * 7) as u8).collect()),
        ("keep", vec![0x55; 300]),
        ("third", (0..2000u32).map(|i| (i % 251) as u8).collect()),
    ];
    for (name, data) in &files {
        let host = dir.join(name);
        fs::write(&host, data).unwrap();
        c1541(&img, &["-write", host.to_str().unwrap(), name]);
    }
    c1541(&img, &["-delete", "first"]);
    c1541(&img, &["-delete", "third"]);

    let mut disk = Disk::load(fs::read(&img).unwrap()).unwrap();
    let found = disk.scratched().unwrap();
    let names: Vec<&str> = found.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["FIRST", "THIRD"]);
    assert!(found.iter().all(|s| s.recoverable()), "{found:?}");
    // Undelete the later one first: indexes are into the current list.
    disk.undelete(1, FileType::Prg).unwrap();
    disk.undelete(0, FileType::Prg).unwrap();
    assert!(disk.scratched().unwrap().is_empty());
    fs::write(&img, disk.as_bytes()).unwrap();

    for (name, data) in &files {
        let back = dir.join(format!("{name}.back"));
        c1541(&img, &["-read", name, back.to_str().unwrap()]);
        assert_eq!(&fs::read(&back).unwrap(), data, "{name}");
    }
    let validated = dir.join("validated.d64");
    fs::copy(&img, &validated).unwrap();
    c1541(&validated, &["-validate"]);
    assert_eq!(
        fs::read(&validated).unwrap(),
        fs::read(&img).unwrap(),
        "c1541's validate found something to change"
    );
}
