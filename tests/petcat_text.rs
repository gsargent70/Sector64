//! Text to PETSCII and back, checked against VICE's `petcat -text`.
//!
//! Over the characters both mean the same way (letters in either case,
//! digits, space, the shared punctuation and line breaks), Sector64's
//! conversion must give exactly the bytes `petcat -text -w2` writes, and
//! read back exactly what `petcat -text` prints. Skipped (not failed) when
//! `petcat` isn't on `PATH`.

use std::path::PathBuf;
use std::process::Command;

use sector64::petscii::{petscii_to_text, text_to_petscii};

fn petcat_available() -> bool {
    Command::new("petcat").arg("-help").output().is_ok()
}

#[test]
fn text_conversion_matches_petcat() {
    if !petcat_available() {
        eprintln!("skipping: petcat (VICE) not found on PATH");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("petcat_text");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Text in: every shared character, in lines of both cases.
    let text = "The Quick Brown Fox Jumps Over The Lazy Dog.\n\
                the quick brown fox jumps over the lazy dog!\n\
                0123456789 \"#$%&'()*+,-./:;<=>?@[]\n\
                MIXED case Line 4\n";
    std::fs::write(dir.join("in.txt"), text).unwrap();
    let ok = Command::new("petcat")
        .args(["-text", "-w2", "-o"])
        .arg(dir.join("out.seq"))
        .arg("--")
        .arg(dir.join("in.txt"))
        .output()
        .unwrap()
        .status
        .success();
    assert!(ok, "petcat failed");
    let petcat = std::fs::read(dir.join("out.seq")).unwrap();
    assert_eq!(text_to_petscii(text), petcat);

    // Text out: the bytes a C64 text file uses for those characters,
    // including the second set of capitals ($61-$7A).
    let mut seq: Vec<u8> = (0x20..=0x40).collect();
    seq.extend(0x41..=0x5A);
    seq.extend([0x5B, 0x5D, 0x0D]);
    seq.extend(0xC1..=0xDA);
    seq.push(0x0D);
    seq.extend(0x61..=0x7A);
    seq.push(0x0D);
    std::fs::write(dir.join("all.seq"), &seq).unwrap();
    Command::new("petcat")
        .args(["-nc", "-text", "-o"])
        .arg(dir.join("all.txt"))
        .arg("--")
        .arg(dir.join("all.seq"))
        .output()
        .unwrap();
    let petcat = std::fs::read_to_string(dir.join("all.txt")).unwrap();
    assert_eq!(petscii_to_text(&seq), petcat);
}
