//! CMD native subdirectories (FMT-14), through the command-line tools: a
//! disk with nested subdirectories, built here block by block as CMD DOS
//! lays one out (see `src/cmddir.rs`).

use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::{Disk, FileType};

/// A blank 25-track CMD native partition: header at 1/1, BAM from 1/2,
/// the top directory at 1/34, and 1/0 to 1/34 in use.
fn blank() -> Disk {
    let mut d = vec![0u8; 1_658_880];
    let at = |t: usize, s: usize| ((t - 1) * 256 + s) * 256;
    d[at(1, 1)..at(1, 1) + 3].copy_from_slice(&[1, 34, b'H']);
    d[at(1, 1) + 4..at(1, 1) + 20]
        .copy_from_slice(b"NESTED\xA0\xA0\xA0\xA0\xA0\xA0\xA0\xA0\xA0\xA0");
    d[at(1, 2) + 8] = 25; // last track
    d[at(1, 34) + 1] = 0xFF;
    for t in 1..=25usize {
        let bitmap = if t <= 7 {
            at(1, 2) + 0x20 + (t - 1) * 32
        } else {
            at(1, 3 + (t - 8) / 8) + ((t - 8) % 8) * 32
        };
        d[bitmap..bitmap + 32].fill(0xFF);
    }
    // Track 1, sectors 0 to 34 (bit 7 is sector 0).
    let t1 = at(1, 2) + 0x20;
    d[t1..t1 + 4].fill(0);
    d[t1 + 4] = 0x1F;
    Disk::load(d).unwrap()
}

/// Where the top directory (or the subdirectory whose header is `dir`)
/// lists `name`: its block and offset.
fn slot_of(d: &Disk, first: (u8, u8), name: &str) -> (u8, u8, usize) {
    let (mut t, mut s) = first;
    while t != 0 {
        let b = d.block(t, s).unwrap();
        for o in (0..256).step_by(32) {
            let raw = &b[o + 5..o + 21];
            let n: Vec<u8> = raw.iter().copied().take_while(|&c| c != 0xA0).collect();
            if b[o + 2] != 0 && n == name.as_bytes() {
                return (t, s, o);
            }
        }
        (t, s) = (b[0], b[1]);
    }
    panic!("{name} not found");
}

/// Write `name` into the directory whose first directory block is
/// `dir_block` (1/34 for the top).
fn put(d: &mut Disk, dir_block: (u8, u8), name: &str, data: &[u8]) {
    d.write_file(name, FileType::Prg, data).unwrap();
    if dir_block == (1, 34) {
        return;
    }
    let (t, s, o) = slot_of(d, (1, 34), name);
    let raw = d.block(t, s).unwrap()[o + 2..o + 32].to_vec();
    d.block_mut(t, s).unwrap()[o + 2..o + 32].fill(0);
    let b = d.block_mut(dir_block.0, dir_block.1).unwrap();
    let o = (0..256).step_by(32).find(|&o| b[o + 2] == 0).unwrap();
    b[o + 2..o + 32].copy_from_slice(&raw);
}

/// Make subdirectory `name` in the directory whose first directory block is
/// `dir_block`. Returns its own first directory block.
fn make_dir(d: &mut Disk, dir_block: (u8, u8), name: &str) -> (u8, u8) {
    put(d, dir_block, name, &[0; 300]);
    let (t, s, o) = slot_of(d, dir_block, name);
    let b = d.block_mut(t, s).unwrap();
    b[o + 2] = 0x86; // DIR, closed
    let header = (b[o + 3], b[o + 4]);
    let h = d.block(header.0, header.1).unwrap();
    let first = (h[0], h[1]);
    let b = d.block_mut(first.0, first.1).unwrap();
    b.fill(0);
    b[1] = 0xFF;
    let h = d.block_mut(header.0, header.1).unwrap();
    h[2..].fill(0);
    h[2] = b'H';
    h[0x20..0x22].copy_from_slice(&[header.0, header.1]);
    h[0x22..0x24].copy_from_slice(&[1, 1]);
    first
}

fn nested_image(dir: &Path) -> PathBuf {
    let mut d = blank();
    put(&mut d, (1, 34), "TOP", &[1, 8, 9, 9]);
    let tools = make_dir(&mut d, (1, 34), "TOOLS");
    put(&mut d, tools, "EDIT", &[2; 1000]);
    let deep = make_dir(&mut d, tools, "DEEP");
    put(&mut d, deep, "INNER", b"\x01\x08deep");
    let p = dir.join("nested.dnp");
    std::fs::write(&p, d.as_bytes()).unwrap();
    p
}

