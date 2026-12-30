//! Makes an **EasyFlash** cartridge (a CRT image, up to 1 MB) of many
//! programs, with a start menu that lists them and runs the one picked.
//!
//! An EasyFlash has 64 banks of 16K. Bank 0 holds the menu, a 6502 program
//! of our own (`easyflash/menu.asm`, assembled into `menu.bin`), and its
//! directory; the programs follow from bank 1, each at the start of a page.
//! The menu copies a program to where it loads, all of the C64's RAM
//! included, takes the cartridge out of memory and starts it, so it runs as
//! it would from a disk: BASIC with `RUN`, machine code at its load address.
//!
//! Written from the EasyFlash's published hardware description. Checked on
//! a C64 in VICE and against `cartconv` (`tests/vice_easyflash.rs`).

use crate::basic;
use crate::cartridge::{not_foreign, Start, BASIC_START, CBM80};
use crate::petscii::encode_char;

/// The most programs the menu lists.
pub const MOST: usize = 255;
/// The menu's code: 2K for ROML from its start, 1K for the end of ROMH.
const MENU: &[u8; 3072] = include_bytes!("easyflash/menu.bin");
/// A bank's bytes: ROML's 8K, then ROMH's.
const BANK: usize = 16 * 1024;
const BANKS: usize = 64;
const PAGE: usize = 256;
// Where things go in bank 0; `menu.asm` has the same numbers.
const COUNT: usize = 0x700;
const TITLE: usize = 0x701;
const FOOTER: usize = 0x729;
const LINE: usize = 40;
const DIRECTORY: usize = 0x800;
const RESET_CODE: usize = BANK - 1024;

/// A finished cartridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EasyFlash {
    /// The CRT image.
    pub crt: Vec<u8>,
    /// The programs in it, in the menu's order.
    pub programs: Vec<String>,
    /// Those left out: name and reason.
    pub skipped: Vec<(String, String)>,
    /// The 16K banks used, of 64.
    pub banks: usize,
}

/// How the menu starts `prg` (its load address, then its bytes), or why it
/// can't.
pub fn how_it_starts(prg: &[u8]) -> Result<Start, String> {
    let (load, body) = match prg.split_first_chunk::<2>() {
        Some((load, body)) if !body.is_empty() => (u16::from_le_bytes(*load), body),
        _ => return Err("the program is empty".into()),
    };
    if load < 0x0400 {
        return Err(format!(
            "it loads at ${load:04X}, over memory the C64 and the menu use"
        ));
    }
    if usize::from(load) + body.len() > 0x1_0000 {
        return Err("it runs past the end of the C64's memory".into());
    }
    if load == 0x8000 && body.get(4..9) == Some(&CBM80[..]) {
        return Err("it's a cartridge's own code: make a cartridge of it by itself".into());
    }
    not_foreign(load, prg)?;
    if load == BASIC_START && basic::detokenize(prg).is_some() {
        if basic::sys_first(prg).is_none() && usize::from(load) + body.len() > 0xA000 {
            return Err("it's too big for BASIC's memory".into());
        }
        return Ok(Start::Run);
    }
    if (0xA000..0xC000).contains(&load) || load >= 0xD000 {
        return Err(format!(
            "it loads at ${load:04X}, under the C64's own ROMs and chips, so it can't be \
             started there"
        ));
    }
    Ok(Start::Call(load))
}

/// Make a cartridge called `title` of `programs` (each a name and a PRG).
/// Programs that can't go in are left out and listed; with none left, the
/// error gives the first one's reason.
pub fn make(title: &str, programs: &[(String, Vec<u8>)]) -> Result<EasyFlash, String> {
    let mut rom = vec![0xFF; BANK];
    rom[..0x800].copy_from_slice(&MENU[..0x800]);
    rom[RESET_CODE..].copy_from_slice(&MENU[0x800..]);
    let mut names = Vec::new();
    let mut skipped = Vec::new();
    for (name, prg) in programs {
        match add(&mut rom, names.len(), name, prg) {
            Ok(()) => names.push(name.clone()),
            Err(e) => skipped.push((name.clone(), e)),
        }
    }
    if names.is_empty() {
        return Err(match skipped.first() {
            None => "there are no programs to put in it".into(),
            Some((name, why)) if skipped.len() == 1 => format!("\"{name}\": {why}"),
            Some((name, why)) => {
                format!("none of the programs can go in it; \"{name}\": {why}")
            }
        });
    }
    rom[COUNT] = names.len() as u8;
    screen_line(&mut rom[TITLE..TITLE + LINE], title);
    let s = if names.len() == 1 { "" } else { "S" };
    let footer = format!("{} PROGRAM{s} - RUN/STOP FOR BASIC", names.len());
    screen_line(&mut rom[FOOTER..FOOTER + LINE], &footer);
    let banks = rom.len().div_ceil(BANK);
    rom.resize(banks * BANK, 0xFF);
    Ok(EasyFlash {
        crt: image(title, &rom),
        programs: names,
        skipped,
        banks,
    })
}

