//! `s64write build` (EDIT-20): a disk from a manifest or a folder, read back
//! with VICE's `c1541` (its listing, every file's bytes, and a validate
//! that changes nothing). The `c1541` checks are skipped when it isn't on
//! `PATH`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn tmp(tag: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("s64write_build")
        .join(tag);
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn s64write(args: &[&Path]) -> (Option<i32>, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_s64write"))
        .args(args)
        .output()
        .unwrap();
    (
        o.status.code(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn c1541_available() -> bool {
    Command::new("c1541").arg("-help").output().is_ok()
}

/// `c1541`'s listing of `img`: each file's quoted name and type.
fn c1541_dir(img: &Path) -> Vec<(String, String)> {
    let o = Command::new("c1541").arg(img).arg("-dir").output().unwrap();
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| {
            let mut q = l.split('"');
            let name = q.nth(1)?.to_string();
            let ty = q.next()?.split_whitespace().next()?.to_string();
            Some((name, ty))
        })
        .skip(1) // the header
        .collect()
}

fn c1541_read(img: &Path, name: &str, out: &Path) -> Vec<u8> {
    let o = Command::new("c1541")
        .arg(img)
        .arg("-read")
        .arg(name)
        .arg(out)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    fs::read(out).unwrap()
}

fn assert_validates(img: &Path) {
    let before = fs::read(img).unwrap();
    let o = Command::new("c1541")
        .arg(img)
        .arg("-validate")
        .output()
        .unwrap();
    assert!(o.status.success());
    assert_eq!(
        fs::read(img).unwrap(),
        before,
        "c1541's validate changed it"
    );
}

#[test]
fn a_manifest_builds_a_disk_c1541_reads() {
    let at = tmp("manifest");
    let src = at.join("src");
    fs::create_dir_all(&src).unwrap();
    let game: Vec<u8> = [1u8, 8]
        .iter()
        .copied()
        .chain((0..3000).map(|i| i as u8))
        .collect();
    fs::write(src.join("game.prg"), &game).unwrap();
    fs::write(src.join("intro screen.bin"), b"\x00\xc0intro").unwrap();
    fs::write(src.join("readme.txt"), b"hello").unwrap();
    let manifest = src.join("disk.txt");
    fs::write(
        &manifest,
        "disk \"MY GAME\" g1\n\
         file game.prg\n\
         file \"intro screen.bin\" as INTRO prg locked\n\
         separator\n\
         file readme.txt as \"READ ME\" text\n",
    )
    .unwrap();
    let img = at.join("out.d81");
    let (code, out, err) = s64write(&[Path::new("build"), &img, &manifest]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(
        out.trim_end(),
        format!("built {}: 3 files, 3146 blocks free", img.display())
    );
    // Not over an existing image, unless asked.
    let (code, _, err) = s64write(&[Path::new("build"), &img, &manifest]);
    assert_eq!(code, Some(1));
    assert!(err.contains("--force"), "{err}");
    let (code, _, err) = s64write(&[Path::new("build"), &img, &manifest, Path::new("--force")]);
    assert_eq!(code, Some(0), "{err}");

    // A mistake names its line, and nothing is written.
    let bad = src.join("bad.txt");
    fs::write(&bad, "file game.prg\nfile missing.prg\n").unwrap();
    let none = at.join("none.d64");
    let (code, _, err) = s64write(&[Path::new("build"), &none, &bad]);
    assert_eq!(code, Some(1));
    assert!(err.contains("line 2: missing.prg"), "{err}");
    assert!(!none.exists());

    if !c1541_available() {
        eprintln!("skipping the c1541 checks: c1541 not found");
        return;
    }
    let dir = c1541_dir(&img);
    let names: Vec<&str> = dir.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["game", "intro", "----------------", "read me"]);
    assert_eq!(dir[1].1, "prg<");
    assert_eq!(dir[3].1, "seq");
    assert_eq!(c1541_read(&img, "game", &at.join("g")), game);
    assert_eq!(c1541_read(&img, "intro", &at.join("i")), b"\x00\xc0intro");
    assert_validates(&img);
}

#[test]
fn a_folder_builds_a_disk_in_name_order() {
    let at = tmp("folder");
    let src = at.join("my stuff");
    fs::create_dir_all(src.join("inner")).unwrap();
    fs::write(src.join("b.seq"), b"seq data").unwrap();
    fs::write(src.join("a.prg"), b"\x01\x08aa").unwrap();
    fs::write(src.join(".hidden"), b"x").unwrap();
    let img = at.join("stuff.d64");
    let (code, out, err) = s64write(&[Path::new("build"), &img, &src]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.contains("2 files"), "{out}");
    assert!(err.contains("1 folder(s) inside left out"), "{err}");
    let d = sector64::Disk::load(fs::read(&img).unwrap()).unwrap();
    assert_eq!(d.header().unwrap().name, "MY STUFF");
    if !c1541_available() {
        return;
    }
    let dir = c1541_dir(&img);
    assert_eq!(
        dir,
        [
            ("a".to_string(), "prg".to_string()),
            ("b".to_string(), "seq".to_string())
        ]
    );
    assert_eq!(c1541_read(&img, "b,s", &at.join("b")), b"seq data");
    assert_validates(&img);
}
