//! DNP write differential: add a file to a real D2M (CMD-native) image with
//! this crate, then confirm `c1541` reads it back byte-for-byte. Skipped when
//! the sample or `c1541` is absent.

use std::path::PathBuf;
use std::process::Command;

use sector64::{Disk, FileType};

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

#[test]
fn dnp_write_reads_back_in_c1541() {
    let Some(dir) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    let Ok(bytes) = std::fs::read(dir.join("cbm-prog_fd-copy-test-disk.d2m")) else {
        eprintln!("skipping: fd-copy-test-disk.d2m not present");
        return;
    };

    let mut disk = Disk::load(bytes).expect("load");
    let before = disk.blocks_free().unwrap();
    let existing: Vec<(String, Vec<u8>)> = disk
        .directory()
        .unwrap()
        .iter()
        .map(|e| (e.name.clone(), disk.read_entry(e).unwrap()))
        .collect();
    let data: Vec<u8> = [0x01u8, 0x08].into_iter().chain((0..500u32).map(|x| x as u8)).collect();
    disk.write_file("TESTADD", FileType::Prg, &data).expect("write_file");

    // The 502-byte PRG takes two blocks, after the last file (on this disk
    // everything from 1/64 is taken up to there), as c1541 lays it out.
    assert_eq!(before - disk.blocks_free().unwrap(), 2, "free-block delta");
    let e = disk.find_entry("TESTADD").unwrap().unwrap();
    assert_eq!(
        disk.file_block_chain(e.first_track, e.first_sector)
            .unwrap(),
        [(4, 22), (4, 23)]
    );

    // Our own read-back.
    let entry = disk.find_entry("TESTADD").unwrap().expect("entry present");
    assert_eq!(disk.read_entry(&entry).unwrap(), data, "our read-back");

    // The write must not touch the files already there (it once did: the BAM
    // was read LSB-first, so blocks in use looked free).
    for (name, bytes) in &existing {
        let e = disk.find_entry(name).unwrap().expect("still listed");
        assert_eq!(&disk.read_entry(&e).unwrap(), bytes, "{name} changed");
    }
    assert!(
        disk.validate().unwrap().is_clean(),
        "BAM consistent after write"
    );

    if !c1541_available() {
        eprintln!("skipping c1541 check: not found");
        return;
    }
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("d2m_write");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let img = work.join("out.d2m");
    std::fs::write(&img, disk.as_bytes()).unwrap();

    let out = work.join("r");
    let ok = Command::new("c1541")
        .arg(&img)
        .arg("-read")
        .arg("testadd")
        .arg(&out)
        .status()
        .unwrap()
        .success();
    assert!(ok, "c1541 could not read the added file");
    assert_eq!(std::fs::read(&out).unwrap(), data, "c1541 read differs from written");
    eprintln!("ok: DNP write — c1541 reads the added file byte-for-byte");
}

/// The other direction: c1541 adds a file, and our BAM reading must agree with
/// the blocks it allocated (a clean validate and the same free count).
#[test]
fn c1541_dnp_write_matches_our_bam() {
    let Some(dir) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    let Ok(bytes) = std::fs::read(dir.join("cbm-prog_fd-copy-test-disk.d2m")) else {
        eprintln!("skipping: fd-copy-test-disk.d2m not present");
        return;
    };
    if !c1541_available() {
        eprintln!("skipping: c1541 not found");
        return;
    }
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("d2m_c1541_write");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let img = work.join("c.d2m");
    std::fs::write(&img, &bytes).unwrap();
    let prg = work.join("big.prg");
    std::fs::write(&prg, vec![0x42u8; 20_000]).unwrap(); // 79 blocks
    let ok = Command::new("c1541")
        .arg(&img)
        .arg("-write")
        .arg(&prg)
        .arg("big")
        .output()
        .unwrap()
        .status
        .success();
    assert!(ok, "c1541 could not write");

    let disk = Disk::load(std::fs::read(&img).unwrap()).unwrap();
    let before = Disk::load(bytes).unwrap().blocks_free().unwrap();
    assert_eq!(disk.blocks_free().unwrap(), before - 79);
    let report = disk.validate().unwrap();
    assert!(report.is_clean(), "{report:?}");
}