/// Put a program after the others in `rom`, and in the directory as entry
/// `n`.
fn add(rom: &mut Vec<u8>, n: usize, name: &str, prg: &[u8]) -> Result<(), String> {
    let start = how_it_starts(prg)?;
    if n == MOST {
        return Err(format!("the menu lists {MOST} programs at most"));
    }
    let (load, body) = (u16::from_le_bytes([prg[0], prg[1]]), &prg[2..]);
    let at = rom.len().next_multiple_of(PAGE);
    if at + body.len() > BANKS * BANK {
        let left = BANKS * BANK - at.min(BANKS * BANK);
        return Err(format!(
            "it doesn't fit: it's {} bytes and there are {left} left",
            body.len()
        ));
    }
    rom.resize(at, 0xFF);
    rom.extend_from_slice(body);

    let mut e = [0x20u8; 32];
    for (to, c) in e[..16].iter_mut().zip(name.chars()) {
        *to = screen_code(encode_char(c));
    }
    e[16..18].copy_from_slice(&load.to_le_bytes());
    e[18] = (body.len() / PAGE) as u8;
    e[19] = (body.len() % PAGE) as u8;
    e[20] = (at / BANK) as u8;
    e[21] = 0x80 + (at % BANK / PAGE) as u8;
    let call = match start {
        Start::Call(a) => {
            e[22] = 1;
            a
        }
        Start::Run | Start::Itself => {
            e[22] = 0;
            0
        }
    };
    e[23..25].copy_from_slice(&call.to_le_bytes());
    let end = load.wrapping_add(body.len() as u16);
    e[25..27].copy_from_slice(&end.to_le_bytes());
    let blocks = format!("{:>5}", prg.len().div_ceil(254));
    e[27..].copy_from_slice(blocks.as_bytes()); // digits are their own screen codes
    let to = DIRECTORY + n * e.len();
    rom[to..to + e.len()].copy_from_slice(&e);
    Ok(())
}

/// The screen code that shows PETSCII code `c`; `?` for a control code.
fn screen_code(c: u8) -> u8 {
    match c {
        0x20..=0x3F => c,
        0x40..=0x5F => c - 0x40,
        0x60..=0x7F => c - 0x20,
        0xA0..=0xBF => c - 0x40,
        0xC0..=0xFE => c - 0x80,
        0xFF => 0x5E,
        _ => b'?',
    }
}

/// `text` in the middle of a line of the screen.
fn screen_line(line: &mut [u8], text: &str) {
    line.fill(0x20);
    let codes: Vec<u8> = text
        .chars()
        .take(line.len())
        .map(|c| screen_code(encode_char(c)))
        .collect();
    let from = (line.len() - codes.len()) / 2;
    line[from..from + codes.len()].copy_from_slice(&codes);
}

