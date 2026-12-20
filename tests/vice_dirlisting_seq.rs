//! The directory exported as PETSCII (VIEW-17), printed on a C64 in VICE
//! as a SEQ file: the screen is the screen `LOAD"$",8` and `LIST` give for
//! the same disk, character for character and colour for colour (hand
//! test 39). The disk has directory art: separators of graphic characters,
//! a reversed name and a locked file. Skipped (not failed) when `x64sc`
//! isn't on `PATH`.

mod vice;

use std::path::{Path, PathBuf};

use sector64::dirlisting::{c64_listing, to_petscii};
use sector64::{Disk, FileType};

/// The listed disk, as directory art might have it.
fn art_disk() -> Disk {
    let mut d = Disk::format("ART DISK", "AR");
    d.write_file("HELLO", FileType::Prg, &[1; 3000]).unwrap();
    // Graphic characters (shifted and Commodore-key ones).
    let mut top = [0xA0u8; 16];
    top[..8].copy_from_slice(&[0xB0, 0xC3, 0xC3, 0xC3, 0xC3, 0xC3, 0xC3, 0xAE]);
    d.add_separator(top, Some(0)).unwrap();
    // A reversed name: RVS ON inside the quotes, as art does.
    let mut rev = [0xA0u8; 16];
    rev[..6].copy_from_slice(&[0x12, b'G', b'A', b'M', b'E', 0x92]);
    d.add_separator(rev, Some(1)).unwrap();
    d.add_separator([0xC0; 16], Some(2)).unwrap();
    d.write_file("NOTES", FileType::Seq, &[3; 100]).unwrap();
    d.set_locked(4, true).unwrap();
    d
}

/// The file's name, at $C040.
const NAME: &[u8] = b"LISTING,S,R";

/// At $C000: open 2,9,2,NAME, then print every byte until the end.
#[rustfmt::skip]
const PRINT_SEQ: [u8; 0x36] = [
    0xA9, 0x02, 0xA2, 0x09, 0xA0, 0x02, 0x20, 0xBA, 0xFF, // C000 SETLFS 2,9,2
    0xA9, 11, 0xA2, 0x40, 0xA0, 0xC0, 0x20, 0xBD, 0xFF,   // C009 SETNAM NAME
    0x20, 0xC0, 0xFF,                                     // C012 OPEN
    0xA2, 0x02, 0x20, 0xC6, 0xFF,                         // C015 CHKIN 2
    0x20, 0xCF, 0xFF, 0x48,                               // C01A CHRIN / PHA
    0x20, 0xB7, 0xFF, 0x85, 0xFB,                         // C01E READST / STA $FB
    0x68, 0x20, 0xD2, 0xFF,                               // C023 PLA / CHROUT
    0xA5, 0xFB, 0xF0, 0xEF,                               // C027 LDA $FB / BEQ C01A
    0x20, 0xCC, 0xFF,                                     // C02B CLRCHN
    0xA9, 0x02, 0x20, 0xC3, 0xFF,                         // C02E CLOSE 2
    0x4C, 0x33, 0xC0,                                     // C033 JMP C033
];

/// The screen as screen codes and colours, rows `rows`.
fn rows(c64: &mut vice::Vice, rows: std::ops::Range<usize>) -> (Vec<u8>, Vec<u8>) {
    let from = 0x0400 + rows.start as u16 * 40;
    let to = 0x0400 + rows.end as u16 * 40 - 1;
    let screen = c64.memory(from, to);
    let colour = c64
        .memory(from + 0xD400, to + 0xD400)
        .iter()
        .map(|c| c & 15)
        .collect();
    (screen, colour)
}

