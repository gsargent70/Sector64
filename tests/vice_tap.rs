//! The TAPs Sector64 writes, loaded from tape on a C64 in VICE (`x64sc`)
//! and compared in memory. Skipped (not failed) when `x64sc` isn't on `PATH`.

mod vice;

use std::path::PathBuf;

use sector64::convert::{convert_disk, Target};
use sector64::{Disk, FileType};

/// The screen-clear code, then LOAD.
const CLEAR_LOAD: &[u8] = b"\x93LOAD";

#[test]
fn a_c64_loads_each_program_from_the_tape_as_it_was() {
    if !vice::available("x64sc") {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("vice_tap");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cfg")).unwrap();

    // Every byte value, so every bit pattern; one at BASIC's start, one not.
    let body: Vec<u8> = (0..700u32).map(|i| (i * 7 + i / 256) as u8).collect();
    // (The first two bytes are an end of program, so BASIC leaves the rest.)
    let one = [&[0x01, 0x08, 0x00, 0x00][..], &body].concat();
    let two = [&[0x00, 0xC0][..], &body[100..]].concat();
    let mut d = Disk::format("TAPE", "T1");
    d.write_file("ONE", FileType::Prg, &one).unwrap();
    d.write_file("NOTES", FileType::Seq, b"left out").unwrap();
    d.write_file("TWO", FileType::Prg, &two).unwrap();
    let c = convert_disk(&d, Target::Tap).unwrap();
    assert_eq!(c.copied, ["ONE", "TWO"]);
    assert_eq!(c.skipped.len(), 1);
    let tap = dir.join("out.tap");
    std::fs::write(&tap, &c.bytes).unwrap();

    let mut c64 = vice::Vice::start(&["-1".as_ref(), tap.as_os_str()], &dir.join("cfg"));
    c64.wait_for("READY.").unwrap();
    for (found, start, data) in [("FOUND ONE", 0x0801, &one), ("FOUND TWO", 0xC000, &two)] {
        // Clear the screen and LOAD, with PLAY pressed on the datasette.
        c64.type_line(CLEAR_LOAD);
        c64.cmd("tapectrl 1");
        c64.run();
        let end = start + data.len() as u16 - 2;
        let mut until = |text| {
            c64.wait_for(text)
                .unwrap_or_else(|s| panic!("no {text}:\n{s}"))
        };
        until(found);
        let shown = until("READY.");
        assert!(!shown.contains("ERROR"), "{shown}");
        let loaded = c64.memory(start, end - 1);
        let wrong = (0..loaded.len()).find(|&i| loaded[i] != data[i + 2]);
        assert_eq!(wrong, None, "{found}: differs at this offset");
    }
}
