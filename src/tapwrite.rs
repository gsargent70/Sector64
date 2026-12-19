//! Writes programs to a **TAP** in the C64's own (KERNAL) tape format: what
//! `SAVE` puts on a cassette, for TAPuino and other tape players, for a real
//! datasette, and for emulators. The reverse of [`crate::tapdecode`], which
//! describes the format.
//!
//! Checked by loading the tapes on a C64 in VICE (`tests/vice_tap.rs`).

use crate::container::ImportFile;
use crate::directory::FileType;
use crate::petscii::encode_char;

/// Pulse lengths as a TAP stores them, in eighths of a clock cycle: short,
/// medium and long (384, 528 and 688 cycles).
const SHORT: u8 = 0x30;
const MEDIUM: u8 = 0x42;
const LONG: u8 = 0x56;

/// Short pulses before a header (about ten seconds), before a program's
/// data (about two and a half), before each block's repeat, and after it.
const HEADER_LEADER: usize = 0x6A00;
const DATA_LEADER: usize = 0x1A00;
const REPEAT_LEADER: usize = 0x4F;
const TRAILER: usize = 0x4E;

/// The silence after each block, in cycles (a third of a second): time for
/// the motor to stop and start.
const GAP: u32 = 330_000;

/// Where a C64 keeps BASIC programs. `LOAD` puts a program saved from here
/// back at the start of BASIC; any other goes to its own address.
const BASIC_START: u16 = 0x0801;

/// Why `f` can't go on a tape, if it can't.
pub fn refusal(f: &ImportFile) -> Option<&'static str> {
    if f.file_type != FileType::Prg {
        return Some("only programs (PRG files) go on a tape");
    }
    match addresses(&f.data) {
        Some(_) => None,
        None if f.data.len() < 3 => Some("it's empty"),
        None => Some("it runs past the end of the C64's memory"),
    }
}

/// A program's start and end+1 addresses.
fn addresses(prg: &[u8]) -> Option<(u16, u16)> {
    let (load, body) = prg.split_first_chunk::<2>()?;
    if body.is_empty() {
        return None;
    }
    let start = u16::from_le_bytes(*load);
    let end = start.checked_add(u16::try_from(body.len()).ok()?)?;
    Some((start, end))
}

/// The tape being written: TAP data bytes.
struct Tape(Vec<u8>);

impl Tape {
    fn short(&mut self, n: usize) {
        self.0.resize(self.0.len() + n, SHORT);
    }

    /// A byte: its marker, eight bits from the lowest, and a check bit that
    /// makes the count of 1s odd.
    fn byte(&mut self, b: u8) {
        self.0.extend([LONG, MEDIUM]);
        let check = b.count_ones().is_multiple_of(2);
        for one in (0..8).map(|i| b >> i & 1 == 1).chain([check]) {
            self.0.extend(if one {
                [MEDIUM, SHORT]
            } else {
                [SHORT, MEDIUM]
            });
        }
    }

    /// A block, recorded twice, each with its countdown and checksum.
    fn block(&mut self, leader: usize, payload: &[u8]) {
        let sum = payload.iter().fold(0, |a, b| a ^ b);
        for (leader, count) in [(leader, 0x89u8), (REPEAT_LEADER, 0x09)] {
            self.short(leader);
            (0..9).for_each(|i| self.byte(count - i));
            payload.iter().for_each(|&b| self.byte(b));
            self.byte(sum);
            self.0.extend([LONG, SHORT]); // end of data
        }
        self.short(TRAILER);
        let gap = GAP.to_le_bytes();
        self.0.extend([0, gap[0], gap[1], gap[2]]);
    }
}

/// A TAP (version 1) of `files`, in order. Those [`refusal`] turns down are
/// left out.
pub fn write_tap(files: &[ImportFile]) -> Vec<u8> {
    let mut tape = Tape(Vec::new());
    for f in files.iter().filter(|f| refusal(f).is_none()) {
        let Some((start, end)) = addresses(&f.data) else {
            continue;
        };
        let mut header = vec![if start == BASIC_START { 1 } else { 3 }];
        header.extend(start.to_le_bytes());
        header.extend(end.to_le_bytes());
        header.extend(f.name.chars().take(16).map(encode_char));
        header.resize(192, b' ');
        tape.block(HEADER_LEADER, &header);
        tape.block(DATA_LEADER, &f.data[2..]);
    }
    let mut out = b"C64-TAPE-RAW".to_vec();
    out.extend([1, 0, 0, 0]); // version 1, a C64, PAL
    out.extend((tape.0.len() as u32).to_le_bytes());
    out.extend(tape.0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tap::parse_tap;
    use crate::tapdecode::tape_files;

    fn file(name: &str, file_type: FileType, data: Vec<u8>) -> ImportFile {
        ImportFile {
            name: name.into(),
            file_type,
            data,
            record_len: 0,
        }
    }

    #[test]
    fn programs_read_back_from_the_tape_as_they_went_on() {
        let basic: Vec<u8> = [0x01, 0x08].into_iter().chain(0..=255).collect();
        let files = [
            file("FIRST GAME", FileType::Prg, basic),
            file("A NAME OF 16 CHR", FileType::Prg, vec![0x00, 0xC0, 0x60]),
        ];
        let found = tape_files(&parse_tap(&write_tap(&files)).unwrap());
        let kinds: Vec<_> = found.files.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, [1, 3]);
        for (f, back) in files.iter().zip(&found.files) {
            assert_eq!(back.name, f.name);
            assert_eq!(back.data.as_ref(), Ok(&f.data));
        }
    }

    #[test]
    fn what_a_tape_cannot_hold_is_refused() {
        let why = |t, d| refusal(&file("X", t, d));
        assert!(why(FileType::Seq, vec![1, 2, 3]).unwrap().contains("PRG"));
        assert!(why(FileType::Prg, vec![]).unwrap().contains("empty"));
        assert!(why(FileType::Prg, vec![1, 8]).unwrap().contains("empty"));
        assert_eq!(why(FileType::Prg, vec![0xFE, 0xFF, 1]), None);
        let over = why(FileType::Prg, vec![0xFE, 0xFF, 1, 2]);
        assert!(over.unwrap().contains("memory"));
        assert_eq!(write_tap(&[file("X", FileType::Seq, vec![1])]).len(), 20);
    }
}
