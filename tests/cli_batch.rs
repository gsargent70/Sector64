//! Many files at once (CLI-11): folders, `-r`, patterns the shell didn't
//! expand, and `-d OUTDIR`, across s64ls, s64val, s64find, s64conv and
//! s64extract.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::{Disk, FileType, ImportFile};

fn tmp(tag: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("cli_batch")
        .join(tag);
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn run(exe: &str, args: &[&str]) -> (Option<i32>, String, String) {
    let o = Command::new(exe).args(args).output().unwrap();
    (
        o.status.code(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

/// A collection: two disks and an archive, a disk one folder down, a
/// damaged disk in a folder of its own, and a file that isn't either.
fn collection(at: &Path) -> PathBuf {
    let c = at.join("collection");
    fs::create_dir_all(c.join("more")).unwrap();
    fs::create_dir_all(at.join("bad")).unwrap();
    let disk = |name: &str, file: &str| {
        let mut d = Disk::format(name, "01");
        d.write_file(file, FileType::Prg, b"\x01\x08HELLO THERE")
            .unwrap();
        d.as_bytes().to_vec()
    };
    fs::write(c.join("a.d64"), disk("A", "ALPHA")).unwrap();
    fs::write(c.join("b.d64"), disk("B", "BETA")).unwrap();
    fs::write(c.join("more").join("c.d64"), disk("C", "GAMMA")).unwrap();
    fs::write(
        c.join("tape.t64"),
        sector64::write_t64(&[ImportFile {
            name: "TAPED".into(),
            file_type: FileType::Prg,
            data: b"\x01\x08tape".to_vec(),
            record_len: 0,
        }]),
    )
    .unwrap();
    fs::write(c.join("notes.txt"), b"not a disk").unwrap();
    // Damaged: a file's block marked free in the BAM.
    let mut bad = Disk::format("BAD", "01");
    bad.write_file("BROKEN", FileType::Prg, &[1; 600]).unwrap();
    let mut bytes = bad.as_bytes().to_vec();
    let bam = 357 * 256; // 18/0
    bytes[bam + 17 * 4..bam + 17 * 4 + 4].copy_from_slice(&[21, 0xFF, 0xFF, 0x1F]); // track 17
    fs::write(at.join("bad").join("bad.d64"), bytes).unwrap();
    c
}

#[test]
fn s64ls_lists_a_folder_and_with_r_its_folders() {
    let at = tmp("ls");
    let c = collection(&at);
    let exe = env!("CARGO_BIN_EXE_s64ls");
    let (code, out, err) = run(exe, &[c.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{err}");
    let heads: Vec<&str> = out.lines().filter(|l| l.starts_with("==> ")).collect();
    assert_eq!(heads.len(), 3, "{out}");
    assert!(heads[0].ends_with("a.d64 <=="));
    assert!(heads[2].ends_with("tape.t64 <=="));
    assert!(
        out.contains("\"ALPHA\"") && out.contains("\"TAPED\""),
        "{out}"
    );

    let (_, out, _) = run(exe, &["-r", c.to_str().unwrap()]);
    assert!(
        out.contains("more/c.d64 <==") || out.contains("more\\c.d64 <=="),
        "{out}"
    );
    assert!(out.contains("\"GAMMA\""), "{out}");

    // As JSON, one array, each listing with its path.
    let (_, out, _) = run(exe, &["--json", c.to_str().unwrap()]);
    assert!(out.trim_start().starts_with('['), "{out}");
    // (Each listing's own path names the collection folder; its files'
    // paths don't.)
    assert_eq!(out.matches("collection").count(), 3, "{out}");

    // A pattern the shell left alone; one that matches nothing.
    let pat = c.join("*.D64");
    let (code, out, _) = run(exe, &[pat.to_str().unwrap()]);
    assert_eq!(code, Some(0));
    assert_eq!(out.matches("==> ").count(), 2, "{out}");
    let (code, _, err) = run(exe, &[c.join("*.d81").to_str().unwrap()]);
    assert_eq!(code, Some(2));
    assert!(err.contains("no files match"), "{err}");
    // An empty folder says so.
    fs::create_dir_all(at.join("empty")).unwrap();
    let (code, _, err) = run(exe, &[at.join("empty").to_str().unwrap()]);
    assert_eq!(code, Some(2));
    assert!(err.contains("no disk images or archives"), "{err}");
}

#[test]
fn s64val_checks_each_and_exits_with_the_worst() {
    let at = tmp("val");
    let c = collection(&at);
    let exe = env!("CARGO_BIN_EXE_s64val");
    let good = c.join("*.d64");
    let (code, out, err) = run(exe, &[good.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert_eq!(out.matches("OK: no inconsistencies").count(), 2, "{out}");
    let bad = at.join("bad");
    let (code, out, _) = run(exe, &[good.to_str().unwrap(), bad.to_str().unwrap()]);
    assert_eq!(code, Some(1), "{out}");
    assert!(out.contains("FAIL"), "{out}");
    let (code, out, _) = run(
        exe,
        &["--json", good.to_str().unwrap(), bad.to_str().unwrap()],
    );
    assert_eq!(code, Some(1));
    assert!(out.trim_start().starts_with('['), "{out}");
    assert_eq!(out.matches("\"clean\": true").count(), 2, "{out}");
    assert_eq!(out.matches("\"clean\": false").count(), 1, "{out}");
    // -o writes one image.
    let (code, _, err) = run(exe, &["--repair", "-o", "x.d64", good.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{err}");
    // Repair in place, each one.
    let (code, out, _) = run(exe, &["--repair", bad.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{out}");
    let (code, _, _) = run(exe, &[bad.to_str().unwrap()]);
    assert_eq!(code, Some(0));
}

/// CLI-13: a folder stands for the disk images in it, and the archives
/// beside them (the T64 here) are left out rather than failing the check.
/// An archive named on its own says what it is.
#[test]
fn s64val_leaves_archives_out_of_a_folder() {
    let at = tmp("val-archives");
    let c = collection(&at);
    let exe = env!("CARGO_BIN_EXE_s64val");
    let (code, out, err) = run(exe, &["-r", c.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{out}{err}");
    assert_eq!(out.matches("==>").count(), 3, "{out}");
    assert_eq!(out.matches("OK: no inconsistencies").count(), 3, "{out}");
    assert!(!out.contains("tape.t64") && err.is_empty(), "{out}{err}");

    let only = at.join("only-archives");
    fs::create_dir_all(&only).unwrap();
    fs::copy(c.join("tape.t64"), only.join("tape.t64")).unwrap();
    let (code, _, err) = run(exe, &[only.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("no disk images in it"), "{err}");

    let (code, _, err) = run(exe, &[c.join("tape.t64").to_str().unwrap()]);
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("is an archive, not a disk image"), "{err}");
}

#[test]
fn s64find_searches_folders() {
    let at = tmp("find");
    let c = collection(&at);
    let exe = env!("CARGO_BIN_EXE_s64find");
    let (code, out, _) = run(exe, &["-l", "-r", "hello there", c.to_str().unwrap()]);
    assert_eq!(code, Some(0));
    assert_eq!(out.lines().count(), 3, "{out}");
    let (_, out, _) = run(exe, &["-l", "hello there", c.to_str().unwrap()]);
    assert_eq!(out.lines().count(), 2, "{out}");
}

#[test]
fn s64conv_and_s64extract_write_many_to_a_folder() {
    let at = tmp("conv");
    let c = collection(&at);
    let out_dir = at.join("d81s");
    let conv = env!("CARGO_BIN_EXE_s64conv");
    let args = [
        "-r",
        "-d",
        out_dir.to_str().unwrap(),
        "--to",
        "d81",
        c.to_str().unwrap(),
    ];
    let (code, out, err) = run(conv, &args);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(
        out.lines().filter(|l| l.starts_with("wrote ")).count(),
        4,
        "{out}"
    );
    let d = Disk::load(fs::read(out_dir.join("c.d81")).unwrap()).unwrap();
    assert_eq!(d.directory().unwrap()[0].name, "GAMMA");
    assert!(out_dir.join("tape.d81").exists());
    // Again: they're there, so they're left alone, unless --force.
    let (code, _, err) = run(conv, &args);
    assert_eq!(code, Some(1));
    assert_eq!(err.matches("already exists").count(), 4, "{err}");
    let mut forced = vec!["--force"];
    forced.extend(args);
    let (code, _, _) = run(conv, &forced);
    assert_eq!(code, Some(0));
    let (code, _, err) = run(
        conv,
        &["-d", out_dir.to_str().unwrap(), c.to_str().unwrap()],
    );
    assert_eq!(code, Some(2), "{err}");

    let files = at.join("files");
    let ex = env!("CARGO_BIN_EXE_s64extract");
    let (code, out, err) = run(ex, &["-d", files.to_str().unwrap(), c.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(out.lines().count(), 3, "{out}");
    assert_eq!(
        fs::read(files.join("a.d64").join("ALPHA")).unwrap(),
        b"\x01\x08HELLO THERE"
    );
    assert_eq!(
        fs::read(files.join("tape.t64").join("TAPED")).unwrap(),
        b"\x01\x08tape"
    );
}

/// Two disks with the same name, from different folders, each get a folder
/// of their own; a file called `..` or `.` is an ordinary one.
#[test]
fn s64extract_keeps_same_named_inputs_apart() {
    let at = tmp("samename");
    for (dir, data) in [("a", b"\x01\x08from a"), ("b", b"\x01\x08from b")] {
        fs::create_dir_all(at.join(dir)).unwrap();
        let mut d = Disk::format("SAME", "S1");
        d.write_file("FILE", FileType::Prg, data).unwrap();
        d.write_file("..", FileType::Prg, data).unwrap();
        d.write_file(".", FileType::Prg, data).unwrap();
        fs::write(at.join(dir).join("disk1.d64"), d.as_bytes()).unwrap();
    }
    let out = at.join("out");
    let path = |p: &str| at.join(p).to_str().unwrap().to_string();
    let (code, said, err) = run(
        env!("CARGO_BIN_EXE_s64extract"),
        &[
            "-d",
            &path("out"),
            &path("a/disk1.d64"),
            &path("b/disk1.d64"),
        ],
    );
    assert_eq!(code, Some(0), "{err}");
    let read = |p: &str| fs::read(out.join(p)).unwrap();
    assert_eq!(read("disk1.d64/FILE"), b"\x01\x08from a");
    assert_eq!(read("disk1.d64 (2)/FILE"), b"\x01\x08from b");
    assert_eq!(read("disk1.d64/__"), b"\x01\x08from a");
    assert_eq!(read("disk1.d64/_"), b"\x01\x08from a");
    assert!(said.contains("disk1.d64 (2)"), "{said}");
}