/// Rows 1 on, after `line` (with the screen cleared first) runs on a C64
/// with `art` in drive 8 and `seq` in drive 9, as far as "BLOCKS FREE.".
fn shown(
    art: &Path,
    seq: &Path,
    cfg: &Path,
    line: &[u8],
    code: &[u8],
    n: usize,
) -> (Vec<u8>, Vec<u8>) {
    let mut c64 = vice::Vice::start(
        &[
            "-drive8type".as_ref(),
            "1541".as_ref(),
            "-8".as_ref(),
            art.as_os_str(),
            "-drive9type".as_ref(),
            "1541".as_ref(),
            "-9".as_ref(),
            seq.as_os_str(),
        ],
        cfg,
    );
    c64.wait_for("READY.").unwrap();
    for (i, chunk) in code.chunks(16).enumerate() {
        let hex: String = chunk.iter().map(|b| format!(" {b:02x}")).collect();
        c64.cmd(&format!("> {:04x}{hex}", 0xC000 + i * 16));
    }
    c64.type_line(line);
    c64.run();
    c64.wait_for("BLOCKS FREE.")
        .unwrap_or_else(|s| panic!("no BLOCKS FREE. after {line:?}:\n{s}"));
    rows(&mut c64, 1..1 + n)
}

#[test]
fn the_petscii_export_prints_as_list_shows_it() {
    if !vice::available("x64sc") {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("vice_dirlisting_seq");
    let _ = std::fs::remove_dir_all(&dir);
    let cfg = dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();

    let art = art_disk();
    let listing = to_petscii(&c64_listing(&art).unwrap());
    let n = listing.iter().filter(|&&b| b == 0x0D).count();
    assert!(n >= 7 && n < 24, "{n} lines: fits the screen unscrolled");
    let art_img = dir.join("art.d64");
    std::fs::write(&art_img, art.as_bytes()).unwrap();
    let mut out = Disk::format("EXPORT", "EX");
    out.write_file("LISTING", FileType::Seq, &listing).unwrap();
    let seq_img = dir.join("seq.d64");
    std::fs::write(&seq_img, out.as_bytes()).unwrap();

    let mut code = PRINT_SEQ.to_vec();
    code.resize(0x40, 0xEA);
    code.extend_from_slice(NAME);

    // The clear-screen code first, so both start at the top.
    let printed = shown(&art_img, &seq_img, &cfg, b"\x93SYS49152", &code, n);
    let listed_load = {
        let mut c64 = vice::Vice::start(
            &[
                "-drive8type".as_ref(),
                "1541".as_ref(),
                "-8".as_ref(),
                art_img.as_os_str(),
            ],
            &cfg,
        );
        c64.wait_for("READY.").unwrap();
        c64.type_line(b"LOAD\"$\",8");
        c64.run();
        let shown = c64.wait_for("LOADING").unwrap();
        assert!(!shown.contains("ERROR"), "{shown}");
        // READY. again after LOADING.
        loop {
            let s = c64.screen();
            if s.split("LOADING")
                .nth(1)
                .is_some_and(|t| t.contains("READY."))
            {
                break;
            }
            c64.run();
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        c64.type_line(b"\x93LIST");
        c64.run();
        c64.wait_for("BLOCKS FREE.").unwrap();
        // LIST starts with an empty line.
        assert_eq!(rows(&mut c64, 1..2).0, [32; 40]);
        rows(&mut c64, 2..2 + n)
    };
    let text = |s: &[u8]| -> String {
        s.chunks(40)
            .map(|r| {
                r.iter()
                    .map(|&c| {
                        if (1..=26).contains(&(c & 0x7F)) || (32..64).contains(&(c & 0x7F)) {
                            char::from(if c & 0x7F < 32 {
                                c & 0x7F | 0x40
                            } else {
                                c & 0x7F
                            })
                        } else {
                            '.'
                        }
                    })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(
        printed.0,
        listed_load.0,
        "printed:\n{}\nlisted:\n{}",
        text(&printed.0),
        text(&listed_load.0)
    );
    assert_eq!(printed.1, listed_load.1, "colours");
    // The art is there: reversed and graphic characters both.
    assert!(printed.0.iter().any(|&c| c >= 0x80), "no reversed cells");
    assert!(
        printed.0.iter().any(|&c| (0x40..0x80).contains(&c)),
        "no graphic cells"
    );
}
