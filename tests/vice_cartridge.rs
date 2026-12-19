//! The cartridges Sector64 makes (`src/cartridge.rs`), started on a C64 in
//! VICE (`x64sc`) and read by `cartconv`. Skipped (not failed) without them.

mod vice;

use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::basic::Dialect;
use sector64::cartridge::{make, Start};
use sector64::tokenize::tokenize;

fn dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("vice_cartridge")
        .join(tag);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cfg")).unwrap();
    dir
}

/// A C64 switched on with a cartridge of `prg` in it.
fn boot(dir: &Path, prg: &[u8], kib: usize, start: Start) -> vice::Vice {
    let c = make("TEST", prg, None).unwrap();
    assert_eq!((c.kib, c.start), (kib, start));
    let crt = dir.join("test.crt");
    std::fs::write(&crt, &c.crt).unwrap();
    vice::Vice::start(&["-cartcrt".as_ref(), crt.as_os_str()], &dir.join("cfg"))
}

fn expect(c64: &mut vice::Vice, text: &str) -> String {
    c64.wait_for(text)
        .unwrap_or_else(|s| panic!("no {text}:\n{s}"))
}

/// Machine code that prints `text` through the KERNAL, at `at`.
fn printer(at: u16, text: &str) -> Vec<u8> {
    let [lo, hi] = (at + 14).to_le_bytes();
    // LDX #0; loop: LDA text,X; BEQ end; JSR $FFD2; INX; BNE loop; end: RTS
    let mut code = vec![
        0xA2, 0, 0xBD, lo, hi, 0xF0, 6, 0x20, 0xD2, 0xFF, 0xE8, 0xD0, 0xF5,
    ];
    code.push(0x60);
    code.extend(text.bytes());
    code.push(0);
    code
}

#[test]
fn a_basic_program_runs_from_an_8k_cartridge() {
    if !vice::available("x64sc") {
        return;
    }
    // Variables, strings, an array and a GOTO: all of BASIC's memory.
    let text = "10 DIM A(20):FOR I=0 TO 20:A(I)=I:NEXT\n\
                20 T=T+A(N):N=N+1:IF N<21 GOTO 20\n\
                30 A$=\"TOTAL\"+STR$(T):PRINT A$\n";
    let prg = tokenize(text, Dialect::V2, Some(0x0801)).unwrap().prg;
    let mut c64 = boot(&dir("basic"), &prg, 8, Start::Run);
    let shown = expect(&mut c64, "TOTAL 210");
    assert!(!shown.contains("ERROR"), "{shown}");
    // It ends at READY., and the program is there to list and run again.
    let end = 0x0801 + prg.len() as u16 - 2;
    assert!(c64.memory(0x0801, end - 1) == prg[2..]);
    expect(&mut c64, "READY.");
    c64.cmd("f 0400 07e7 20");
    c64.type_line(b"\x93RUN");
    c64.run();
    expect(&mut c64, "TOTAL 210");
}

#[test]
fn machine_code_is_called_and_comes_back_to_basic() {
    if !vice::available("x64sc") {
        return;
    }
    let prg = [vec![0x00, 0xC0], printer(0xC000, "FROM C000")].concat();
    let mut c64 = boot(&dir("ml"), &prg, 8, Start::Call(0xC000));
    expect(&mut c64, "FROM C000");
    expect(&mut c64, "READY.");
}

#[test]
fn a_big_program_behind_a_sys_line_runs_from_16k() {
    if !vice::available("x64sc") {
        return;
    }
    let mut prg = tokenize("10 SYS 2064\n", Dialect::V2, Some(0x0801))
        .unwrap()
        .prg;
    prg.resize(2 + 2064 - 0x0801, 0);
    prg.extend(printer(2064, "FROM 16K"));
    // Filled to exactly what fits, so the copy's last byte counts.
    let mut x = 1u32;
    while make("TEST", &prg, None).is_ok() {
        x = x.wrapping_mul(69069).wrapping_add(1);
        prg.push((x >> 16) as u8);
    }
    prg.pop();
    assert!(prg.len() > 16_000);
    let mut c64 = boot(&dir("16k"), &prg, 16, Start::Call(2064));
    expect(&mut c64, "FROM 16K");
    let end = 0x0801 + prg.len() as u16 - 2;
    assert!(c64.memory(0x0801, end - 1) == prg[2..]);
}

#[test]
fn every_length_around_a_page_is_copied_whole() {
    if !vice::available("x64sc") {
        return;
    }
    for len in [255usize, 256, 257, 512] {
        let mut prg = [vec![0x00, 0x20], printer(0x2000, "COPIED")].concat();
        prg.resize(2 + len, 0x5A);
        let mut c64 = boot(&dir("page"), &prg, 8, Start::Call(0x2000));
        expect(&mut c64, "COPIED");
        let end = 0x2000 + len as u16;
        assert!(c64.memory(0x2000, end - 1) == prg[2..], "{len}");
        assert_ne!(c64.memory(end, end), [0x5A], "{len}: one too many");
    }
}

#[test]
fn cartconv_reads_both_sizes() {
    let dir = dir("cartconv");
    for (len, want) in [
        (100, ["exrom: 0 game: 1", "$2000"]),
        (9000, ["exrom: 0 game: 0", "$4000"]),
    ] {
        let prg: Vec<u8> = [0x00, 0x20].into_iter().chain(vec![0xEA; len]).collect();
        let crt = dir.join("c.crt");
        std::fs::write(&crt, make("MY CART", &prg, None).unwrap().crt).unwrap();
        let Ok(o) = Command::new("cartconv").arg("-f").arg(&crt).output() else {
            eprintln!("skipping: cartconv (VICE) not found on PATH");
            return;
        };
        let text = String::from_utf8_lossy(&o.stdout).into_owned();
        let lower = text.to_lowercase();
        assert!(
            lower.contains("my cart") && lower.contains("generic"),
            "{text}"
        );
        for w in want {
            assert!(lower.contains(w), "no {w} in {text}");
        }
    }
}
