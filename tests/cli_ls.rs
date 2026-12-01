//! `s64ls` on archives and ZIP files, run as the real binary.

use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::inflate::crc32;
use sector64::{write_t64, FileType, ImportFile};

fn dir(tag: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("cli_ls")
        .join(tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn ls(args: &[&Path]) -> (Option<i32>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_s64ls"))
        .args(args)
        .output()
        .unwrap();
    let mut text = String::from_utf8(o.stdout).unwrap();
    text += &String::from_utf8(o.stderr).unwrap();
    (o.status.code(), text)
}

fn t64() -> Vec<u8> {
    let f = |name: &str, data: &[u8]| ImportFile {
        name: name.into(),
        file_type: FileType::Prg,
        data: data.to_vec(),
        record_len: 0,
    };
    write_t64(&[f("FIRST", &[1, 8, 1, 2, 3]), f("SECOND", &[0, 0xC0, 0x60])])
}

/// A ZIP of stored members, from the ZIP layout.
fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let local = out.len() as u32;
        let sizes = [crc32(data), data.len() as u32, data.len() as u32];
        out.extend(b"PK\x03\x04\x14\x00\x00\x00\x00\x00\x00\x00\x00\x00");
        sizes.iter().for_each(|v| out.extend(v.to_le_bytes()));
        out.extend((name.len() as u16).to_le_bytes());
        out.extend([0, 0]);
        out.extend(name.as_bytes());
        out.extend(*data);
        central.extend(b"PK\x01\x02\x14\x00\x14\x00\x00\x00\x00\x00\x00\x00\x00\x00");
        sizes.iter().for_each(|v| central.extend(v.to_le_bytes()));
        central.extend((name.len() as u16).to_le_bytes());
        central.extend([0; 12]);
        central.extend(local.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let (at, n) = (out.len() as u32, files.len() as u16);
    out.extend(&central);
    out.extend(b"PK\x05\x06\x00\x00\x00\x00");
    out.extend(n.to_le_bytes());
    out.extend(n.to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

#[test]
fn an_archive_lists_each_file_with_its_size_and_type() {
    let at = dir("t64");
    let p = at.join("tape.t64");
    std::fs::write(&p, t64()).unwrap();
    let (code, out) = ls(&[&p]);
    assert_eq!(code, Some(0), "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "\"tape\" T64 tape archive");
    assert_eq!(lines[1], "5       \"FIRST\"            prg");
    assert_eq!(lines[2], "3       \"SECOND\"           prg");
    assert_eq!(lines[3], "2 files.");

    let (code, out) = ls(&[Path::new("--json"), &p]);
    assert_eq!(code, Some(0));
    for want in [
        "\"name\": \"tape\"",
        "\"format\": \"T64 tape archive\"",
        "\"name\": \"SECOND\"",
        "\"size\": 3",
        "\"packed\": null",
        "\"error\": null",
    ] {
        assert!(out.contains(want), "{want} in {out}");
    }
}

#[test]
fn a_zip_lists_what_it_holds() {
    let at = dir("zip");
    // One archive inside: that archive is listed.
    let one = at.join("one.zip");
    std::fs::write(
        &one,
        stored_zip(&[("readme.txt", b"hi"), ("tape.t64", &t64())]),
    )
    .unwrap();
    let (code, out) = ls(&[&one]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.starts_with("\"tape\" T64 tape archive\n"), "{out}");
    // Several: the ZIP's own members, typed by their names.
    let many = at.join("many.zip");
    let d64 = vec![0u8; 174_848];
    std::fs::write(
        &many,
        stored_zip(&[("a.d64", &d64), ("b.d64", &d64), ("notes.txt", b"x")]),
    )
    .unwrap();
    let (code, out) = ls(&[&many]);
    assert_eq!(code, Some(0), "{out}");
    assert!(out.starts_with("\"many\" ZIP archive\n"), "{out}");
    assert!(out.contains("174848  \"a.d64\"            d64"), "{out}");
    assert!(out.contains("1       \"notes.txt\""), "{out}");
    assert!(out.trim_end().ends_with("3 files."), "{out}");
}

#[test]
fn something_that_isnt_a_disk_or_archive_is_an_error() {
    let at = dir("bad");
    let p = at.join("x.bin");
    std::fs::write(&p, b"just bytes").unwrap();
    let (code, out) = ls(&[&p]);
    assert_eq!(code, Some(1));
    assert!(out.contains("not a disk image or archive"), "{out}");
}
