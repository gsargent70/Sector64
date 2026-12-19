//! Exporting a collection for SD2IEC, Pi1541 and Kung Fu Flash
//! (`src/device.rs`), through `s64conv --for`.

use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::convert::{convert_disk, Target};
use sector64::{Disk, FileType};

fn dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("device_export")
        .join(tag);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("in/Games")).unwrap();
    dir
}

/// Exit status, stdout and stderr of an export of `in` to `out`.
fn export(at: &Path, device: &str, more: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_s64conv"))
        .current_dir(at)
        .args(["-r", "-d", "out", "--for", device])
        .args(more)
        .arg("in")
        .output()
        .unwrap();
    (
        o.status.code().unwrap(),
        String::from_utf8(o.stdout).unwrap().replace('\\', "/"),
        String::from_utf8(o.stderr).unwrap().replace('\\', "/"),
    )
}

/// Every file below `at`, as `folder/name`, in order.
fn tree(at: &Path) -> Vec<String> {
    let mut files = Vec::new();
    sector64::anyfile::walk(at, true, &|_| true, &mut files).unwrap();
    let mut names: Vec<_> = files
        .iter()
        .map(|p| {
            p.strip_prefix(at)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    names.sort();
    names
}

fn disk(name: &str) -> Disk {
    let mut d = Disk::format(name, "01");
    let body: Vec<u8> = (0..3000u32).map(|i| (i * 7) as u8).collect();
    d.write_file("GAME", FileType::Prg, &body).unwrap();
    d
}

fn write(at: &Path, name: &str, bytes: &[u8]) {
    std::fs::write(at.join("in").join(name), bytes).unwrap();
}

/// One of everything.
fn collection(at: &Path) -> Disk {
    let d = disk("ONE");
    write(at, "plain.d64", d.image_bytes());
    write(
        at,
        "Games/raw.g64",
        &convert_disk(&d, Target::G64).unwrap().bytes,
    );
    for (name, to) in [
        ("big.d71", Target::D71),
        ("old.d80", Target::D80),
        ("tape.t64", Target::T64),
    ] {
        write(at, name, &convert_disk(&d, to).unwrap().bytes);
    }
    write(
        at,
        "arch.lnx",
        &convert_disk(&d, Target::Lnx).unwrap().bytes,
    );
    write(at, "tool.prg", &[1, 8, 0, 0]);
    let cart = sector64::cartridge::make("CART", &[0, 0xC0, 0x60], None).unwrap();
    write(at, "cart.crt", &cart.crt);
    write(at, "broken.d64", &[0; 1000]);
    write(at, "readme.txt", b"not for a C64");
    d
}

#[test]
fn each_device_gets_what_it_takes() {
    let files_in = |p: &Path| {
        let d = Disk::load(std::fs::read(p).unwrap()).unwrap();
        let e = d.find_entry("GAME").unwrap().unwrap();
        d.read_entry(&e).unwrap()
    };
    for (device, want, left) in [
        (
            "sd2iec",
            vec![
                "Games/raw.d64",
                "arch.d64",
                "big.d71",
                "old.d64",
                "plain.d64",
                "tape.d64",
                "tool.prg",
            ],
            2,
        ),
        (
            "pi1541",
            vec![
                "1541/Games/raw.g64",
                "1541/arch.d64",
                "1541/big.d64",
                "1541/old.d64",
                "1541/plain.d64",
                "1541/tape.d64",
                "1541/tool.prg",
            ],
            2,
        ),
        (
            "kungfuflash",
            vec![
                "Games/raw.d64",
                "arch.d64",
                "big.d71",
                "cart.crt",
                "old.d64",
                "plain.d64",
                "tape.t64",
                "tool.prg",
            ],
            1,
        ),
    ] {
        let at = dir(device);
        let d = collection(&at);
        let (code, stdout, stderr) = export(&at, device, &[]);
        assert_eq!(code, 1, "{stderr}");
        assert_eq!(tree(&at.join("out")), want, "{device}");
        assert!(
            stdout.ends_with(&format!(
                ": {} written, 0 there already, {left} left out\n",
                want.len()
            )),
            "{stdout}"
        );
        assert!(stderr.contains("left out in/broken.d64: "), "{stderr}");
        assert_eq!(
            stderr.contains("left out in/cart.crt: a cartridge"),
            left == 2
        );
        let game = d
            .read_entry(&d.find_entry("GAME").unwrap().unwrap())
            .unwrap();
        for name in &want {
            let path = at.join("out").join(name);
            if [".d64", ".d71", ".g64"].iter().any(|e| name.ends_with(e)) {
                assert!(files_in(&path) == game, "{device} {name}");
            }
        }
        // As it was, and sector for sector where that's possible.
        let root = at
            .join("out")
            .join(if device == "pi1541" { "1541" } else { "" });
        assert!(std::fs::read(root.join("plain.d64")).unwrap() == *d.image_bytes());
        if device == "sd2iec" {
            assert!(std::fs::read(root.join("Games/raw.d64")).unwrap() == *d.image_bytes());
        }
    }
}

#[test]
fn a_second_run_only_brings_the_card_up_to_date() {
    let at = dir("again");
    write(&at, "one.d64", disk("ONE").image_bytes());
    write(&at, "two.d64", disk("TWO").image_bytes());
    assert_eq!(export(&at, "sd2iec", &[]).0, 0);
    let (code, stdout, _) = export(&at, "sd2iec", &[]);
    assert_eq!(
        (code, stdout.as_str()),
        (0, "for SD2IEC: 0 written, 2 there already, 0 left out\n")
    );

    // A game saved to on the card isn't written over, unless told to.
    let saved = disk("SAVED").image_bytes().to_vec();
    std::fs::write(at.join("out/one.d64"), &saved).unwrap();
    let (code, _, stderr) = export(&at, "sd2iec", &[]);
    assert_eq!(code, 1);
    assert!(
        stderr.contains("out/one.d64 is there already, and different"),
        "{stderr}"
    );
    assert!(std::fs::read(at.join("out/one.d64")).unwrap() == saved);
    assert_eq!(export(&at, "sd2iec", &["--force"]).0, 0);
    assert!(std::fs::read(at.join("out/one.d64")).unwrap() != saved);
    assert_eq!(tree(&at.join("out")).len(), 2, "no .part files left");
}

#[test]
fn the_browser_goes_first_and_names_its_place() {
    let at = dir("browser");
    write(&at, "a.d64", disk("A").image_bytes());
    std::fs::write(at.join("fb64"), [1, 8, 1, 2, 3]).unwrap();
    let (code, stdout, stderr) = export(&at, "pi1541", &["--browser", "fb64"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.starts_with("fb64 -> out/1541/fb64\n"), "{stdout}");
    assert_eq!(tree(&at.join("out")), ["1541/a.d64", "1541/fb64"]);
    let (code, _, stderr) = export(&at, "kungfuflash", &["--browser", "fb64"]);
    assert_eq!(code, 2);
    assert!(stderr.contains("has its own file browser"), "{stderr}");
}

#[test]
fn forty_tracks_go_to_an_sd2iec_only_as_far_as_they_fit() {
    use sector64::DosFormat;
    let at = dir("forty");
    let mut d = Disk::format_40("FORTY", "40", DosFormat::Speed);
    d.write_file("SMALL", FileType::Prg, &[1, 8, 9]).unwrap();
    write(&at, "unused.d64", d.image_bytes());
    // Past 35 tracks: 700 blocks of files.
    for i in 0..7 {
        let body = vec![i as u8 + 1; 100 * 254];
        d.write_file(&format!("F{i}"), FileType::Prg, &body)
            .unwrap();
    }
    write(&at, "full.d64", d.image_bytes());
    let (code, stdout, stderr) = export(&at, "sd2iec", &[]);
    assert_eq!(code, 0, "{stderr}");
    assert!(
        stdout.contains("out/unused.d64 (without the tracks past 35, which no file uses)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("out/full.d81 (made into a D81)"),
        "{stdout}"
    );
    let read = |p: &str| Disk::load(std::fs::read(at.join("out").join(p)).unwrap()).unwrap();
    assert_eq!(read("full.d81").directory().unwrap().len(), 8);
    let small = read("unused.d64");
    assert_eq!(small.as_bytes().len(), 174_848);
    assert!(small.find_entry("SMALL").unwrap().is_some());
}

#[test]
fn an_export_into_the_collection_leaves_itself_alone() {
    let at = dir("inside");
    write(&at, "a.d64", disk("A").image_bytes());
    let run = || {
        let o = Command::new(env!("CARGO_BIN_EXE_s64conv"))
            .current_dir(&at)
            .args(["-r", "-d", "in/card", "--for", "sd2iec", "in"])
            .output()
            .unwrap();
        (o.status.code(), tree(&at.join("in")))
    };
    let want = (Some(0), vec!["a.d64".to_string(), "card/a.d64".into()]);
    assert_eq!(run(), want);
    assert_eq!(run(), want);
}
