//! C64 text-screen dumps (VIEW-12): the 1000 screen codes of a 40×25 text
//! screen, as screen editors and PETSCII art tools save them, often with
//! the 1000 colour-RAM nibbles after them.
//!
//! Nothing in such a file says what it is, so it's known by its length:
//!
//! - 1000 bytes: the screen codes alone;
//! - 2000 bytes: the screen codes, then the colours;
//! - 2002 bytes: the same, then the border and background colours.
//!
//! Any of them may start with a two-byte load address (a PRG). A file two
//! bytes longer than one of these sizes is read as having one; a 2002-byte
//! file has one when its first byte is 0 (a load address at the start of a
//! page, as $0400 is), and is a 2000-byte dump with border and background
//! otherwise.

/// Cells on the screen.
pub const CELLS: usize = 1000;

/// A screen dump.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenDump {
    /// `CELLS` screen codes, row by row; codes `$80`–`$FF` are reversed.
    pub chars: Vec<u8>,
    /// Each cell's colour (0–15), when the file has colour RAM.
    pub colours: Option<Vec<u8>>,
    pub border: Option<u8>,
    pub background: Option<u8>,
    /// The load address the file starts with, if it has one.
    pub load_address: Option<u16>,
}

/// The C64's light blue, which text is in without colour RAM.
pub const DEFAULT_INK: u8 = 14;
/// The C64's blue, the screen's colour unless the file says otherwise.
pub const DEFAULT_BACKGROUND: u8 = 6;
/// The C64's light blue border.
pub const DEFAULT_BORDER: u8 = 14;

fn parse(d: &[u8], load_address: Option<u16>) -> Option<ScreenDump> {
    let (colours, extra) = match d.len() {
        CELLS => (None, None),
        2000 => (Some(&d[CELLS..2000]), None),
        2002 => (Some(&d[CELLS..2000]), Some((d[2000], d[2001]))),
        _ => return None,
    };
    Some(ScreenDump {
        chars: d[..CELLS].to_vec(),
        colours: colours.map(|c| c.iter().map(|b| b & 15).collect()),
        border: extra.map(|(b, _)| b & 15),
        background: extra.map(|(_, b)| b & 15),
        load_address,
    })
}

/// Read a file as a screen dump, if its length is one's.
pub fn detect(data: &[u8]) -> Option<ScreenDump> {
    let with_load = || {
        let load = u16::from_le_bytes([*data.first()?, *data.get(1)?]);
        parse(&data[2..], Some(load))
    };
    match data.len() {
        2002 if data[0] == 0 => with_load(),
        1000 | 2000 | 2002 => parse(data, None),
        _ => with_load(),
    }
}

impl ScreenDump {
    /// Cell `i`'s colour.
    pub fn ink(&self, i: usize) -> u8 {
        self.colours.as_ref().map_or(DEFAULT_INK, |c| c[i])
    }

    /// The screen's background colour.
    pub fn paper(&self) -> u8 {
        self.background.unwrap_or(DEFAULT_BACKGROUND)
    }

    /// How it's described: `screen codes and colours, border and
    /// background, loads at $0400`.
    pub fn describe(&self) -> String {
        let mut s = String::from("screen codes");
        if self.colours.is_some() {
            s += " and colours";
        }
        if self.border.is_some() {
            s += ", border and background";
        }
        if let Some(a) = self.load_address {
            s += &format!(", loads at ${a:04X}");
        }
        s
    }

    /// The screen as PETSCII to print on a C64 (or keep as a SEQ): CLR,
    /// then each row's 40 characters with their colour codes and RVS
    /// ON/OFF (a full row moves the cursor to the next by itself), and
    /// after each `\"` another and a DEL, so quote mode doesn't swallow
    /// the codes after it. Lower case (`true`) starts with
    /// the switch to the lower-case set. The last cell is left out, as
    /// printing it would scroll the screen.
    pub fn to_petscii(&self, lower: bool) -> Vec<u8> {
        let mut out = vec![0x93];
        out.push(if lower { 0x0E } else { 0x8E });
        let mut ink = None;
        for row in 0..25 {
            let mut rev = false;
            for col in 0..40 {
                let i = row * 40 + col;
                if i == CELLS - 1 {
                    break;
                }
                let (code, r) = (self.chars[i] & 0x7F, self.chars[i] & 0x80 != 0);
                let c = self.ink(i);
                if ink != Some(c) {
                    out.push(COLOUR_CODES[c as usize]);
                    ink = Some(c);
                }
                if r != rev {
                    out.push(if r { 0x12 } else { 0x92 });
                    rev = r;
                }
                let p = screen_to_petscii(code);
                out.push(p);
                // A quote starts quote mode, which would print the colour
                // and RVS codes after it instead of acting on them: a
                // second quote ends it, and DEL takes that one back off.
                if p == b'"' && i + 1 < CELLS - 1 {
                    out.extend([b'"', 0x14]);
                }
            }
            // A full row moves the cursor on by itself, so no RETURN;
            // reverse would carry on into the next row, so it ends here.
            if rev {
                out.push(0x92);
            }
        }
        out
    }
}