fn tmp(tag: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("cmd_subdirs")
        .join(tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(bin: &str, args: &[&str]) -> (Option<i32>, Vec<u8>, String) {
    let o = Command::new(bin).args(args).output().unwrap();
    (
        o.status.code(),
        o.stdout,
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

#[test]
fn s64ls_lists_files_in_subdirectories_by_their_paths() {
    let at = tmp("ls");
    let img = nested_image(&at);
    let img = img.to_str().unwrap();
    let (code, out, err) = run(env!("CARGO_BIN_EXE_s64ls"), &[img]);
    assert_eq!(code, Some(0), "{err}");
    let out = String::from_utf8(out).unwrap();
    let names: Vec<&str> = out
        .lines()
        .skip(1)
        .filter_map(|l| l.split('"').nth(1))
        .collect();
    assert_eq!(
        names,
        [
            "TOP",
            "TOOLS",
            "TOOLS/EDIT",
            "TOOLS/DEEP",
            "TOOLS/DEEP/INNER"
        ]
    );
    assert!(out.contains("\"TOOLS\"") && out.contains("dir"), "{out}");

    let (_, json, _) = run(env!("CARGO_BIN_EXE_s64ls"), &["--json", img]);
    let json = String::from_utf8(json).unwrap();
    assert!(json.contains("\"path\": \"TOOLS/DEEP/INNER\""), "{json}");
    assert!(json.contains("\"depth\": 2"), "{json}");
}

#[test]
fn s64extract_takes_a_path() {
    let at = tmp("extract");
    let img = nested_image(&at);
    let (code, out, err) = run(
        env!("CARGO_BIN_EXE_s64extract"),
        &[img.to_str().unwrap(), "tools/deep/inner"],
    );
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(out, b"\x01\x08deep");
}

#[test]
fn s64val_sees_every_file_and_frees_only_lost_blocks() {
    let at = tmp("val");
    let img = nested_image(&at);
    let img = img.to_str().unwrap();
    let (code, out, err) = run(env!("CARGO_BIN_EXE_s64val"), &[img]);
    assert_eq!(code, Some(0), "{}{err}", String::from_utf8_lossy(&out));
    let (code, out, _) = run(
        env!("CARGO_BIN_EXE_s64val"),
        &["--repair", "--dry-run", img],
    );
    let out = String::from_utf8(out).unwrap();
    assert_eq!(code, Some(0), "{out}");
    assert!(out.contains("Nothing to fix."), "{out}");
    let (_, map, _) = run(env!("CARGO_BIN_EXE_s64val"), &["--map", img]);
    let map = String::from_utf8(map).unwrap();
    assert!(map.contains("\"TOOLS/DEEP/INNER\""), "{map}");
}

/// FMT-22: a subdirectory's files come along, named by their paths or
/// (`--names name`) their own names; `c1541` reads the flattened disk and
/// its validate changes nothing.
#[test]
fn s64conv_flattens_subdirectories() {
    let at = tmp("conv");
    let img = nested_image(&at);
    let conv = |names: Option<&str>, out: &Path| {
        let mut args = vec![];
        if let Some(n) = names {
            args.extend(["--names", n]);
        }
        args.extend([img.to_str().unwrap(), out.to_str().unwrap()]);
        run(env!("CARGO_BIN_EXE_s64conv"), &args)
    };
    let names_on = |p: &Path| -> Vec<String> {
        let d = Disk::load(std::fs::read(p).unwrap()).unwrap();
        d.directory().unwrap().into_iter().map(|e| e.name).collect()
    };
    let by_path = at.join("flat.d64");
    let (code, _, err) = conv(None, &by_path);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(
        names_on(&by_path),
        ["TOP", "TOOLS/EDIT", "TOOLS/DEEP/INNER"]
    );
    let by_name = at.join("short.d81");
    let (code, _, err) = conv(Some("name"), &by_name);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(names_on(&by_name), ["TOP", "EDIT", "INNER"]);
    let (code, _, err) = conv(Some("nope"), &at.join("x.d64"));
    assert_eq!(code, Some(2), "{err}");

    // Into an LNX, by path.
    let lnx = at.join("flat.lnx");
    let (code, _, err) = conv(None, &lnx);
    assert_eq!(code, Some(0), "{err}");
    let members = sector64::parse_lnx(&std::fs::read(&lnx).unwrap()).unwrap();
    let names: Vec<&str> = members.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["TOP", "TOOLS/EDIT", "TOOLS/DEEP/INNER"]);
    assert_eq!(members[2].data, b"\x01\x08deep");

    if Command::new("c1541").arg("-help").output().is_err() {
        eprintln!("skipping the c1541 check: c1541 not found");
        return;
    }
    let before = std::fs::read(&by_path).unwrap();
    let o = Command::new("c1541")
        .args([by_path.as_os_str(), "-validate".as_ref()])
        .output()
        .unwrap();
    assert!(o.status.success());
    assert_eq!(
        std::fs::read(&by_path).unwrap(),
        before,
        "validate changed it"
    );
    let read = at.join("inner.prg");
    let o = Command::new("c1541")
        .args([
            by_path.as_os_str(),
            "-read".as_ref(),
            "tools/deep/inner".as_ref(),
            read.as_os_str(),
        ])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(std::fs::read(&read).unwrap(), b"\x01\x08deep");
}
