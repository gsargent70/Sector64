//! `s64conv`, run as the real binary, with `s64cmp` and (when installed)
//! VICE's `c1541` checking what it wrote.

use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::{Disk, FileType, SEPARATOR};

fn dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("cli_conv")
        .join(tag);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(exe: &str, args: &[&Path]) -> (Option<i32>, String, String) {
    let o = Command::new(exe).args(args).output().unwrap();
    (
        o.status.code(),
        String::from_utf8(o.stdout).unwrap(),
        String::from_utf8(o.stderr).unwrap(),
    )
}

fn conv(args: &[&Path]) -> (Option<i32>, String, String) {
    run(env!("CARGO_BIN_EXE_s64conv"), args)
}

fn source(at: &Path) -> PathBuf {
    let mut d = Disk::format("CONVERT ME", "C1");
    for i in 0..12 {
        let data: Vec<u8> = (0..700 * (i + 1)).map(|b| (b * 7) as u8).collect();
        d.write_file(&format!("FILE{i}"), FileType::Prg, &data)
            .unwrap();
    }
    d.write_file("NOTES", FileType::Seq, b"some text").unwrap();
    d.add_separator(SEPARATOR, Some(0)).unwrap();
    d.set_locked(2, true).unwrap(); // FILE1, after the separator
    let p = at.join("source.d64");
    std::fs::write(&p, d.as_bytes()).unwrap();
    p
}

#[test]
fn a_d64_becomes_a_d81_and_a_d71_with_everything_kept() {
    let at = dir("disk");
    let src = source(&at);
    for ext in ["d81", "d71"] {
        let out = at.join(format!("out.{ext}"));
        let (code, stdout, stderr) = conv(&[&src, &out]);
        assert_eq!(code, Some(0), "{stderr}");
        assert!(stdout.ends_with(": 14 files\n"), "{stdout}");
        let (code, stdout, _) = run(env!("CARGO_BIN_EXE_s64cmp"), &[&src, &out]);
        assert_eq!(code, Some(0), "{stdout}");
        let d = Disk::load(std::fs::read(&out).unwrap()).unwrap();
        let h = d.header().unwrap();
        assert_eq!((h.name.as_str(), h.id.as_str()), ("CONVERT ME", "C1"));
        assert!(d.directory().unwrap()[2].locked);
        assert!(d.validate().unwrap().is_clean());
    }
}

#[test]
fn archives_go_both_ways_and_say_what_changed() {
    let at = dir("archive");
    let src = source(&at);
    let t64 = at.join("tape.t64");
    let (code, _, stderr) = conv(&[&src, &t64]);
    assert_eq!(code, Some(0), "notes aren't failures: {stderr}");
    assert!(
        stderr.contains("\"----------------\" a separator line, left out"),
        "{stderr}"
    );
    assert!(
        stderr.contains("\"NOTES\" stored as PRG, not SEQ"),
        "{stderr}"
    );

    // An archive back to a disk is named after the archive.
    let back = at.join("back.d64");
    let (code, stdout, stderr) = conv(&[&t64, &back]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stdout.ends_with(": 13 files\n"), "{stdout}");
    let d = Disk::load(std::fs::read(&back).unwrap()).unwrap();
    assert_eq!(d.header().unwrap().name, "TAPE");

    // LNX keeps the types.
    let lnx = at.join("kept.lnx");
    let (code, _, stderr) = conv(&[&src, &lnx]);
    assert_eq!(code, Some(0));
    assert!(!stderr.contains("stored as PRG"), "{stderr}");
}