/// The PETSCII code that prints screen code `code` (`$00`–`$7F`).
pub fn screen_to_petscii(code: u8) -> u8 {
    match code & 0x7F {
        c @ 0x00..=0x1F => c + 0x40,
        c @ 0x20..=0x3F => c,
        c @ 0x40..=0x5F => c + 0x80,
        c => c + 0x40,
    }
}

/// The PETSCII codes that set the text colour, by colour number.
pub const COLOUR_CODES: [u8; 16] = [
    0x90, 0x05, 0x1C, 0x9F, 0x9C, 0x1E, 0x1F, 0x9E, 0x81, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0x9B,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_by_length_with_or_without_a_load_address() {
        let chars: Vec<u8> = (0..CELLS).map(|i| i as u8).collect();
        let d = detect(&chars).unwrap();
        assert_eq!((d.colours.is_none(), d.load_address), (true, None));
        assert_eq!(d.ink(5), DEFAULT_INK);
        assert_eq!(d.paper(), DEFAULT_BACKGROUND);

        let mut prg = vec![0x00, 0x04];
        prg.extend(&chars);
        prg.extend(vec![0x12; CELLS]); // colour bytes keep their low nibble
        let d = detect(&prg).unwrap();
        assert_eq!(d.load_address, Some(0x0400));
        assert_eq!(d.chars, chars);
        assert_eq!(d.ink(0), 2);
        assert_eq!(d.border, None);
        assert_eq!(d.describe(), "screen codes and colours, loads at $0400");

        // 2002 bytes not starting with 0: border and background follow.
        let mut raw = vec![1u8; 2000];
        raw.extend([0, 11]);
        let d = detect(&raw).unwrap();
        assert_eq!((d.load_address, d.border, d.paper()), (None, Some(0), 11));
        assert_eq!(
            d.describe(),
            "screen codes and colours, border and background"
        );

        assert!(detect(&[0; 999]).is_none());
        assert!(detect(&[0; 1500]).is_none());
        assert!(detect(&[]).is_none());
    }

    #[test]
    fn screen_codes_print_as_petscii() {
        // @ A Z [ space 0 ? then the graphics.
        let pairs = [
            (0x00, 0x40),
            (0x01, 0x41),
            (0x1A, 0x5A),
            (0x20, 0x20),
            (0x30, 0x30),
            (0x40, 0xC0),
            (0x5F, 0xDF),
            (0x60, 0xA0),
            (0x7F, 0xBF),
        ];
        for (code, petscii) in pairs {
            assert_eq!(screen_to_petscii(code), petscii, "{code:02X}");
        }
    }

    #[test]
    fn as_petscii_it_sets_colours_and_reverse_and_skips_the_last_cell() {
        let mut chars = vec![0x20u8; CELLS];
        chars[0] = 0x08; // H
        chars[1] = 0x89; // reversed I
        let mut colours = vec![1u8; CELLS];
        colours[1] = 2;
        let d = ScreenDump {
            chars,
            colours: Some(colours),
            border: None,
            background: None,
            load_address: None,
        };
        let p = d.to_petscii(false);
        assert_eq!(&p[..7], &[0x93, 0x8E, 0x05, 0x48, 0x1C, 0x12, 0x49]);
        assert_eq!(p[7], 0x05); // white again
        assert_eq!(p[8], 0x92); // reverse off
        let printed = p
            .iter()
            .filter(|&&b| b == 0x20 || b == 0x48 || b == 0x49)
            .count();
        assert_eq!(printed, CELLS - 1);
        assert_eq!(d.to_petscii(true)[1], 0x0E);
    }
}
