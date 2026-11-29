//! Files on a tape: the C64's own (KERNAL) tape format, decoded from a TAP
//! image's pulses.
//!
//! Written from the documented KERNAL encoding:
//! - Pulses come in three lengths, short, medium and long (about 2:3:4 at
//!   normal speed). A tape's speed varies, so the lengths are measured from
//!   each block's leader, a long run of short pulses.
//! - A byte is a long-medium marker, then 8 data bits (least significant
//!   first) and a check bit, each bit a pair: short-medium is 0,
//!   medium-short is 1. A long-short pair ends the block.
//! - A block starts with a countdown ($89 down to $81 for the first copy,
//!   $09 to $01 for the repeat) and ends with the XOR of its bytes.
//! - Every block is recorded twice. A file is a 192-byte header block
//!   (type, start and end address, name), then a data block with the
//!   program's bytes.
//!
//! Most commercial tapes put only a small loader in this format, and the
//! game after it in a faster "turbo" format of their own; what isn't in the
//! KERNAL format is reported as such rather than guessed at.

use crate::tap::TapImage;

/// One block's bytes (countdown removed), and whether it's the repeat copy.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Block {
    repeat: bool,
    /// The payload and, last, the checksum byte.
    bytes: Vec<u8>,
}

impl Block {
    /// The payload, if its checksum is right.
    fn payload(&self) -> Option<&[u8]> {
        let (sum, body) = self.bytes.split_last()?;
        (body.iter().fold(0u8, |a, &b| a ^ b) == *sum).then_some(body)
    }
}

/// A program found on a tape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TapeFile {
    /// The name in its header (PETSCII, trailing spaces removed), as text.
    pub name: String,
    /// The header's file type: 1 a BASIC (relocatable) program, 3 a machine
    /// code one, 4 a data file.
    pub kind: u8,
    /// The start and end+1 addresses the header gives.
    pub start: u16,
    pub end: u16,
    /// The file as a PRG (two-byte load address, then the bytes), or why
    /// it couldn't be read.
    pub data: Result<Vec<u8>, String>,
}

/// What reading a tape found: its KERNAL-format files, and how much of it
/// (in pulses) wasn't in that format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TapeContents {
    pub files: Vec<TapeFile>,
    pub other_pulses: usize,
}

/// A pulse, by length, against the short length `s`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum P {
    S,
    M,
    L,
    /// Too long to be data: a gap.
    Gap,
}

fn classify(cycles: u32, s: f64) -> P {
    let r = f64::from(cycles) / s;
    if cycles == 0 || r > 2.4 {
        P::Gap
    } else if r < 1.19 {
        P::S
    } else if r < 1.58 {
        P::M
    } else {
        P::L
    }
}

/// The short pulse's length, if a leader (a run of `min` or more pulses
/// within 15% of each other) starts at `at`.
fn leader_at(pulses: &[u32], at: usize, min: usize) -> Option<f64> {
    let first = f64::from(*pulses.get(at)?);
    if first == 0.0 {
        return None;
    }
    let run = pulses[at..]
        .iter()
        .take_while(|&&p| (f64::from(p) - first).abs() <= first * 0.15)
        .count();
    if run < min {
        return None;
    }
    let sum: f64 = pulses[at..at + run].iter().map(|&p| f64::from(p)).sum();
    Some(sum / run as f64)
}

/// Decode one block from just after its leader: bytes until the end-of-data
/// marker. Returns the bytes and where reading stopped.
fn read_block(pulses: &[u32], mut at: usize, s: f64) -> (Vec<u8>, usize) {
    let p = |i: usize| pulses.get(i).map_or(P::Gap, |&c| classify(c, s));
    let mut bytes = Vec::new();
    // Skip the rest of the leader up to the first byte marker.
    while at < pulses.len() && p(at) == P::S {
        at += 1;
    }
    loop {
        match (p(at), p(at + 1)) {
            (P::L, P::M) => {}
            (P::L, P::S) => return (bytes, at + 2), // end of data
            _ => return (bytes, at),
        }
        let mut byte = 0u8;
        let mut ones = 0;
        for bit in 0..9 {
            let pair = (p(at + 2 + 2 * bit), p(at + 3 + 2 * bit));
            let one = match pair {
                (P::S, P::M) => false,
                (P::M, P::S) => true,
                _ => return (bytes, at),
            };
            if bit < 8 && one {
                byte |= 1 << bit;
            }
            ones += usize::from(one);
        }
        // The check bit makes the count of 1 bits (data and check) odd.
        if ones % 2 == 0 {
            return (bytes, at);
        }
        bytes.push(byte);
        at += 20;
    }
}