#[test]
fn what_does_not_fit_makes_status_1_and_bad_requests_status_2() {
    let at = dir("status");
    // A full D81's worth of files doesn't fit on a D64.
    let mut big = Disk::format_d81("BIG", "B1");
    for i in 0..4 {
        big.write_file(&format!("PART{i}"), FileType::Prg, &vec![0x55; 180_000])
            .unwrap();
    }
    let src = at.join("big.d81");
    std::fs::write(&src, big.as_bytes()).unwrap();
    let out = at.join("small.d64");
    let (code, stdout, stderr) = conv(&[&src, &out]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(stdout.contains("left out"), "{stdout}");
    assert!(stderr.contains("left out \"PART1\""), "{stderr}");

    // It won't replace a file unless asked to.
    let (code, _, stderr) = conv(&[&src, &out]);
    assert_eq!(code, Some(2));
    assert!(stderr.contains("already exists"), "{stderr}");
    let (code, _, _) = conv(&[Path::new("--force"), &src, &out]);
    assert_eq!(code, Some(1));

    let (code, _, stderr) = conv(&[&src, &at.join("out.zip")]);
    assert_eq!(code, Some(2));
    assert!(stderr.contains("must end in"), "{stderr}");
    let (code, _, _) = conv(&[&at.join("missing.d64"), &at.join("x.d64")]);
    assert_eq!(code, Some(2));
}

#[test]
fn c1541_reads_the_converted_disk() {
    let Ok(o) = Command::new("c1541").arg("-help").output() else {
        eprintln!("skipping: c1541 (VICE) not found on PATH");
        return;
    };
    let _ = o;
    let at = dir("c1541");
    let src = source(&at);
    let out = at.join("out.d81");
    assert_eq!(conv(&[&src, &out]).0, Some(0));
    let listing = Command::new("c1541")
        .arg(&out)
        .arg("-dir")
        .output()
        .unwrap();
    let listing = String::from_utf8_lossy(&listing.stdout).to_lowercase();
    let names: Vec<&str> = listing
        .lines()
        .filter_map(|l| l.split('"').nth(1))
        .collect();
    assert_eq!(names.len(), 15, "the header and 14 entries: {listing}");
    assert_eq!(
        names[1..4],
        ["file0", "----------------", "file1"],
        "{listing}"
    );
    assert!(listing.contains("prg<"), "{listing}");
}

/// FMT-24: a D64 becomes a G64 whole, and back; a G64 isn't remade.
#[test]
fn a_d64_becomes_a_g64_and_comes_back() {
    let at = dir("g64");
    let src = source(&at);
    let (g64, back) = (at.join("out.g64"), at.join("back.d64"));
    let (code, stdout, stderr) = conv(&[&src, &g64]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stdout.ends_with(": 14 files\n"), "{stdout}");
    let disk = Disk::load(std::fs::read(&g64).unwrap()).unwrap();
    assert_eq!(disk.raw_format(), Some("G64"));
    assert!(disk.as_bytes() == std::fs::read(&src).unwrap());
    assert_eq!(conv(&[&g64, &back]).0, Some(0));
    let (code, stdout, _) = run(env!("CARGO_BIN_EXE_s64cmp"), &[&src, &back]);
    assert_eq!(code, Some(0), "{stdout}");
    let (code, _, stderr) = conv(&[&g64, &at.join("again.g64")]);
    assert_eq!(code, Some(2));
    assert!(
        stderr.contains("would lose its copy protection"),
        "{stderr}"
    );
    assert!(!at.join("again.g64").exists());
    // A build makes the disks a file can be edited on.
    let (code, _, stderr) = run(
        env!("CARGO_BIN_EXE_s64write"),
        &[Path::new("build"), &at.join("built.g64"), &at],
    );
    assert_ne!(code, Some(0));
    assert!(stderr.contains("must end in .d64"), "{stderr}");
}

#[test]
fn a_tap_holds_the_programs_and_a_lone_prg_converts() {
    let at = dir("tap");
    let src = source(&at);
    let tap = at.join("out.tap");
    let (code, stdout, stderr) = conv(&[&src, &tap]);
    // NOTES is a SEQ, so it's left out, and said.
    assert_eq!(code, Some(1));
    assert!(stdout.ends_with(": 12 files, 1 left out\n"), "{stdout}");
    assert!(
        stderr.contains("left out \"NOTES\": only programs"),
        "{stderr}"
    );
    let back = at.join("back.d64");
    assert_eq!(conv(&[&tap, &back]).0, Some(0));
    let read = |p: &Path, name: &str| {
        let d = Disk::load(std::fs::read(p).unwrap()).unwrap();
        d.read_entry(&d.find_entry(name).unwrap().unwrap()).unwrap()
    };
    for i in 0..12 {
        let name = format!("FILE{i}");
        assert!(read(&back, &name) == read(&src, &name), "{name}");
    }

    let prg = at.join("my game.prg");
    std::fs::write(&prg, [1, 8, 0, 0]).unwrap();
    let d64 = at.join("one.d64");
    assert_eq!(conv(&[&prg, &d64]).0, Some(0));
    assert_eq!(read(&d64, "MY GAME"), [1, 8, 0, 0]);
}

#[test]
fn a_cartridge_is_made_of_one_program() {
    let at = dir("crt");
    let src = source(&at);
    let out = at.join("out.crt");
    let opt = Path::new;
    // Several programs: one has to be named, and exist.
    let (code, _, err) = conv(&[&src, &out]);
    assert_eq!(code, Some(2));
    assert!(err.contains("name it with --program"), "{err}");
    let (code, _, err) = conv(&[opt("--program"), opt("NOPE"), &src, &out]);
    assert_eq!(code, Some(2));
    assert!(err.contains("no program called \"NOPE\""), "{err}");
    assert!(!out.exists());

    let prg = at.join("tool.prg");
    std::fs::write(&prg, [0x00, 0xC0, 0xEA, 0x60]).unwrap();
    let (code, stdout, err) = conv(&[&prg, &out, opt("--start"), opt("$C001")]);
    assert_eq!(code, Some(0), "{err}");
    assert!(
        stdout.ends_with(": \"TOOL\" in an 8K cartridge, started at $C001\n"),
        "{stdout}"
    );
    let before = std::fs::read(&out).unwrap();
    assert_eq!(sector64::crt::parse_crt(&before).unwrap().name, "TOOL");
    // Not replaced without --force.
    let (code, _, err) = conv(&[&prg, &out]);
    assert_eq!(code, Some(2));
    assert!(err.contains("--force replaces it"), "{err}");
    assert!(std::fs::read(&out).unwrap() == before);

    for bad in [
        vec![opt("--start"), opt("$C000"), &prg, opt("x.d64")],
        vec![opt("--start"), opt("$10000"), &prg, &out],
        vec![opt("-d"), &at, opt("--to"), opt("crt"), &prg],
    ] {
        assert_eq!(conv(&bad).0, Some(2), "{bad:?}");
    }
}

#[test]
fn an_easyflash_is_made_of_many_programs() {
    let at = dir("easyflash");
    let src = source(&at);
    let opt = Path::new;
    let folder = at.join("more");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("tool.prg"), [0x00, 0xC0, 0xEA, 0x60]).unwrap();
    std::fs::write(folder.join("rom.prg"), [0x00, 0xE0, 0x60]).unwrap();
    let out = at.join("all.crt");
    let flag = opt("--easyflash");
    let (code, stdout, err) = conv(&[flag, &src, &folder, &out]);
    assert_eq!(code, Some(1), "{stdout}{err}");
    assert!(err.contains("left out \"ROM\": it loads at $E000"), "{err}");
    // 54,600 bytes of programs: four banks, and the menu's.
    let said = "13 programs in an EasyFlash cartridge, 5 of its 64 banks, 1 left out";
    assert!(stdout.contains(said), "{stdout}");
    let crt = sector64::crt::parse_crt(&std::fs::read(&out).unwrap()).unwrap();
    assert_eq!((crt.hardware, crt.name.as_str()), (32, "ALL"));

    // Named ones only; an existing output is left alone without --force.
    let one = [opt("--program"), opt("tool"), flag, &folder, &out];
    let (code, _, err) = conv(&one);
    assert_eq!(code, Some(2));
    assert!(err.contains("--force replaces it"), "{err}");
    let (code, stdout, err) = conv(&[&[opt("--force")][..], &one].concat());
    assert_eq!(code, Some(0), "{err}");
    assert!(stdout.contains(": 1 program in an EasyFlash"), "{stdout}");

    let x = at.join("x.crt");
    for bad in [
        vec![flag, &x],
        vec![flag, &folder, opt("x.d64")],
        vec![flag, opt("--program"), opt("NOPE"), &folder, &x],
        vec![flag, opt("--start"), opt("$C000"), &folder, &x],
        vec![
            opt("--program"),
            opt("A"),
            opt("--program"),
            opt("B"),
            &src,
            &x,
        ],
    ] {
        assert_eq!(conv(&bad).0, Some(2), "{bad:?}");
    }
    assert!(!x.exists());
}
