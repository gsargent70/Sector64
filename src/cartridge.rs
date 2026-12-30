//! Makes a cartridge of a program: a generic 8K or 16K C64 cartridge (a
//! **CRT** image) that copies the program to where it loads and starts it
//! when the C64 is switched on.
//!
//! An 8K cartridge leaves BASIC in place, so a BASIC program runs from one
//! as it does from disk. A 16K one covers BASIC's ROM, and a generic
//! cartridge can't switch itself off, so from there only machine code runs:
//! a program at its load address, or one behind a `SYS` line, started at the
//! address the line gives.
//!
//! The start-up code calls the C64's own ROM routines (the KERNAL's reset
//! sequence, then BASIC's), at their documented addresses. Checked on a C64
//! in VICE, and against `cartconv` (`tests/vice_cartridge.rs`).

use crate::basic;
use crate::petscii::encode_char;

/// Where a C64 keeps BASIC programs.
pub(crate) const BASIC_START: u16 = 0x0801;
/// What marks a cartridge at $8004, so the C64 starts it.
pub(crate) const CBM80: [u8; 5] = [0xC3, 0xC2, 0xCD, 0x38, 0x30];
/// Where a cartridge's ROM begins.
const ROM: u16 = 0x8000;

/// How a cartridge starts its program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// With BASIC's RUN.
    Run,
    /// By calling this address.
    Call(u16),
    /// It's a cartridge's own code already, loaded at $8000.
    Itself,
}

impl std::fmt::Display for Start {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Start::Run => write!(f, "started with RUN"),
            Start::Call(a) => write!(f, "started at ${a:04X}"),
            Start::Itself => write!(f, "started by its own code"),
        }
    }
}

/// A finished cartridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cartridge {
    /// The CRT image.
    pub crt: Vec<u8>,
    /// 8 or 16.
    pub kib: usize,
    pub start: Start,
}

/// Make a cartridge of `prg` (its load address, then its bytes), named
/// `name`. `start` is the address to call, for machine code that doesn't
/// start where it loads. The error says why it can't be one.
pub fn make(name: &str, prg: &[u8], start: Option<u16>) -> Result<Cartridge, String> {
    let (load, body) = match prg.split_first_chunk::<2>() {
        Some((load, body)) if !body.is_empty() => (u16::from_le_bytes(*load), body),
        _ => return Err("the program is empty".into()),
    };
    if load == ROM && body.get(4..9) == Some(&CBM80[..]) {
        let kib =
            rom_size(body.len()).ok_or("it's bigger than the 16K a generic cartridge holds")?;
        return Ok(Cartridge {
            crt: image(name, body.to_vec(), kib),
            kib,
            start: Start::Itself,
        });
    }
    let first = usize::from(load);
    let end = first + body.len();
    if first < 0x0400 {
        return Err(format!(
            "it loads at ${first:04X}, over memory the C64 sets up as it starts"
        ));
    }
    if !(end <= 0x8000 || first >= 0xC000 && end <= 0xD000) {
        return Err(format!(
            "it loads at ${first:04X}-${:04X}, and a cartridge can only fill \
             $0400-$7FFF or $C000-$CFFF: the rest is covered by the cartridge or the \
             C64's own chips",
            end - 1
        ));
    }
    if start.is_none() {
        not_foreign(load, prg)?;
    }
    let is_basic = load == BASIC_START && basic::detokenize(prg).is_some();
    // With BASIC's ROM there (8K) and then without it (16K).
    let small = match start {
        Some(a) => Start::Call(a),
        None if is_basic => Start::Run,
        None => Start::Call(load),
    };
    let rom = code(small, load, body, true);
    if rom.len() <= 8192 {
        return Ok(Cartridge {
            crt: image(name, rom, 8),
            kib: 8,
            start: small,
        });
    }
    let big = match (small, basic::sys_first(prg)) {
        (Start::Run, Some(a)) => Start::Call(a),
        (Start::Run, None) => {
            return Err(
                "a BASIC program has to fit an 8K cartridge (a 16K one covers BASIC), and \
                 this one doesn't"
                    .into(),
            )
        }
        (s, _) => s,
    };
    let rom = code(big, load, body, false);
    if rom.len() > 16384 {
        return Err(format!(
            "it's {} bytes too big for a 16K cartridge",
            rom.len() - 16384
        ));
    }
    Ok(Cartridge {
        crt: image(name, rom, 16),
        kib: 16,
        start: big,
    })
}

/// Refuse a BASIC program that loads where a C64's don't.
pub(crate) fn not_foreign(load: u16, prg: &[u8]) -> Result<(), String> {
    if load != BASIC_START && basic::linked_at(prg).is_some() {
        return Err(format!(
            "it's a BASIC program that loads at ${load:04X}, and a C64's load at \
             ${BASIC_START:04X}: it was written for another machine or memory layout"
        ));
    }
    Ok(())
}

