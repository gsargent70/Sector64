//! Damaged and crafted files (the whole-code review of 2026-12-31): each is
//! an error or a warning, never a crash, a hang, runaway memory or a quietly
//! wrong file. Valid ones that looked damaged read.

use std::process::Command;
use std::time::{Duration, Instant};

use sector64::inflate::inflate;
use sector64::zip::parse_zip;
use sector64::{parse_lnx, parse_t64, write_t64, Disk, FileType, ImportFile};

#[test]
fn a_cmd_disk_claiming_more_tracks_than_it_has_is_read_as_far_as_it_goes() {
    let mut d = vec![0u8; 1_658_880];
    let at = |t: usize, s: usize| ((t - 1) * 256 + s) * 256;
    d[at(1, 1)..at(1, 1) + 3].copy_from_slice(&[1, 34, b'H']);
    d[at(1, 2) + 8] = 255; // tracks
    d[at(1, 34)..at(1, 34) + 2].copy_from_slice(&[200, 0]); // the directory goes on
    let mut disk = Disk::load(d).unwrap();
    assert_eq!(disk.geometry().tracks(), 25);
    assert!(disk.directory().is_err());
    assert!(disk.block(200, 0).is_err());
    assert!(disk.block_mut(200, 0).is_err());
    assert!(disk.block(25, 255).is_ok());
    let _ = (disk.block_map(), disk.validate(), disk.blocks_free());
}

/// An LNX of one file, with these numbers in its header.
fn lnx(dir_blocks: &str, blocks: &str, kind: &str, last: &str) -> Vec<u8> {
    let mut v = format!(" {dir_blocks} *LYNX XVII\r 1 \r").into_bytes();
    v.extend(b"NAME            \r");
    v.extend(format!(" {blocks} \r{kind}\r").bytes());
    if kind == "R" {
        v.extend(b" 50 \r");
    }
    v.extend(format!(" {last} \r").bytes());
    v.resize(254 * 3, 0);
    v
}

