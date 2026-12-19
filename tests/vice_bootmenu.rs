//! The boot menu run on a C64 in VICE (`x64sc`, no window, no sound).
//!
//! Builds a disk with a BASIC program and a machine-code one, adds a boot
//! menu, autostarts the disk, and drives the C64 through VICE's remote
//! monitor (one connection, as VICE prefers): wait for the menu's WHICH
//! prompt in screen RAM, put a number and RETURN in the keyboard buffer,
//! then wait for the chosen program's own output. Skipped (not failed)
//! when `x64sc` isn't on `PATH`.

mod vice;

use std::path::{Path, PathBuf};

use sector64::basic::Dialect;
use sector64::tokenize::tokenize;
use sector64::{Disk, FileType};

fn pick(disk: &Path, choice: &str, expect: &str, cfg: &Path) -> Result<String, String> {
    let mut c64 = vice::Vice::start(&["-autostart".as_ref(), disk.as_os_str()], cfg);
    c64.wait_for("WHICH")
        .map_err(|s| format!("no WHICH prompt:\n{s}"))?;
    c64.type_line(choice.as_bytes());
    c64.run();
    c64.wait_for(expect)
}

#[test]
fn the_boot_menu_loads_and_starts_the_program_picked() {
    if !vice::available("x64sc") {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("vice_bootmenu");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cfg")).unwrap();

    let basic = tokenize("10 PRINT \"PICKED GAME ONE\"\n", Dialect::V2, Some(0x0801))
        .unwrap()
        .prg;
    // At $C000: write "ML" to screen row 10, then RTS.
    let ml = [
        0x00, 0xC0, 0xA9, 0x0D, 0x8D, 0x90, 0x05, 0xA9, 0x0C, 0x8D, 0x91, 0x05, 0x60,
    ];
    let mut d = Disk::format("MY GAMES", "G1");
    d.write_file("GAME ONE", FileType::Prg, &basic).unwrap();
    d.write_file("NOTES", FileType::Seq, b"not listed").unwrap();
    d.write_file("ML TOOL", FileType::Prg, &ml).unwrap();
    assert_eq!(d.add_boot_menu("MENU").unwrap(), 2);
    let disk = dir.join("menu.d64");
    std::fs::write(&disk, d.as_bytes()).unwrap();

    // 1: a BASIC program, started with RUN.
    let s = pick(&disk, "1", "PICKED GAME ONE", &dir.join("cfg")).unwrap_or_else(|s| panic!("{s}"));
    assert!(
        s.contains("LOAD\"GAME ONE\",8,1") && s.contains("\nRUN"),
        "{s}"
    );
    // 2: machine code at $C000, started with SYS.
    let s = pick(&disk, "2", "\nML", &dir.join("cfg")).unwrap_or_else(|s| panic!("{s}"));
    assert!(s.contains("SYS 49152"), "{s}");
}