/// The cartridge size, in KiB, that holds this many bytes.
fn rom_size(len: usize) -> Option<usize> {
    match len {
        0..=8192 => Some(8),
        8193..=16384 => Some(16),
        _ => None,
    }
}

/// The ROM's bytes: the cartridge header, the start-up code, the program.
/// `basic` says whether BASIC's ROM is there to call.
fn code(start: Start, load: u16, body: &[u8], basic: bool) -> Vec<u8> {
    // The code's length doesn't depend on the numbers in it, so a first
    // pass says where the program after it begins.
    let len = startup(start, load, body.len(), 0, basic).len();
    let mut rom = startup(start, load, body.len(), ROM + len as u16, basic);
    rom.extend_from_slice(body);
    rom
}

fn startup(start: Start, load: u16, len: usize, from: u16, basic: bool) -> Vec<u8> {
    let [from_lo, from_hi] = from.to_le_bytes();
    let [load_lo, load_hi] = load.to_le_bytes();
    let [len_lo, len_hi] = (len as u16).to_le_bytes();
    let [end_lo, end_hi] = load.wrapping_add(len as u16).to_le_bytes();
    let mut c = vec![0x09, 0x80]; // started at the code just after this header
    c.extend([0xBC, 0xFE]); // RESTORE: back to what was running
    c.extend(CBM80);
    c.extend([0xA2, 0x05, 0x8E, 0x16, 0xD0]); // LDX #5, STX $D016
    c.extend([0x20, 0xA3, 0xFD]); // the KERNAL's reset: the chips,
    c.extend([0x20, 0x50, 0xFD]); // memory,
    c.extend([0x20, 0x15, 0xFD]); // its vectors,
    c.extend([0x20, 0x5B, 0xFF]); // and the screen
    c.push(0x58); // CLI
    if basic {
        c.extend([0x20, 0x53, 0xE4]); // BASIC's vectors,
        c.extend([0x20, 0xBF, 0xE3]); // its memory,
        c.extend([0x20, 0x44, 0xA6]); // and NEW
    }
    c.extend([0xA2, 0xFB, 0x9A]); // LDX #$FB, TXS
                                  // Copy the program: $FB from, $FD to, X whole pages, then the rest.
    for (value, at) in [
        (from_lo, 0xFB),
        (from_hi, 0xFC),
        (load_lo, 0xFD),
        (load_hi, 0xFE),
        (end_lo, 0x2D), // where it ends, as LOAD leaves it
        (end_hi, 0x2E),
        (end_lo, 0xAE),
        (end_hi, 0xAF),
    ] {
        c.extend([0xA9, value, 0x85, at]);
    }
    c.extend([0xA0, 0x00, 0xA2, len_hi, 0xF0, 0x0E]); // LDY #0, LDX #pages, BEQ rest
    c.extend([0xB1, 0xFB, 0x91, 0xFD, 0xC8, 0xD0, 0xF9]); // a page
    c.extend([0xE6, 0xFC, 0xE6, 0xFE, 0xCA, 0xD0, 0xF2]); // the next one
    c.extend([0xC0, len_lo, 0xF0, 0x07]); // rest: CPY #bytes, BEQ done
    c.extend([0xB1, 0xFB, 0x91, 0xFD, 0xC8, 0xD0, 0xF5]);
    match start {
        Start::Call(a) => {
            let [lo, hi] = a.to_le_bytes();
            c.extend([0x20, lo, hi]);
            if basic {
                c.extend([0x6C, 0x02, 0xA0]); // when it returns: READY.
            } else {
                let here = (ROM + c.len() as u16).to_le_bytes();
                c.extend([0x4C, here[0], here[1]]); // nowhere to go: stay
            }
        }
        Start::Run | Start::Itself => {
            c.extend([0x20, 0x59, 0xA6]); // CLR, from the program's start
            c.extend([0x20, 0x33, 0xA5]); // its line links
            c.extend([0x4C, 0xAE, 0xA7]); // and run it
        }
    }
    c
}

