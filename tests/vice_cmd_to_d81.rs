//! A CMD native disk with a subdirectory, converted to a D81 (FMT-22), on
//! a C64 with a 1581 in VICE: the 1581's own DOS loads the file by its
//! path name, `TOOLS/EDIT`, through the KERNAL's LOAD (what BASIC's
//! `LOAD"TOOLS/EDIT",8,1` calls), and memory holds the file (hand test 60).
//! Skipped (not failed) when `x64sc` isn't on `PATH`.

mod vice;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use sector64::convert::{convert_disk, Target};
use sector64::{Disk, FileType};

/// A blank 25-track CMD native partition: header at 1/1, BAM from 1/2,
/// the top directory at 1/34, and 1/0 to 1/34 in use (as
/// `tests/cmd_subdirs.rs` builds it).
fn blank() -> Disk {
    let mut d = vec![0u8; 1_658_880];
    let at = |t: usize, s: usize| ((t - 1) * 256 + s) * 256;
    d[at(1, 1)..at(1, 1) + 3].copy_from_slice(&[1, 34, b'H']);
    d[at(1, 1) + 4..at(1, 1) + 20].copy_from_slice(b"CMD DISK\xA0\xA0\xA0\xA0\xA0\xA0\xA0\xA0");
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
    let t1 = at(1, 2) + 0x20;
    d[t1..t1 + 4].fill(0);
    d[t1 + 4] = 0x1F;
    Disk::load(d).unwrap()
}

/// The file's name, at $C040.
const NAME: &[u8] = b"TOOLS/EDIT";

/// At $C000: LOAD NAME from drive 8 to the file's own address, keep the
/// flags (carry set = failed) at $FB and the end address at $FC/$FD, then
/// put $42 at $FE to say it's done.
#[rustfmt::skip]
const LOAD_IT: [u8; 0x27] = [
    0xA9, 0x01, 0xA2, 0x08, 0xA0, 0x01, 0x20, 0xBA, 0xFF, // C000 SETLFS 1,8,1
    0xA9, 10, 0xA2, 0x40, 0xA0, 0xC0, 0x20, 0xBD, 0xFF,   // C009 SETNAM NAME
    0xA9, 0x00, 0x20, 0xD5, 0xFF,                         // C012 LOAD
    0x08, 0x68, 0x85, 0xFB,                               // C017 PHP / PLA / STA $FB
    0x86, 0xFC, 0x84, 0xFD,                               // C01B STX $FC / STY $FD
    0xA9, 0x42, 0x85, 0xFE,                               // C01F LDA #$42 / STA $FE
    0x4C, 0x23, 0xC0,                                     // C023 JMP C023
    0x00,
];

#[test]
fn a_1581_loads_a_converted_subdirectory_file_by_its_path() {
    if !vice::available("x64sc") {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("vice_cmd_to_d81");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cfg")).unwrap();

    // EDIT loads at $2000: 5000 bytes of every value, over 20 blocks.
    let body: Vec<u8> = (0..5000u32).map(|i| (i * 7 + i / 256) as u8).collect();
    let edit = [&[0x00, 0x20][..], &body].concat();
    let mut cmd = blank();
    cmd.write_file("MENU", FileType::Prg, &[0x01, 0x08, 0, 0])
        .unwrap();
    cmd.make_subdirectory("TOOLS").unwrap();
    let tools = cmd
        .directory()
        .unwrap()
        .into_iter()
        .find(|e| e.name_raw.starts_with(b"TOOLS"))
        .unwrap();
    cmd.enter_subdirectory(&tools).unwrap();
    cmd.write_file("EDIT", FileType::Prg, &edit).unwrap();
    cmd.leave_to_top();

    let d81 = convert_disk(&cmd, Target::D81).unwrap();
    assert!(
        d81.copied.iter().any(|n| n == "TOOLS/EDIT"),
        "{:?}",
        d81.copied
    );
    let img = dir.join("cmd.d81");
    std::fs::write(&img, &d81.bytes).unwrap();

    let mut c64 = vice::Vice::start(
        &[
            "-drive8type".as_ref(),
            "1581".as_ref(),
            "-8".as_ref(),
            img.as_os_str(),
        ],
        &dir.join("cfg"),
    );
    c64.wait_for("READY.").unwrap();
    let mut code = LOAD_IT.to_vec();
    code.resize(0x40, 0xEA);
    code.extend_from_slice(NAME);
    for (i, chunk) in code.chunks(16).enumerate() {
        let hex: String = chunk.iter().map(|b| format!(" {b:02x}")).collect();
        c64.cmd(&format!("> {:04x}{hex}", 0xC000 + i * 16));
    }
    c64.type_line(b"SYS49152");
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        c64.run();
        std::thread::sleep(Duration::from_millis(300));
        if c64.memory(0x00FE, 0x00FE) == [0x42] {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the load didn't finish:\n{}",
            c64.screen()
        );
    }
    let flags = c64.memory(0x00FB, 0x00FD);
    assert_eq!(flags[0] & 1, 0, "LOAD failed (carry set)");
    let end = u16::from(flags[1]) | u16::from(flags[2]) << 8;
    assert_eq!(end, 0x2000 + body.len() as u16, "the end address");
    let loaded = c64.memory(0x2000, end - 1);
    let wrong = (0..body.len()).find(|&i| loaded[i] != body[i]);
    assert_eq!(wrong, None, "differs at this offset");
}
