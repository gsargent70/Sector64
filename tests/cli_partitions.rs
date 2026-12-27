//! `--partition` and `--partitions` (FMT-25), run as the real binaries on CMD
//! images made by `partition::build`.

use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::partition::{build, ContainerKind};
use sector64::{Disk, FileType};

fn dir(tag: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("cli_partitions")
        .join(tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(tool: &str, args: &[&str]) -> (Option<i32>, String, String) {
    let exe = match tool {
        "s64ls" => env!("CARGO_BIN_EXE_s64ls"),
        "s64extract" => env!("CARGO_BIN_EXE_s64extract"),
        "s64write" => env!("CARGO_BIN_EXE_s64write"),
        "s64conv" => env!("CARGO_BIN_EXE_s64conv"),
        _ => unreachable!(),
    };
    let o = Command::new(exe).args(args).output().unwrap();
    (
        o.status.code(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn disks() -> [Disk; 3] {
    let mut a = Disk::format("GAMES", "41");
    a.write_file("PACMAN", FileType::Prg, &[1; 3000]).unwrap();
    let mut b = Disk::format_d71("WORK", "71");
    b.write_file("LETTER", FileType::Seq, b"DEAR SIR").unwrap();
    let mut c = Disk::format_d81("BIG", "81");
    c.write_file("ATLAS", FileType::Prg, &[3; 9000]).unwrap();
    [a, b, c]
}

fn image(at: &Path, kind: ContainerKind, name: &str) -> String {
    let [a, b, c] = disks();
    let bytes = build(kind, &[("GAMES", &a), ("WORK", &b), ("BIG", &c)]).unwrap();
    let path = at.join(name);
    std::fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().to_string()
}

#[test]
fn partitions_are_listed_and_each_one_read() {
    let at = dir("read");
    for (kind, name) in [
        (ContainerKind::D2m, "fd.d2m"),
        (ContainerKind::Dhd, "hd.dhd"),
    ] {
        let img = image(&at, kind, name);
        let (code, out, err) = run("s64ls", &["--partitions", &img]);
        assert_eq!(code, Some(0), "{err}");
        assert_eq!(
            out,
            format!(
                "{} image, 3 partitions\n  \
                 1  1541             684 blocks  \"GAMES\"\n  \
                 2  1571            1368 blocks  \"WORK\"\n  \
                 3  1581            3200 blocks  \"BIG\"\n",
                kind.name()
            )
        );
        let (_, out, _) = run("s64ls", &["--partitions", "--json", &img]);
        let out: String = out.split_whitespace().collect();
        assert!(
            out.contains(r#""number":2,"type":"1571","name":"WORK","blocks":1368"#),
            "{out}"
        );
        assert!(out.contains(r#""image":""#) && out.contains(r#""name":"BIG","blocks":3200"#));

        // Without a number it's the first partition.
        let (_, first, _) = run("s64ls", &[&img]);
        assert!(
            first.contains("\"GAMES") && first.contains("PACMAN"),
            "{first}"
        );
        let (code, third, _) = run("s64ls", &["--partition=3", &img]);
        assert_eq!(code, Some(0));
        assert!(
            third.contains("\"BIG") && third.contains("ATLAS"),
            "{third}"
        );
        assert!(third.contains("3124 blocks free"), "{third}");

        let out = at.join("letter");
        let (code, text, _) = run("s64extract", &["--partition=2", &img, "LETTER"]);
        assert_eq!((code, text.as_str()), (Some(0), "DEAR SIR"));
        let (code, _, err) = run(
            "s64extract",
            &["--partition=3", "-d", out.to_str().unwrap(), &img],
        );
        assert_eq!(code, Some(0), "{err}");
        let atlas = std::fs::read(out.join(name).join("ATLAS")).unwrap();
        assert_eq!(atlas, vec![3; 9000]);

        // A partition comes out as a disk of its own, block for block.
        let d81 = at.join("big.d81");
        let (code, _, err) = run(
            "s64conv",
            &["--force", "--partition=3", &img, d81.to_str().unwrap()],
        );
        assert_eq!(code, Some(0), "{err}");
        let big = Disk::load(std::fs::read(&d81).unwrap()).unwrap();
        let e = big.find_entry("ATLAS").unwrap().unwrap();
        assert_eq!(big.read_entry(&e).unwrap(), vec![3; 9000]);
    }
}

#[test]
fn writing_changes_one_partition_of_the_image() {
    let at = dir("write");
    let img = image(&at, ContainerKind::D4m, "fd.d4m");
    let before = std::fs::read(&img).unwrap();
    let host = at.join("new.prg");
    std::fs::write(&host, [7u8; 4000]).unwrap();
    let (code, _, err) = run(
        "s64write",
        &["--partition=2", "add", &img, "NEW", host.to_str().unwrap()],
    );
    assert_eq!(code, Some(0), "{err}");
    let after = std::fs::read(&img).unwrap();
    assert_eq!(after.len(), before.len());
    let two = Disk::load_partition(after.clone(), 2).unwrap();
    let e = two.find_entry("NEW").unwrap().unwrap();
    assert_eq!(two.read_entry(&e).unwrap(), vec![7; 4000]);
    assert!(two.validate().unwrap().is_clean());
    for n in [1, 3] {
        let was = Disk::load_partition(before.clone(), n).unwrap();
        let now = Disk::load_partition(after.clone(), n).unwrap();
        assert!(was.image_bytes() == now.image_bytes(), "partition {n}");
    }
}

#[test]
fn a_wrong_partition_is_refused() {
    let at = dir("wrong");
    let img = image(&at, ContainerKind::D2m, "fd.d2m");
    let (code, _, err) = run("s64ls", &["--partition=9", &img]);
    assert_eq!(code, Some(1));
    assert!(
        err.contains("it has no partition 9 that holds a disk"),
        "{err}"
    );
    let (code, _, err) = run("s64ls", &["--partition=0", &img]);
    assert_eq!(code, Some(2));
    assert!(
        err.contains("--partition takes a number from 1 to 254, not '0'"),
        "{err}"
    );
    let d64 = at.join("plain.d64");
    std::fs::write(&d64, Disk::format("PLAIN", "01").as_bytes()).unwrap();
    let d64 = d64.to_str().unwrap();
    for (tool, args) in [
        ("s64ls", vec!["--partition=1", d64]),
        ("s64ls", vec!["--partitions", d64]),
        ("s64write", vec!["--partition=1", "delete", d64, "X"]),
    ] {
        let (code, _, err) = run(tool, &args);
        assert_eq!(code, Some(1), "{tool}");
        assert!(err.contains("CMD image"), "{tool}: {err}");
    }
    let before = std::fs::read(&img).unwrap();
    let (code, _, _) = run("s64write", &["--partition=7", "delete", &img, "PACMAN"]);
    assert_eq!(code, Some(1));
    assert_eq!(std::fs::read(&img).unwrap(), before);
}
