//! CBM 8050 (D80) and 8250 (D82) disks against VICE's `c1541`, both ways,
//! and X64 files (a disk behind a 64-byte header), which `c1541` no longer
//! reads: their disk is checked as the plain image it holds. Skipped (not
//! failed) when `c1541` is not on `PATH`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::{Disk, FileType};

fn pseudo_bytes(seed: u32, len: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2654435761).wrapping_add(1);
    (0..len)
        .map(|_| {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            (x >> 24) as u8
        })
        .collect()
}

fn c1541_available() -> bool {
    Command::new("c1541")
        .arg("-help")
        .output()
        .map(|o| o.status.success() || !o.stdout.is_empty() || !o.stderr.is_empty())
        .unwrap_or(false)
}

fn blocks_free_from_dir(img: &Path) -> Option<u16> {
    let out = Command::new("c1541").arg(img).arg("-dir").output().ok()?;
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(rest) = line.trim().strip_suffix("blocks free.") {
            return rest.trim().parse().ok();
        }
    }
    None
}

fn tmp(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn c1541(args: &[&std::ffi::OsStr]) {
    let out = Command::new("c1541").args(args).output().unwrap();
    assert!(
        out.status.success(),
        "c1541 {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// (kind, our blank disk, a file big enough to reach the last BAM block)
fn kinds() -> [(&'static str, Disk, usize); 2] {
    [
        ("d80", Disk::format_d80("TEST DISK", "AB"), 400_000),
        ("d82", Disk::format_d82("TEST DISK", "AB"), 800_000),
    ]
}

#[test]
fn a_blank_disk_is_exactly_c1541s() {
    if !c1541_available() {
        eprintln!("skipping: c1541 not found");
        return;
    }
    let dir = tmp("c1541_d80_blank");
    for (kind, ours, _) in kinds() {
        let img = dir.join(format!("blank.{kind}"));
        c1541(&[
            "-format".as_ref(),
            "test disk,ab".as_ref(),
            kind.as_ref(),
            img.as_os_str(),
        ]);
        let theirs = fs::read(&img).unwrap();
        assert!(
            ours.as_bytes() == theirs,
            "{kind}: differs from c1541's blank disk"
        );
        let d = Disk::load(theirs).unwrap();
        assert_eq!(d.header().unwrap().name, "TEST DISK");
        assert_eq!(d.header().unwrap().id, "AB");
        assert_eq!(d.header().unwrap().dos_type, "2C");
        assert_eq!(
            Some(d.blocks_free().unwrap()),
            blocks_free_from_dir(&img),
            "{kind}"
        );
    }
}

/// We write; c1541 reads every file back, and its validate finds nothing to
/// change in our BAM.
#[test]
fn c1541_reads_the_disks_we_write() {
    if !c1541_available() {
        eprintln!("skipping: c1541 not found");
        return;
    }
    let dir = tmp("c1541_d80_write");
    for (kind, mut disk, big) in kinds() {
        // Enough files for a second directory block, and one that runs on
        // into the tracks the last BAM block covers.
        let mut sizes: Vec<usize> = (0..12).map(|i| i * 300 + 1).collect();
        sizes.push(big);
        let mut contents = Vec::new();
        for (i, &size) in sizes.iter().enumerate() {
            let data = pseudo_bytes(i as u32 + 1, size);
            disk.write_file(&format!("FILE{i}"), FileType::Prg, &data)
                .unwrap();
            contents.push(data);
        }
        let img = dir.join(format!("mine.{kind}"));
        fs::write(&img, disk.as_bytes()).unwrap();
        for (i, data) in contents.iter().enumerate() {
            let out = dir.join(format!("{kind}{i}.prg"));
            c1541(&[
                img.as_os_str(),
                "-read".as_ref(),
                format!("file{i}").as_ref(),
                out.as_os_str(),
            ]);
            assert!(&fs::read(&out).unwrap() == data, "{kind}: file{i}");
        }
        assert_eq!(
            Some(disk.blocks_free().unwrap()),
            blocks_free_from_dir(&img),
            "{kind}"
        );
        c1541(&[img.as_os_str(), "-validate".as_ref()]);
        assert!(
            fs::read(&img).unwrap() == disk.as_bytes(),
            "{kind}: c1541 -validate changed it"
        );
    }
}

/// c1541 writes; we read every file, and find the disk sound.
#[test]
fn we_read_the_disks_c1541_writes() {
    if !c1541_available() {
        eprintln!("skipping: c1541 not found");
        return;
    }
    let dir = tmp("c1541_d80_read");
    for (kind, _, big) in kinds() {
        let img = dir.join(format!("theirs.{kind}"));
        let mut args: Vec<std::ffi::OsString> = vec![
            "-format".into(),
            "read test,cd".into(),
            kind.into(),
            img.clone().into(),
        ];
        let mut host = Vec::new();
        for (i, size) in [2usize, 254, 255, 5000, big].into_iter().enumerate() {
            let p = dir.join(format!("{kind}{i}.prg"));
            fs::write(&p, pseudo_bytes(i as u32 + 9, size)).unwrap();
            args.extend(["-write".into(), p.clone().into(), format!("f{i}").into()]);
            host.push(p);
        }
        let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
        c1541(&args);

        let disk = Disk::load(fs::read(&img).unwrap()).unwrap();
        assert_eq!(disk.directory().unwrap().len(), host.len());
        for (i, p) in host.iter().enumerate() {
            let e = disk.find_entry(&format!("F{i}")).unwrap().expect("entry");
            assert!(
                disk.read_entry(&e).unwrap() == fs::read(p).unwrap(),
                "{kind}: f{i}"
            );
        }
        assert!(disk.validate().unwrap().is_clean(), "{kind}");
        assert!(
            disk.repair_plan().choices.is_empty(),
            "{kind}: nothing to repair"
        );
        assert_eq!(
            Some(disk.blocks_free().unwrap()),
            blocks_free_from_dir(&img),
            "{kind}"
        );
    }
}

/// An X64 is read past its header, written in place, and saved with its
/// header; the disk inside is one c1541 reads.
#[test]
fn an_x64_reads_and_saves_with_its_header() {
    if !c1541_available() {
        eprintln!("skipping: c1541 not found");
        return;
    }
    let dir = tmp("c1541_x64");
    let d64 = dir.join("plain.d64");
    let prg = dir.join("a.prg");
    fs::write(&prg, pseudo_bytes(3, 3000)).unwrap();
    c1541(&[
        "-format".as_ref(),
        "x64 test,xx".as_ref(),
        "d64".as_ref(),
        d64.as_os_str(),
        "-write".as_ref(),
        prg.as_os_str(),
        "a".as_ref(),
    ]);
    // The header as VICE wrote it: signature, version 1.2, a 1541, 35 tracks.
    let mut header = vec![0x43, 0x15, 0x41, 0x64, 1, 2, 0, 35];
    header.resize(32, 0);
    header.extend_from_slice(b"X64 TEST");
    header.resize(64, 0);
    let mut x64 = header.clone();
    x64.extend(fs::read(&d64).unwrap());

    let mut disk = Disk::load(x64).unwrap();
    assert!(disk.is_x64());
    assert_eq!(disk.header().unwrap().name, "X64 TEST");
    let e = disk.find_entry("A").unwrap().unwrap();
    assert_eq!(disk.read_entry(&e).unwrap(), fs::read(&prg).unwrap());
    let more = pseudo_bytes(4, 700);
    disk.write_file("B", FileType::Seq, &more).unwrap();
    assert_eq!(&disk.as_bytes()[..64], &header[..]);
    assert_eq!(disk.as_bytes().len(), 64 + 174848);

    let inner = dir.join("inner.d64");
    fs::write(&inner, disk.image_bytes()).unwrap();
    let out = dir.join("b.seq");
    c1541(&[
        inner.as_os_str(),
        "-read".as_ref(),
        "b,s".as_ref(),
        out.as_os_str(),
    ]);
    assert_eq!(fs::read(&out).unwrap(), more);
    assert_eq!(
        Some(disk.blocks_free().unwrap()),
        blocks_free_from_dir(&inner)
    );
}
