//! REL files copied between disks, against VICE's `c1541`: it writes a REL
//! file on each kind of disk, Sector64 copies it onto a disk of each kind it
//! fits, and `c1541` reads the copy back exactly as it reads its own file.
//! Its validate finds nothing to change in the copy's side sectors or BAM.
//! Skipped (not failed) when `c1541` is not on `PATH`.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::{Disk, Error, FileType};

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

fn tmp(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn c1541<S: AsRef<OsStr>>(args: &[S]) {
    let out = Command::new("c1541").args(args).output().unwrap();
    assert!(
        out.status.success(),
        "c1541 {:?}: {}",
        args.iter().map(|a| a.as_ref()).collect::<Vec<_>>(),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// What `c1541` reads from REL file `name` on `img`, record by record.
fn c1541_read_rel(img: &Path, name: &str, out: &Path) -> Vec<u8> {
    c1541(&[
        img.as_os_str(),
        "-read".as_ref(),
        format!("{name},l").as_ref(),
        out.as_os_str(),
    ]);
    fs::read(out).unwrap()
}

fn blank(kind: &str) -> Disk {
    match kind {
        "d64" => Disk::format("COPY", "CP"),
        "d71" => Disk::format_d71("COPY", "CP"),
        "d81" => Disk::format_d81("COPY", "CP"),
        "d80" => Disk::format_d80("COPY", "CP"),
        "d82" => Disk::format_d82("COPY", "CP"),
        _ => unreachable!(),
    }
}

const KINDS: [&str; 5] = ["d64", "d71", "d81", "d80", "d82"];

#[test]
fn rel_files_c1541_writes_copy_onto_every_kind_of_disk() {
    if !c1541_available() {
        eprintln!("skipping: c1541 not found");
        return;
    }
    let dir = tmp("c1541_rel");
    // (record length, records): one side sector; four; and, on the disks
    // with a super side sector, two groups of side sectors.
    let files = [(50usize, 300usize), (120, 1000), (100, 2000)];
    let mut copied = 0;
    for from in KINDS {
        let img = dir.join(format!("theirs.{from}"));
        let mut args: Vec<OsString> = vec![
            "-format".into(),
            "rel test,rt".into(),
            from.into(),
            img.clone().into(),
        ];
        let mut names = Vec::new();
        for (i, &(len, count)) in files.iter().enumerate() {
            // Two groups only fit where there's a super side sector.
            if count == 2000 && !matches!(from, "d81" | "d82") {
                continue;
            }
            let host = dir.join(format!("{from}{i}.bin"));
            fs::write(&host, pseudo_bytes(i as u32 + 1, len * count)).unwrap();
            args.extend([
                "-write".into(),
                host.into(),
                format!("rel{i},l,{len}").into(),
            ]);
            names.push(format!("rel{i}"));
        }
        c1541(&args);
        let src = Disk::load(fs::read(&img).unwrap()).unwrap();
        assert!(src.validate().unwrap().is_clean(), "{from}");

        for to in KINDS {
            let mut disk = blank(to);
            let ours = dir.join(format!("{from}-to.{to}"));
            let mut here = Vec::new();
            for name in &names {
                let e = src.find_entry(&name.to_uppercase()).unwrap().unwrap();
                assert_eq!(e.file_type, FileType::Rel);
                match disk.copy_file_from(&src, &e) {
                    Ok(()) => here.push(name),
                    // Two groups of side sectors don't fit a disk without
                    // a super side sector; a 1541 hasn't the room for all.
                    Err(Error::FileTooLong { .. } | Error::DiskFull) => {
                        assert!(
                            matches!(to, "d64" | "d71" | "d80"),
                            "{from} to {to}: {name}"
                        );
                    }
                    Err(err) => panic!("{from} to {to}: {name}: {err}"),
                }
            }
            fs::write(&ours, disk.as_bytes()).unwrap();
            for name in &here {
                let theirs = c1541_read_rel(&img, name, &dir.join("a.bin"));
                let mine = c1541_read_rel(&ours, name, &dir.join("b.bin"));
                assert!(theirs == mine, "{from} to {to}: {name} reads differently");
                let e = disk.find_entry(&name.to_uppercase()).unwrap().unwrap();
                let o = src.find_entry(&name.to_uppercase()).unwrap().unwrap();
                assert_eq!(e.rel_record_len, o.rel_record_len);
                assert_eq!(
                    disk.read_rel(&e).unwrap().records,
                    src.read_rel(&o).unwrap().records
                );
                copied += 1;
            }
            assert!(disk.validate().unwrap().is_clean(), "{from} to {to}");
            assert!(disk.repair_plan().choices.is_empty(), "{from} to {to}");
            c1541(&[ours.as_os_str(), "-validate".as_ref()]);
            assert!(
                fs::read(&ours).unwrap() == disk.as_bytes(),
                "{from} to {to}: c1541 -validate changed it"
            );
        }
    }
    eprintln!("checked {copied} REL copies against c1541");
}

/// A REL file of the same size takes as many blocks as `c1541` gives it,
/// side sectors and super side sector included.
#[test]
fn a_rel_file_takes_the_blocks_c1541_gives_it() {
    if !c1541_available() {
        eprintln!("skipping: c1541 not found");
        return;
    }
    let dir = tmp("c1541_rel_size");
    let host = dir.join("data.bin");
    for kind in KINDS {
        for (len, count) in [(2usize, 1usize), (254, 120), (254, 121), (64, 2000)] {
            let data = pseudo_bytes(9, len * count);
            fs::write(&host, &data).unwrap();
            let img = dir.join(format!("t.{kind}"));
            c1541(&[
                "-format".as_ref(),
                "size,sz".as_ref(),
                kind.as_ref(),
                img.as_os_str(),
                "-write".as_ref(),
                host.as_os_str(),
                format!("r,l,{len}").as_ref(),
            ]);
            let theirs = Disk::load(fs::read(&img).unwrap()).unwrap();
            let e = theirs.find_entry("R").unwrap().unwrap();
            let rel = theirs.read_rel(&e).unwrap();
            // c1541 may pad out its last block with empty records.
            assert!(
                rel.records.concat().starts_with(&data),
                "{kind} {len}x{count}"
            );

            let mut ours = blank(kind);
            ours.write_rel("R", len as u8, &data).unwrap();
            let mine = ours.find_entry("R").unwrap().unwrap();
            let pad = rel.records.concat().len().div_ceil(254) - data.len().div_ceil(254);
            assert_eq!(mine.blocks + pad as u16, e.blocks, "{kind} {len}x{count}");
        }
    }
}

/// A PC64 `.R00` imported with `s64write import` (EDIT-16) is a REL file
/// `c1541` reads record for record, with the record length from its header.
#[test]
fn an_r00_imported_by_s64write_reads_in_c1541() {
    if !c1541_available() {
        eprintln!("skipping: c1541 not found");
        return;
    }
    let dir = tmp("c1541_rel_r00");
    for kind in KINDS {
        let records = pseudo_bytes(7, 40 * 600);
        let mut r00 = b"C64File\0".to_vec();
        r00.extend(b"ADDRESSES\0\0\0\0\0\0\0");
        r00.extend([0, 40]);
        r00.extend(&records);
        let host = dir.join("addresses.r00");
        fs::write(&host, &r00).unwrap();
        let img = dir.join(format!("r00.{kind}"));
        fs::write(&img, blank(kind).as_bytes()).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_s64write"))
            .args([OsStr::new("import"), img.as_os_str(), host.as_os_str()])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let d = Disk::load(fs::read(&img).unwrap()).unwrap();
        let e = d.find_entry("ADDRESSES").unwrap().unwrap();
        assert_eq!((e.file_type, e.rel_record_len), (FileType::Rel, 40));
        assert!(d.validate().unwrap().is_clean());
        assert!(
            c1541_read_rel(&img, "addresses", &dir.join("out.bin")) == records,
            "{kind}"
        );
    }
}

/// A REL member of an LNX (EDIT-19), converted onto each kind of disk by
/// `s64conv`, reads in `c1541` record for record, and its validate changes
/// nothing.
#[test]
fn a_rel_member_of_an_lnx_converts_onto_every_kind_of_disk() {
    if !c1541_available() {
        eprintln!("skipping: c1541 not found");
        return;
    }
    let dir = tmp("c1541_rel_from_lnx");
    let records = pseudo_bytes(19, 48 * 300);
    let lnx = sector64::write_lnx(&[sector64::ImportFile {
        name: "LEDGER".into(),
        file_type: FileType::Rel,
        data: records.clone(),
        record_len: 48,
    }]);
    let src = dir.join("ledger.lnx");
    fs::write(&src, lnx).unwrap();
    for kind in KINDS {
        let img = dir.join(format!("ledger.{kind}"));
        let out = Command::new(env!("CARGO_BIN_EXE_s64conv"))
            .args([&src, &img])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{kind}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let read = c1541_read_rel(&img, "ledger", &dir.join(format!("{kind}.out")));
        assert_eq!(read, records, "{kind}");
        let before = fs::read(&img).unwrap();
        c1541(&[img.as_os_str(), "-validate".as_ref()]);
        assert_eq!(
            fs::read(&img).unwrap(),
            before,
            "{kind}: validate changed it"
        );
    }
}