/// Every KERNAL-format block on the tape, in order, with how many pulses
/// weren't part of one.
fn blocks(tap: &TapImage) -> (Vec<Block>, usize) {
    let pulses = &tap.pulses;
    let (mut out, mut other, mut at) = (Vec::new(), 0, 0);
    while at < pulses.len() {
        let Some(s) = leader_at(pulses, at, 64) else {
            other += 1;
            at += 1;
            continue;
        };
        let (bytes, next) = read_block(pulses, at, s);
        let countdown = |base: u8| (0..9).all(|i| bytes.get(i) == Some(&(base - i as u8)));
        let block = if bytes.len() > 9 && countdown(0x89) {
            Some(Block {
                repeat: false,
                bytes: bytes[9..].to_vec(),
            })
        } else if bytes.len() > 9 && countdown(0x09) {
            Some(Block {
                repeat: true,
                bytes: bytes[9..].to_vec(),
            })
        } else {
            None
        };
        // Pulses read without making a block are someone else's format.
        match block {
            Some(b) => out.push(b),
            None => other += next.saturating_sub(at).max(1),
        }
        at = next.max(at + 1);
    }
    (out, other)
}

/// The good copy of a block: the first whose checksum is right.
fn good<'a>(copies: &[&'a Block]) -> Option<&'a [u8]> {
    copies.iter().find_map(|b| b.payload())
}