/// DISK-13: a CMD native disk `c1541` fragmented (files written and
/// deleted), re-laid by Sector64, has every file in the blocks `c1541` gives
/// the same files written afresh, in the same order, and the same BAM.
/// Starts from the real D2M with its files deleted and validated away
/// (`c1541` can't make a D2M of its own).
#[test]
fn a_relaid_d2m_is_its_files_written_afresh_by_c1541() {
    let Some(dir) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    let Ok(bytes) = std::fs::read(dir.join("cbm-prog_fd-copy-test-disk.d2m")) else {
        eprintln!("skipping: fd-copy-test-disk.d2m not present");
        return;
    };
    if !c1541_available() {
        eprintln!("skipping: c1541 not found");
        return;
    }
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("d2m_relay");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let c1541 = |img: &PathBuf, args: &[String]| {
        let o = Command::new("c1541").arg(img).args(args).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };
    // An empty disk: every file deleted, the lost blocks validated away.
    let blank = work.join("blank.d2m");
    std::fs::write(&blank, &bytes).unwrap();
    let mut args: Vec<String> = Disk::load(bytes)
        .unwrap()
        .directory()
        .unwrap()
        .iter()
        .flat_map(|e| ["-delete".to_string(), e.name.to_lowercase()])
        .collect();
    args.push("-validate".into());
    c1541(&blank, &args);

    // Wear a copy: files written, some deleted, more written in the gaps.
    let worn = work.join("worn.d2m");
    std::fs::copy(&blank, &worn).unwrap();
    let mut args = Vec::new();
    let mut seed = 7u32;
    for i in 0..30 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let len = 1 + (seed >> 8) as usize % 9000;
        let data: Vec<u8> = (0..len).map(|j| (j as u32 ^ seed) as u8).collect();
        let host = work.join(format!("f{i}.bin"));
        std::fs::write(&host, data).unwrap();
        args.extend(["-write".into(), host.display().to_string(), format!("f{i}")]);
        if i % 3 == 2 {
            args.extend(["-delete".into(), format!("f{}", i - 1)]);
        }
    }
    c1541(&worn, &args);
    let src = Disk::load(std::fs::read(&worn).unwrap()).unwrap();
    let relaid = src.relaid().unwrap();
    assert!(!relaid.moved.is_empty(), "the worn disk had files to move");
    let ours = relaid.disk;

    // c1541 writes the same files, in directory order, onto the empty disk.
    let fresh = work.join("fresh.d2m");
    std::fs::copy(&blank, &fresh).unwrap();
    let mut args = Vec::new();
    for (j, e) in src.directory().unwrap().iter().enumerate() {
        let host = work.join(format!("fresh{j}.bin"));
        std::fs::write(&host, src.read_entry(e).unwrap()).unwrap();
        args.extend([
            "-write".into(),
            host.display().to_string(),
            e.name.to_lowercase(),
        ]);
    }
    c1541(&fresh, &args);
    let theirs = Disk::load(std::fs::read(&fresh).unwrap()).unwrap();
    assert_eq!(ours.block_map().chains, theirs.block_map().chains);
    assert_eq!(ours.blocks_free().unwrap(), theirs.blocks_free().unwrap());
    for t in 1..=ours.track_count() {
        for s in 0..ours.geometry().sector_count(t).unwrap() as u8 {
            assert_eq!(
                ours.block_map().get(t, s).map(|b| b.bam),
                theirs.block_map().get(t, s).map(|b| b.bam),
                "BAM at {t}/{s}"
            );
        }
    }
    // And c1541 reads every re-laid file as it was.
    let out = work.join("ours.d2m");
    std::fs::write(&out, ours.as_bytes()).unwrap();
    for e in src.directory().unwrap() {
        let host = work.join("read.bin");
        c1541(
            &out,
            &[
                "-read".into(),
                e.name.to_lowercase(),
                host.display().to_string(),
            ],
        );
        assert_eq!(
            std::fs::read(&host).unwrap(),
            src.read_entry(&e).unwrap(),
            "{}",
            e.name
        );
    }
}
