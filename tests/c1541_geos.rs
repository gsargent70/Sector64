//! GEOS VLIR files read whole, against VICE's `c1541`.
//!
//! `c1541 geoswrite` puts a CVT's GEOS file on a disk, and `c1541 geosread`
//! writes it back out as a CVT. Sector64's [`Disk::read_whole`] of the same
//! file has to give exactly what `geosread` gives. The CVTs come from the
//! samples directory (`$SECTOR64_SAMPLES`, default `~/Downloads/Sector64
//! Test Files`). Skipped without `c1541` or the samples.
//!
//! One case is left out on purpose: `c1541 geosread` gets a VLIR file whose
//! first records are missing wrong (a GEOS font, say, whose records are
//! numbered by point size). It writes the first present record's track and
//! sector into the index and none of the data. Sector64 writes that record
//! (`vlir.rs` tests it, and so does the GUI's D2M sample test).

use std::path::PathBuf;
use std::process::Command;

use sector64::cvt::parse_cvt;
use sector64::Disk;

fn c1541_available() -> bool {
    Command::new("c1541")
        .arg("-help")
        .output()
        .map(|o| o.status.success() || !o.stdout.is_empty() || !o.stderr.is_empty())
        .unwrap_or(false)
}

fn samples_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("SECTOR64_SAMPLES") {
        let p = PathBuf::from(p);
        return p.is_dir().then_some(p);
    }
    let home = std::env::var("HOME").ok()?;
    let p = PathBuf::from(home).join("Downloads/Sector64 Test Files");
    p.is_dir().then_some(p)
}