/// Read the KERNAL-format files on a tape.
pub fn tape_files(tap: &TapImage) -> TapeContents {
    let (blocks, other_pulses) = blocks(tap);
    // Pair each block with its repeat.
    let mut groups: Vec<Vec<&Block>> = Vec::new();
    for b in &blocks {
        match groups.last_mut() {
            Some(g) if b.repeat && g.len() == 1 && !g[0].repeat => g.push(b),
            _ => groups.push(vec![b]),
        }
    }
    let mut files = Vec::new();
    let mut i = 0;
    while i < groups.len() {
        let header = good(&groups[i]).filter(|h| h.len() == 192 && matches!(h[0], 1 | 3 | 4));
        let Some(h) = header else {
            i += 1;
            continue;
        };
        let start = u16::from_le_bytes([h[1], h[2]]);
        let end = u16::from_le_bytes([h[3], h[4]]);
        let name: String = h[5..21]
            .iter()
            .map(|&b| crate::petscii::char_of(b))
            .collect::<String>()
            .trim_end()
            .to_string();
        let kind = h[0];
        let data = if kind == 4 {
            Err("a data file (SEQ), which this doesn't read yet".to_string())
        } else {
            let want = usize::from(end.wrapping_sub(start));
            match groups.get(i + 1).map(|g| good(g)) {
                Some(Some(d)) if d.len() == want => {
                    i += 1;
                    let mut prg = start.to_le_bytes().to_vec();
                    prg.extend_from_slice(d);
                    Ok(prg)
                }
                Some(Some(d)) => {
                    i += 1;
                    Err(format!(
                        "its data block holds {} bytes, not {want}",
                        d.len()
                    ))
                }
                Some(None) => {
                    i += 1;
                    Err("its data fails its checksum in both copies".to_string())
                }
                None => Err("its data block is missing".to_string()),
            }
        };
        files.push(TapeFile {
            name,
            kind,
            start,
            end,
            data,
        });
        i += 1;
    }
    TapeContents {
        files,
        other_pulses,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pulses for KERNAL-format data, from the documented encoding, at a
    /// speed `k` (1.0 is nominal: short 384, medium 528, long 688 cycles).
    struct Tape {
        pulses: Vec<u32>,
        k: f64,
    }

    impl Tape {
        fn new(k: f64) -> Tape {
            Tape {
                pulses: Vec::new(),
                k,
            }
        }
        fn p(&mut self, cycles: f64) {
            self.pulses.push((cycles * self.k) as u32);
        }
        fn leader(&mut self, n: usize) {
            (0..n).for_each(|_| self.p(384.0));
        }
        fn byte(&mut self, b: u8) {
            self.p(688.0);
            self.p(528.0);
            let ones = b.count_ones();
            for bit in 0..9 {
                let one = if bit < 8 {
                    b >> bit & 1 == 1
                } else {
                    ones.is_multiple_of(2)
                };
                let (a, c) = if one { (528.0, 384.0) } else { (384.0, 528.0) };
                self.p(a);
                self.p(c);
            }
        }
        /// A block and its repeat, each with its countdown and checksum.
        fn block(&mut self, payload: &[u8]) {
            for base in [0x89u8, 0x09] {
                self.leader(200);
                for i in 0..9 {
                    self.byte(base - i);
                }
                payload.iter().for_each(|&b| self.byte(b));
                self.byte(payload.iter().fold(0, |a, &b| a ^ b));
                self.p(688.0);
                self.p(384.0);
                self.pulses.push(0); // a gap
            }
        }
        fn file(&mut self, kind: u8, name: &str, start: u16, data: &[u8]) {
            let mut h = vec![kind];
            h.extend(start.to_le_bytes());
            h.extend((start + data.len() as u16).to_le_bytes());
            let mut n = name.as_bytes().to_vec();
            n.resize(16, b' ');
            h.extend(n);
            h.resize(192, b' ');
            self.block(&h);
            if kind != 4 {
                self.block(data);
            }
        }
        fn image(self) -> TapImage {
            TapImage {
                version: 1,
                platform: 0,
                video: 0,
                pulses: self.pulses,
            }
        }
    }

    #[test]
    fn files_come_off_a_tape_at_any_speed() {
        for k in [1.0, 0.9, 1.12] {
            let mut t = Tape::new(k);
            t.file(
                1,
                "FIRST",
                0x0801,
                &[0x0B, 0x08, 0x0A, 0x00, 0x99, 0x00, 0x00, 0x00],
            );
            t.file(3, "CODE", 0xC000, &[0xA9, 0x00, 0x60]);
            let found = tape_files(&t.image());
            let names: Vec<_> = found
                .files
                .iter()
                .map(|f| (f.name.as_str(), f.kind))
                .collect();
            assert_eq!(names, [("FIRST", 1), ("CODE", 3)], "speed {k}");
            assert_eq!(found.files[1].data, Ok(vec![0x00, 0xC0, 0xA9, 0x00, 0x60]));
            assert_eq!((found.files[1].start, found.files[1].end), (0xC000, 0xC003));
        }
    }

    #[test]
    fn a_damaged_first_copy_is_read_from_the_repeat() {
        let mut t = Tape::new(1.0);
        t.file(3, "CODE", 0xC000, &[1, 2, 3, 4]);
        let mut img = t.image();
        // Find the data block's first copy (the third leader) and flip a
        // bit of its first data byte: swap one bit pair.
        let leaders: Vec<usize> = (1..img.pulses.len())
            .filter(|&i| img.pulses[i] == 384 && img.pulses[i - 1] == 0)
            .collect();
        let first_byte = leaders[1] + 200 + 9 * 20; // past leader and countdown
        img.pulses.swap(first_byte + 2, first_byte + 3);
        assert_eq!(
            tape_files(&img).files[0].data,
            Ok(vec![0x00, 0xC0, 1, 2, 3, 4])
        );
    }

    #[test]
    fn data_files_missing_blocks_and_noise_are_reported() {
        let mut t = Tape::new(1.0);
        t.pulses
            .extend((0..5000).map(|i| 150 + (i * 37 % 400) as u32)); // "turbo"
        t.file(4, "NOTES", 0, &[]);
        t.file(1, "GONE", 0x0801, &[]);
        let mut img = t.image();
        let found = tape_files(&img);
        assert!(found.other_pulses >= 5000);
        assert!(found.files[0]
            .data
            .as_ref()
            .unwrap_err()
            .contains("data file"));
        // GONE's (empty) data block is present; drop it and it's missing.
        let gone_data = img.pulses.len() - 2 * (200 + 10 * 20 + 3);
        img.pulses.truncate(gone_data);
        let found = tape_files(&img);
        let gone = found.files.iter().find(|f| f.name == "GONE").unwrap();
        assert!(
            gone.data.as_ref().unwrap_err().contains("missing"),
            "{gone:?}"
        );
    }

    #[test]
    fn noise_alone_finds_nothing_and_never_panics() {
        let mut x = 0x2545_F491u32;
        let pulses: Vec<u32> = (0..20_000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x % 900
            })
            .collect();
        let img = TapImage {
            version: 1,
            platform: 0,
            video: 0,
            pulses,
        };
        assert!(tape_files(&img).files.is_empty());
    }
}