#[test]
fn an_lnx_with_absurd_numbers_is_refused_at_once() {
    const HUGE: &str = "99999999999999";
    const MAX: &str = "99999999999999999999999";
    let start = Instant::now();
    for (dir, blocks, kind, last) in [
        ("1", HUGE, "R", "10"),
        ("1", MAX, "R", "10"),
        ("1", HUGE, "P", "10"),
        ("1", MAX, "P", "10"),
        (MAX, "1", "P", "10"),
        (HUGE, "1", "P", "10"),
    ] {
        assert!(parse_lnx(&lnx(dir, blocks, kind, last)).is_err());
    }
    // An absurd last-block size just means the whole block.
    let f = parse_lnx(&lnx("1", "1", "P", MAX)).unwrap();
    assert!(f[0].data.len() <= 254);
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[test]
fn a_t64_repeating_its_data_is_refused_before_it_fills_the_memory() {
    let n = 4000usize;
    let mut v = b"C64S tape image file\0".to_vec();
    v.resize(0x22, 0);
    v.extend((n as u16).to_le_bytes());
    v.resize(0x40, 0);
    let at = (0x40 + 0x20 * n) as u32;
    for _ in 0..n {
        let mut e = [b' '; 32];
        e[..8].copy_from_slice(&[1, 0x82, 0, 0, 0xFF, 0xFF, 0, 0]);
        e[8..12].copy_from_slice(&at.to_le_bytes());
        v.extend(e);
    }
    v.resize(v.len() + 0xFFFF, 1);
    assert!(parse_t64(&v).is_err());
}

fn prg(name: &str, load: u16, len: usize) -> ImportFile {
    let mut data = load.to_le_bytes().to_vec();
    data.resize(len + 2, 0xEA);
    ImportFile {
        name: name.into(),
        file_type: FileType::Prg,
        data,
        record_len: 0,
    }
}

#[test]
fn a_program_a_t64_cant_hold_is_left_out_and_named() {
    use sector64::container::t64_refusal;
    let (ok, top, past) = (
        prg("OK", 0x8000, 0x7FFF),
        prg("TOP", 0x8000, 0x8000),
        prg("PAST", 0xC1C2, 0x4000),
    );
    let huge = prg("HUGE", 0, 0x1_0003);
    assert_eq!(t64_refusal(&ok), None);
    for f in [&top, &past, &huge] {
        assert!(t64_refusal(f).is_some(), "{}", f.name);
    }
    let back = parse_t64(&write_t64(&[top.clone(), ok.clone(), past])).unwrap();
    assert_eq!(back.len(), 1);
    assert!(back[0].data == ok.data);

    // Converting a disk says which didn't go.
    let mut d = Disk::format("TOP", "T1");
    d.write_file("TOP", FileType::Prg, &top.data).unwrap();
    d.write_file("OK", FileType::Prg, &ok.data).unwrap();
    let c = sector64::convert::convert_disk(&d, sector64::convert::Target::T64).unwrap();
    assert_eq!(c.copied, ["OK"]);
    assert_eq!(c.skipped[0].0, "TOP");
}

#[test]
fn s64pack_refuses_what_a_t64_cant_hold() {
    let dir = temp("pack");
    let (src, out) = (dir.join("top.prg"), dir.join("top.t64"));
    std::fs::write(&src, prg("TOP", 0x8000, 0x8000).data).unwrap();
    let r = Command::new(env!("CARGO_BIN_EXE_s64pack"))
        .args([&out, &src])
        .output()
        .unwrap();
    assert!(!r.status.success());
    assert!(String::from_utf8_lossy(&r.stderr).contains("TOP"), "{r:?}");
    assert!(!out.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

fn temp(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("s64-damaged-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A flush right after a compressed block: the bytes read ahead to look up
/// its short end code belong to the empty stored block that follows. (From
/// zlib, with `Z_SYNC_FLUSH`; `zip_python` tries many more.)
#[test]
fn a_stored_block_after_a_short_end_code_reads() {
    const STREAM: &str = "ecc9c10d003008c3401302ecbf31add4316a3f0f08a51b7954f85c1a8b762ab8\
                          7d7f0e0b0000ffff2b2ec92f4a4d510400";
    let raw: Vec<u8> = (0..STREAM.len() / 2)
        .map(|i| u8::from_str_radix(&STREAM[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    let mut want: Vec<u8> = (0..300u32).map(|i| ((i * i) >> 3) as u8 & 7).collect();
    want.extend([0, 0]);
    want.extend(b"stored!");
    assert!(inflate(&raw, 1000).unwrap() == want);
}

/// A ZIP whose directory lists `count` members, all at the one local header.
fn overlapping_zip(count: u16, data: &[u8]) -> Vec<u8> {
    let crc = sector64::inflate::crc32(data).to_le_bytes();
    let n = (data.len() as u32).to_le_bytes();
    let mut z = b"PK\x03\x04\x14\0\0\0\0\0\0\0\0\0".to_vec();
    for part in [&crc[..], &n, &n, &[1, 0, 0, 0], b"a", data] {
        z.extend(part);
    }
    let at = z.len() as u32;
    for _ in 0..count {
        z.extend(b"PK\x01\x02\x14\0\x14\0\0\0\0\0\0\0\0\0");
        for part in [&crc[..], &n, &n, &[1, 0], &[0; 16], b"a"] {
            z.extend(part);
        }
    }
    let size = z.len() as u32 - at;
    z.extend(b"PK\x05\x06\0\0\0\0");
    z.extend(count.to_le_bytes());
    z.extend(count.to_le_bytes());
    z.extend(size.to_le_bytes());
    z.extend(at.to_le_bytes());
    z.extend([0, 0]);
    z
}

#[test]
fn zip_members_that_share_their_data_are_read_once() {
    let m = parse_zip(&overlapping_zip(50, &[7; 1000])).unwrap();
    assert_eq!(m.len(), 50);
    assert_eq!(m.iter().filter(|m| m.data.is_ok()).count(), 1);
    assert!(m[0].data.is_ok());
    assert!(m[1].data.as_ref().unwrap_err().contains("overlaps"));
}

/// An LHA archive of one stored file, with this CRC.
fn lha(data: &[u8], crc: u16) -> Vec<u8> {
    let mut h = b"-lh0-".to_vec();
    h.extend((data.len() as u32).to_le_bytes());
    h.extend((data.len() as u32).to_le_bytes());
    h.extend([0, 0, 0, 0, 0x20, 0, 4]);
    h.extend(b"FILE");
    h.extend(crc.to_le_bytes());
    let sum = h.iter().fold(0u8, |a, &b| a.wrapping_add(b));
    let mut v = vec![h.len() as u8, sum];
    v.extend(h);
    v.extend(data);
    v.push(0);
    v
}

/// CRC-16/ARC, from its definition.
fn crc16(data: &[u8]) -> u16 {
    data.iter().fold(0, |c, &b| {
        (0..8).fold(c ^ u16::from(b), |c, _| {
            (c >> 1) ^ if c & 1 == 1 { 0xA001 } else { 0 }
        })
    })
}

#[test]
fn a_damaged_lha_member_is_reported() {
    let data = b"\x01\x08hello";
    let good = lha(data, crc16(data));
    let bad = lha(data, crc16(data) ^ 1);
    let read = |b: &[u8]| {
        let a = sector64::listing::read_archive("lzh", b).unwrap().unwrap();
        a.files.into_iter().next().unwrap().data
    };
    assert_eq!(read(&good).unwrap(), data);
    assert!(read(&bad).unwrap_err().to_string().contains("CRC"));
    // A header can end at the name, with no CRC to fail.
    let mut none = lha(data, 0);
    let end = 2 + usize::from(none[0]);
    none.drain(end - 2..end);
    none[0] -= 2;
    assert_eq!(read(&none).unwrap(), data);

    // s64lha gives what's there, and says it's damaged.
    let dir = temp("lha");
    for (name, bytes, ok) in [("good.lzh", &good, true), ("bad.lzh", &bad, false)] {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        let r = Command::new(env!("CARGO_BIN_EXE_s64lha"))
            .arg("extract")
            .arg(&p)
            .arg("FILE")
            .output()
            .unwrap();
        assert_eq!(r.stdout, data, "{name}");
        assert_eq!(r.status.success(), ok, "{name}");
        assert_eq!(r.stderr.is_empty(), ok, "{name}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