fn c1541(args: &[&str]) {
    let out = Command::new("c1541").args(args).output().unwrap();
    assert!(
        out.status.success(),
        "c1541 {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn vlir_files_read_whole_match_c1541_geosread() {
    if !c1541_available() {
        eprintln!("skipping: c1541 not on PATH");
        return;
    }
    let Some(samples) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    // The sample CVT, and the name to ask c1541 for: it turns typed letters
    // into PETSCII, which never gives GEOS's lower case, so "*" (the first
    // file) or a name in capitals.
    let cases = [
        ("GEOSSYM.CVT", "*", "geosSym"),
        ("DESKTOPV1.32.CVT", "DESK TOP", "DESK TOP"),
    ];
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("c1541_geos");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut checked = 0;
    for (i, (sample, ask, name)) in cases.iter().enumerate() {
        let src = samples.join(sample);
        if !src.is_file() {
            eprintln!("skipping {sample}: not in the samples");
            continue;
        }
        let image = dir.join(format!("g{i}.d64"));
        let theirs = dir.join(format!("c1541_{i}.cvt"));
        let (image_s, theirs_s) = (image.to_str().unwrap(), theirs.to_str().unwrap());
        c1541(&[
            "-format",
            "geos,01",
            "d64",
            image_s,
            "-geoswrite",
            src.to_str().unwrap(),
        ]);
        c1541(&[image_s, "-geosread", ask, theirs_s]);
        let theirs = std::fs::read(&theirs).unwrap();

        let disk = Disk::load(std::fs::read(&image).unwrap()).unwrap();
        let e = disk.find_entry(name).unwrap().expect("the GEOS file");
        assert!(disk.is_vlir(&e), "{name} is VLIR");
        assert_eq!(disk.read_entry(&e).unwrap().len(), 254, "only its index");
        let ours = disk.read_whole(&e).unwrap();
        assert_eq!(ours.len(), theirs.len(), "{name}");
        assert!(ours == theirs, "{name}: differs from c1541 geosread");

        // And it's the sample's file: the INFO block, the record index and
        // every record are the same (the sample's own first block names
        // where it once was on a disk, and it's padded at the end).
        let (a, b) = (
            parse_cvt(&ours).unwrap(),
            parse_cvt(&std::fs::read(&src).unwrap()).unwrap(),
        );
        assert_eq!(a.info_block, b.info_block, "{name}");
        assert_eq!(a.records, b.records, "{name}");
        assert_eq!(
            a.record_data[..a.records.len() - 1],
            b.record_data[..b.records.len() - 1]
        );
        checked += 1;
    }
    eprintln!("checked {checked} VLIR file(s) against c1541");
}

/// Put the GEOS signature in a D64's header, as a GEOS disk has.
fn make_geos(img: &[u8]) -> Vec<u8> {
    let mut d = img.to_vec();
    let header = 0x16500;
    d[header + 0xAD..header + 0xAD + 16].copy_from_slice(b"GEOS format V1.0");
    d
}

/// A GEOS file copied onto another GEOS disk is the same file to `c1541`:
/// `geosread` gives the same CVT from the copy as from the original, but for
/// where its blocks are. And `c1541`'s validate, which keeps a VLIR file's
/// records on a GEOS disk, finds nothing to change.
#[test]
fn geos_files_copy_whole_between_geos_disks() {
    if !c1541_available() {
        eprintln!("skipping: c1541 not on PATH");
        return;
    }
    let Some(samples) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    let cases = [
        ("GEOSSYM.CVT", "*", "geosSym"),
        ("DESKTOPV1.32.CVT", "DESK TOP", "DESK TOP"),
    ];
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("c1541_geos_copy");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut checked = 0;
    for (i, (sample, ask, name)) in cases.iter().enumerate() {
        let src = samples.join(sample);
        if !src.is_file() {
            eprintln!("skipping {sample}: not in the samples");
            continue;
        }
        let theirs = dir.join(format!("theirs{i}.d64"));
        let theirs_s = theirs.to_str().unwrap();
        c1541(&["-format", "source,01", "d64", theirs_s]);
        std::fs::write(&theirs, make_geos(&std::fs::read(&theirs).unwrap())).unwrap();
        c1541(&[theirs_s, "-geoswrite", src.to_str().unwrap()]);
        let from = Disk::load(std::fs::read(&theirs).unwrap()).unwrap();
        let e = from.find_entry(name).unwrap().expect("the GEOS file");

        // Onto a disk that isn't GEOS: refused, the disk as it was.
        let mut plain = Disk::format("PLAIN", "02");
        let before = plain.as_bytes().to_vec();
        assert!(plain.copy_file_from(&from, &e).is_err());
        assert!(plain.as_bytes() == before);

        // Onto a GEOS disk, and another file after it.
        let mut to = Disk::load(make_geos(Disk::format("COPY", "02").as_bytes())).unwrap();
        to.copy_file_from(&from, &e).unwrap();
        to.write_file("AFTER", sector64::FileType::Prg, &[7; 3000])
            .unwrap();
        let ours = dir.join(format!("ours{i}.d64"));
        let ours_s = ours.to_str().unwrap();
        std::fs::write(&ours, to.as_bytes()).unwrap();
        let c = to.find_entry(name).unwrap().unwrap();
        assert_eq!(c.blocks, e.blocks, "{name}");

        let (a, b) = (dir.join(format!("a{i}.cvt")), dir.join(format!("b{i}.cvt")));
        c1541(&[theirs_s, "-geosread", ask, a.to_str().unwrap()]);
        c1541(&[ours_s, "-geosread", ask, b.to_str().unwrap()]);
        let (mut a, mut b) = (std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
        // The entry's block pointers: its start and its info block.
        for x in [&mut a, &mut b] {
            for at in [1, 2, 0x13, 0x14] {
                x[at] = 0;
            }
        }
        assert_eq!(a.len(), b.len(), "{name}");
        assert!(a == b, "{name}: c1541 reads the copy differently");

        c1541(&[ours_s, "-validate"]);
        assert!(
            std::fs::read(&ours).unwrap() == to.as_bytes(),
            "{name}: c1541 -validate changed the copy"
        );
        assert!(to.repair_plan().choices.is_empty(), "{name}");

        // Deleted (DISK-26): every block comes back, so validate, which
        // rebuilds the BAM from the files left, finds nothing more to free.
        let mut gone = to.clone();
        let was = gone.blocks_free().unwrap();
        assert_eq!(gone.scratch(name).unwrap(), usize::from(e.blocks), "{name}");
        assert_eq!(gone.blocks_free().unwrap(), was + e.blocks, "{name}");
        let del = dir.join(format!("deleted{i}.d64"));
        let del_s = del.to_str().unwrap();
        std::fs::write(&del, gone.as_bytes()).unwrap();
        c1541(&[del_s, "-validate"]);
        assert!(
            std::fs::read(&del).unwrap() == gone.as_bytes(),
            "{name}: c1541 -validate changed the disk it was deleted from"
        );
        gone.undelete(0, sector64::FileType::Usr).unwrap();
        // All but the type byte, as deleting forgets the lock flag.
        let differ: Vec<(u8, u8)> = (gone.as_bytes().iter().zip(to.as_bytes()))
            .filter(|(a, b)| a != b)
            .map(|(&a, &b)| (a, b))
            .collect();
        let locked = (0x83, 0xC3);
        assert!(
            differ.is_empty() || (c.locked && differ == [locked]),
            "{name}: undeleted: {differ:02X?}"
        );

        // Scratch AFTER and re-lay the disk (DISK-11): the GEOS file reads
        // the same again, and c1541's validate still changes nothing.
        to.scratch("AFTER").unwrap();
        let relaid = to.relaid().unwrap().disk;
        let re = dir.join(format!("relaid{i}.d64"));
        let re_s = re.to_str().unwrap();
        std::fs::write(&re, relaid.as_bytes()).unwrap();
        let r = dir.join(format!("r{i}.cvt"));
        c1541(&[re_s, "-geosread", ask, r.to_str().unwrap()]);
        let mut r = std::fs::read(&r).unwrap();
        for at in [1, 2, 0x13, 0x14] {
            r[at] = 0;
        }
        assert!(r == b, "{name}: c1541 reads the re-laid file differently");
        c1541(&[re_s, "-validate"]);
        assert!(
            std::fs::read(&re).unwrap() == relaid.as_bytes(),
            "{name}: c1541 -validate changed the re-laid disk"
        );
        checked += 1;
    }
    eprintln!("checked {checked} GEOS copies against c1541");
}

/// A CVT added to a GEOS disk (EDIT-16) is the file `c1541 geoswrite` makes
/// of it: `geosread` gives the same CVT back from both, but for where the
/// blocks are, and `c1541`'s validate changes nothing.
#[test]
fn a_cvt_added_by_sector64_reads_as_c1541_geoswrite_makes_it() {
    if !c1541_available() {
        eprintln!("skipping: c1541 not on PATH");
        return;
    }
    let Some(samples) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("c1541_geos_add");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut checked = 0;
    for (i, (sample, ask)) in [("GEOSSYM.CVT", "*"), ("DESKTOPV1.32.CVT", "DESK TOP")]
        .iter()
        .enumerate()
    {
        let src = samples.join(sample);
        let Ok(cvt) = std::fs::read(&src) else {
            eprintln!("skipping {sample}: not in the samples");
            continue;
        };
        let theirs = dir.join(format!("theirs{i}.d64"));
        let theirs_s = theirs.to_str().unwrap();
        c1541(&["-format", "geos,01", "d64", theirs_s]);
        std::fs::write(&theirs, make_geos(&std::fs::read(&theirs).unwrap())).unwrap();
        c1541(&[theirs_s, "-geoswrite", src.to_str().unwrap()]);

        let mut d = Disk::load(make_geos(Disk::format("GEOS", "01").as_bytes())).unwrap();
        d.write_cvt(&cvt).unwrap();
        // Not twice, and not onto a disk that isn't GEOS.
        assert!(matches!(
            d.write_cvt(&cvt),
            Err(sector64::Error::FileExists)
        ));
        assert!(Disk::format("PLAIN", "01").write_cvt(&cvt).is_err());
        assert!(d.validate().unwrap().is_clean());
        assert!(d.repair_plan().choices.is_empty(), "{sample}");
        let ours = dir.join(format!("ours{i}.d64"));
        let ours_s = ours.to_str().unwrap();
        std::fs::write(&ours, d.as_bytes()).unwrap();

        let (a, b) = (dir.join(format!("a{i}.cvt")), dir.join(format!("b{i}.cvt")));
        c1541(&[theirs_s, "-geosread", ask, a.to_str().unwrap()]);
        c1541(&[ours_s, "-geosread", ask, b.to_str().unwrap()]);
        let (mut a, mut b) = (std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
        for x in [&mut a, &mut b] {
            for at in [1, 2, 0x13, 0x14] {
                x[at] = 0;
            }
        }
        assert!(a == b, "{sample}: c1541 reads the added file differently");
        // Sector64's own CVT of it is c1541's (both samples are VLIR;
        // c1541's geoswrite keeps only a sequential file's first block).
        let name = sector64::cvt::parse_cvt(&cvt).unwrap().name;
        let e = d.find_entry(&name).unwrap().unwrap();
        let mut ours_cvt = d.geos_cvt(&e).unwrap();
        for at in [1, 2, 0x13, 0x14] {
            ours_cvt[at] = 0;
        }
        assert!(
            ours_cvt == b,
            "{sample}: geos_cvt isn't what c1541 geosread writes"
        );
        c1541(&[ours_s, "-validate"]);
        assert!(
            std::fs::read(&ours).unwrap() == d.as_bytes(),
            "{sample}: c1541 -validate changed the disk"
        );
        checked += 1;
    }
    eprintln!("added {checked} CVTs and checked them against c1541");
}

/// A GEOS disk converted to a D64, D71 or D81 (FMT-20) is a GEOS disk with
/// the same GEOS files: `c1541 geosread` gives the same CVTs from it as
/// from the original, but for where the blocks are.
#[test]
fn a_geos_disk_converts_to_a_geos_disk_c1541_reads_the_same() {
    use sector64::convert::{convert_disk, Target};
    if !c1541_available() {
        eprintln!("skipping: c1541 not on PATH");
        return;
    }
    let Some(samples) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    let cases = [("GEOSSYM.CVT", "*"), ("DESKTOPV1.32.CVT", "DESK TOP")];
    if cases.iter().any(|(s, _)| !samples.join(s).is_file()) {
        eprintln!("skipping: the GEOS samples aren't there");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("c1541_geos_convert");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let theirs = dir.join("theirs.d64");
    let theirs_s = theirs.to_str().unwrap();
    c1541(&["-format", "geos,01", "d64", theirs_s]);
    std::fs::write(&theirs, make_geos(&std::fs::read(&theirs).unwrap())).unwrap();
    for (sample, _) in cases {
        c1541(&[
            theirs_s,
            "-geoswrite",
            samples.join(sample).to_str().unwrap(),
        ]);
    }
    let src = Disk::load(std::fs::read(&theirs).unwrap()).unwrap();
    let read = |img: &str, ask: &str, out: &PathBuf| {
        c1541(&[img, "-geosread", ask, out.to_str().unwrap()]);
        let mut c = std::fs::read(out).unwrap();
        for at in [1, 2, 0x13, 0x14] {
            c[at] = 0;
        }
        c
    };
    for to in [Target::D64, Target::D71, Target::D81] {
        let c = convert_disk(&src, to).unwrap();
        assert!(c.skipped.is_empty(), "{to:?}: {:?}", c.skipped);
        let d = c.disk.unwrap();
        assert!(d.is_geos());
        assert!(d.validate().unwrap().is_clean());
        let ours = dir.join(format!("ours.{}", to.ext()));
        let ours_s = ours.to_str().unwrap();
        std::fs::write(&ours, &c.bytes).unwrap();
        for (i, (sample, ask)) in cases.iter().enumerate() {
            let a = read(theirs_s, ask, &dir.join(format!("a{i}.cvt")));
            let b = read(ours_s, ask, &dir.join(format!("b{i}.cvt")));
            assert!(a == b, "{to:?}: {sample} reads differently");
        }
        c1541(&[ours_s, "-validate"]);
        assert!(
            std::fs::read(&ours).unwrap() == c.bytes,
            "{to:?}: c1541 -validate changed the converted disk"
        );
    }
    eprintln!("converted a GEOS disk to D64, D71 and D81, checked with c1541");
}