/// A CRT of one ROM, filled up to `kib` (8 or 16).
fn image(name: &str, mut rom: Vec<u8>, kib: usize) -> Vec<u8> {
    rom.resize(kib * 1024, 0xFF);
    let mut out = b"C64 CARTRIDGE   ".to_vec();
    out.extend(0x40u32.to_be_bytes());
    out.extend([1, 0]); // version 1.0
    out.extend([0, 0]); // a generic cartridge
    out.extend([0, u8::from(kib == 8)]); // EXROM and GAME: 8K or 16K
    out.extend([0; 6]);
    let mut title: Vec<u8> = name.chars().take(31).map(encode_char).collect();
    title.resize(32, 0);
    out.extend(title);
    out.extend(b"CHIP");
    out.extend((rom.len() as u32 + 16).to_be_bytes());
    out.extend([0, 0, 0, 0]); // ROM, bank 0
    out.extend(ROM.to_be_bytes());
    out.extend((rom.len() as u16).to_be_bytes());
    out.extend(rom);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::Dialect;
    use crate::crt::parse_crt;
    use crate::tokenize::tokenize;

    fn basic_of(text: &str) -> Vec<u8> {
        tokenize(text, Dialect::V2, Some(BASIC_START)).unwrap().prg
    }

    #[test]
    fn the_size_and_start_follow_from_the_program() {
        let hello = basic_of("10 PRINT \"HI\"\n");
        let c = make("HELLO", &hello, None).unwrap();
        assert_eq!((c.kib, c.start), (8, Start::Run));
        let crt = parse_crt(&c.crt).unwrap();
        assert!(crt.notes.is_empty());
        assert_eq!((crt.mode(), crt.name.as_str()), (Some("8K game"), "HELLO"));
        assert_eq!((crt.chips.len(), crt.chips[0].data.len()), (1, 8192));

        // Machine code behind a SYS line: RUN from 8K, called from 16K.
        let mut game = basic_of("10 SYS 2061\n");
        game.resize(5000, 0xEA);
        assert_eq!(make("G", &game, None).unwrap().start, Start::Run);
        game.resize(12_000, 0xEA);
        let c = make("G", &game, None).unwrap();
        assert_eq!((c.kib, c.start), (16, Start::Call(2061)));
        assert_eq!(parse_crt(&c.crt).unwrap().mode(), Some("16K game"));

        let ml = [0x00, 0xC0, 0x60];
        assert_eq!(make("M", &ml, None).unwrap().start, Start::Call(0xC000));
        let c = make("M", &ml, Some(0xC123)).unwrap();
        assert_eq!(c.start, Start::Call(0xC123));
    }

    #[test]
    fn what_cannot_be_a_cartridge_says_why() {
        let why = |load: u16, len: usize| {
            let prg: Vec<u8> = load
                .to_le_bytes()
                .into_iter()
                .chain(vec![0xEA; len])
                .collect();
            make("X", &prg, None).unwrap_err()
        };
        assert!(why(0x0801, 0).contains("empty"));
        assert!(why(0x0326, 10).contains("sets up as it starts"));
        assert!(why(0x7FFF, 2).contains("$7FFF-$8000"));
        assert!(why(0xCFFF, 2).contains("the C64's own chips"));
        assert!(why(0x1000, 16384).contains("too big"));
        assert!(make("X", &[1], None).is_err());
        // BASIC that needs BASIC, and is over 8K.
        let long: String = (1..900).map(|n| format!("{n} PRINT \"A\"\n")).collect();
        let e = make("X", &basic_of(&long), None).unwrap_err();
        assert!(e.contains("has to fit an 8K"), "{e}");
        // A SYS further in doesn't make it machine code.
        let e = make("X", &basic_of(&format!("{long}950 SYS 2061\n")), None).unwrap_err();
        assert!(e.contains("has to fit an 8K"), "{e}");
    }

    #[test]
    fn a_program_that_is_a_cartridge_already_is_only_wrapped() {
        let mut rom = vec![0x09, 0x80, 0x09, 0x80];
        rom.extend(CBM80);
        rom.extend([0x4C, 0x09, 0x80]);
        let prg: Vec<u8> = [0x00, 0x80].into_iter().chain(rom.clone()).collect();
        let c = make("ROM", &prg, None).unwrap();
        assert_eq!((c.kib, c.start), (8, Start::Itself));
        assert!(parse_crt(&c.crt).unwrap().chips[0].data.starts_with(&rom));
    }

    /// BASIC for another machine has nothing a C64 could call; machine code
    /// at the same address, or a `start` given, is taken as it is.
    #[test]
    fn basic_for_another_machine_is_refused() {
        for load in [0x0401, 0x1001, 0x1201, 0x1C01, 0x4001] {
            let prg = tokenize("10 PRINT \"HI\"\n", Dialect::V2, Some(load))
                .unwrap()
                .prg;
            let e = make("X", &prg, None).map(|c| c.start).unwrap_err();
            let said = format!("BASIC program that loads at ${load:04X}");
            assert!(e.contains(&said), "{e}");
            assert_eq!(
                make("X", &prg, Some(0x2000)).unwrap().start,
                Start::Call(0x2000)
            );
            // LDA #0 / STA $D020 / RTS, then zeros: it even splits into lines.
            let [lo, hi] = load.to_le_bytes();
            let ml = [lo, hi, 0xA9, 0x00, 0x8D, 0x20, 0xD0, 0x60, 0, 0, 0, 0];
            assert_eq!(make("X", &ml, None).unwrap().start, Start::Call(load));
        }
    }
}