/// A CRT of the banks in `rom`, two 8K flash chips each.
fn image(name: &str, rom: &[u8]) -> Vec<u8> {
    let mut out = b"C64 CARTRIDGE   ".to_vec();
    out.extend(0x40u32.to_be_bytes());
    out.extend([1, 0]); // version 1.0
    out.extend([0, 32]); // an EasyFlash
    out.extend([1, 0]); // EXROM and GAME: it starts in Ultimax mode
    out.extend([0; 6]);
    let mut title: Vec<u8> = name.chars().take(31).map(encode_char).collect();
    title.resize(32, 0);
    out.extend(title);
    for (i, chip) in rom.chunks(BANK / 2).enumerate() {
        out.extend(b"CHIP");
        out.extend((chip.len() as u32 + 16).to_be_bytes());
        out.extend([0, 2]); // flash
        out.extend((i as u16 / 2).to_be_bytes());
        out.extend(if i % 2 == 0 { [0x80, 0] } else { [0xA0, 0] });
        out.extend((chip.len() as u16).to_be_bytes());
        out.extend(chip);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::Dialect;
    use crate::crt::parse_crt;
    use crate::tokenize::tokenize;

    fn ml(load: u16, len: usize) -> Vec<u8> {
        let mut prg = load.to_le_bytes().to_vec();
        prg.resize(2 + len, 0xEA);
        prg
    }

    #[test]
    fn programs_go_in_from_bank_1_and_are_listed() {
        let basic = tokenize("10 PRINT \"HI\"\n", Dialect::V2, Some(0x0801))
            .unwrap()
            .prg;
        let programs = [
            ("HELLO".to_string(), basic.clone()),
            ("BIG".to_string(), ml(0x1000, 40_000)),
            ("LAST".to_string(), ml(0xC000, 256)),
        ];
        let c = make("MY GAMES", &programs).unwrap();
        assert_eq!(c.programs, ["HELLO", "BIG", "LAST"]);
        assert!(c.skipped.is_empty());
        assert_eq!(c.banks, 1 + 3);
        let crt = parse_crt(&c.crt).unwrap();
        assert!(crt.notes.is_empty(), "{:?}", crt.notes);
        assert_eq!((crt.hardware, crt.exrom, crt.game), (32, 1, 0));
        assert_eq!((crt.name.as_str(), crt.chips.len()), ("MY GAMES", 8));
        assert_eq!((crt.chips[3].bank, crt.chips[3].load), (1, 0xA000));
        let menu = &crt.chips[0].data;
        assert_eq!(menu[COUNT], 3);
        let entry = &menu[DIRECTORY..][..32];
        assert_eq!(&entry[..6], [8, 5, 12, 12, 15, 0x20]);
        assert_eq!(entry[20..23], [1, 0x80, 0]);
        assert_eq!(&entry[27..], b"    1");
        assert!(crt.chips[2].data.starts_with(&basic[2..]));
        let last = &menu[DIRECTORY + 64..][..32];
        assert_eq!(last[16..20], [0, 0xC0, 1, 0]);
        assert_eq!(last[22..25], [1, 0, 0xC0]);
    }

    #[test]
    fn what_cannot_go_in_says_why() {
        let why = |prg: &[u8]| how_it_starts(prg).unwrap_err();
        assert!(why(&[1]).contains("empty"));
        assert!(why(&ml(0x0326, 9)).contains("the menu use"));
        assert!(why(&ml(0xFFFF, 2)).contains("past the end"));
        assert!(why(&ml(0xA000, 9)).contains("ROMs"));
        assert!(why(&ml(0xE000, 9)).contains("ROMs"));
        let vic = tokenize("10 PRINT\n", Dialect::V2, Some(0x1001)).unwrap();
        assert!(why(&vic.prg).contains("another machine"));
        assert_eq!(how_it_starts(&ml(0x0400, 0xFC00)), Ok(Start::Call(0x0400)));

        // The rest still go in; with none left it's an error.
        let programs = [("BAD".into(), ml(0xE000, 9)), ("OK".into(), ml(0x2000, 9))];
        let c = make("T", &programs).unwrap();
        assert_eq!((c.programs.len(), c.skipped[0].0.as_str()), (1, "BAD"));
        assert!(make("T", &programs[..1]).unwrap_err().contains("ROMs"));
        assert!(make("T", &[]).is_err());
    }

    #[test]
    fn it_fills_to_a_megabyte_and_255_programs() {
        // 63 banks of 16K hold 21 programs of 48K, and nothing more.
        let mut programs: Vec<_> = (0..21)
            .map(|i| (format!("P{i}"), ml(0x1000, 48 * 1024)))
            .collect();
        programs.push(("ONE MORE".into(), ml(0x1000, 1)));
        let c = make("FULL", &programs).unwrap();
        assert_eq!((c.programs.len(), c.banks), (21, 64));
        assert!(c.skipped[0].1.contains("0 left"), "{:?}", c.skipped);
        assert_eq!(c.crt.len(), 64 + 128 * (16 + 8192));

        let many: Vec<_> = (0..256).map(|i| (format!("{i}"), ml(0x1000, 1))).collect();
        let c = make("MANY", &many).unwrap();
        assert_eq!((c.programs.len(), c.skipped.len()), (255, 1));
        assert!(c.skipped[0].1.contains("255"));
        // The last entry stays clear of the 1K kept for the reset code.
        const { assert!(DIRECTORY + MOST * 32 <= RESET_CODE) };
    }
}
