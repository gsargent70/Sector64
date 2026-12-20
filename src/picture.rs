//! C64 bitmap pictures: the common paint-program formats decoded to a
//! 320×200 image of C64 colour numbers (0–15), so a viewer can apply its own
//! palette.
//!
//! All of them store the VIC-II's own data: an 8000-byte bitmap (40×25 cells
//! of 8 bytes, each byte one row of 8 pixels) and a 1000-byte screen whose
//! two nibbles colour each cell. Hires pictures have one bit per pixel: a set
//! bit takes the screen byte's high nibble, a clear one its low nibble.
//! Multicolour pictures read bits in pairs, each pair a double-wide pixel:
//! `00` the background, `01` the screen's high nibble, `10` its low nibble
//! and `11` the cell's colour-RAM nibble.
//!
//! An FLI picture has eight screens, one for each row of pixels in a cell:
//! its viewer makes the VIC-II read a new one on every line. The chip gets
//! `$FF` for the first three cells of each line while it waits for the bus,
//! so they come out light grey wherever they aren't the background.
//!
//! Some files are packed: runs of a byte are an escape byte, the byte and a
//! count. Layouts are from the published list of C64 picture formats on
//! Codebase64.

/// Picture width in pixels.
pub const WIDTH: usize = 320;
/// Picture height in pixels.
pub const HEIGHT: usize = 200;

const BITMAP: usize = 8000;
const SCREEN: usize = 1000;
/// How far past its usual size a file may run (padding some programs add)
/// and still be recognised.
const SLACK: usize = 256;

/// A paint program's file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PicFormat {
    /// Koala Painter (multicolour), loads at $6000.
    Koala,
    /// OCP Art Studio (hires), loads at $2000.
    ArtStudio,
    /// OCP Advanced Art Studio (multicolour), loads at $2000.
    AdvancedArtStudio,
    /// Doodle! (hires), loads at $5C00.
    Doodle,
    /// Drazpaint (multicolour), loads at $5800.
    Drazpaint,
    /// Amica Paint (multicolour), always packed; loads at $4000.
    AmicaPaint,
    /// FLI Graph by Blackmail (multicolour FLI), loads at $3B00.
    FliGraph,
    /// FLI Designer 1 and 2 (multicolour FLI), loads at $3C00 or $3FF0.
    FliDesigner,
    /// Hires Manager (hires FLI), loads at $4000 with $FF at $4001.
    HiresManager,
    /// The AFLI Editor (hires FLI), loads at $4000.
    Afli,
}

/// An FLI picture's screens, one for each row of pixels in a cell, 1 KB
/// apart.
const FLI_SCREENS: usize = 8;
/// Cells at the left of an FLI line the VIC-II can't read in time.
const FLI_LOST: usize = 3;
/// The colour those show instead: light grey.
const FLI_LOST_COLOUR: u8 = 15;

/// Where each part sits, as offsets after the load address.
struct Layout {
    bitmap: usize,
    /// The screen, or an FLI picture's first.
    screen: usize,
    fli: bool,
    colour: Option<usize>,
    background: Option<usize>,
    /// There's a background byte for every line.
    backgrounds: bool,
    border: Option<usize>,
    /// Bytes the file must have after its load address.
    min_len: usize,
}

impl PicFormat {
    /// Every format, in the order [`detect`] tries them.
    pub const ALL: [PicFormat; 10] = [
        PicFormat::Koala,
        PicFormat::AdvancedArtStudio,
        PicFormat::ArtStudio,
        PicFormat::Doodle,
        PicFormat::Drazpaint,
        PicFormat::AmicaPaint,
        PicFormat::FliGraph,
        PicFormat::FliDesigner,
        PicFormat::HiresManager,
        PicFormat::Afli,
    ];

    /// The program's name.
    pub fn name(self) -> &'static str {
        match self {
            PicFormat::Koala => "Koala Painter",
            PicFormat::ArtStudio => "Art Studio",
            PicFormat::AdvancedArtStudio => "Advanced Art Studio",
            PicFormat::Doodle => "Doodle!",
            PicFormat::Drazpaint => "Drazpaint",
            PicFormat::AmicaPaint => "Amica Paint",
            PicFormat::FliGraph => "FLI Graph",
            PicFormat::FliDesigner => "FLI Designer",
            PicFormat::HiresManager => "Hires Manager",
            PicFormat::Afli => "AFLI Editor",
        }
    }

    /// Where its files load (FLI Designer 2's load at $3FF0 instead).
    pub fn load_address(self) -> u16 {
        match self {
            PicFormat::Koala => 0x6000,
            PicFormat::ArtStudio | PicFormat::AdvancedArtStudio => 0x2000,
            PicFormat::Doodle => 0x5C00,
            PicFormat::Drazpaint => 0x5800,
            PicFormat::AmicaPaint | PicFormat::HiresManager | PicFormat::Afli => 0x4000,
            PicFormat::FliGraph => 0x3B00,
            PicFormat::FliDesigner => 0x3C00,
        }
    }

    /// Whether its pictures are multicolour (else hires).
    pub fn multicolor(self) -> bool {
        self.layout().colour.is_some()
    }

    /// Whether its pictures have new colours on every line (FLI).
    pub fn fli(self) -> bool {
        self.layout().fli
    }

    fn layout(self) -> Layout {
        let plain = Layout {
            bitmap: 0,
            screen: BITMAP,
            fli: false,
            colour: None,
            background: None,
            backgrounds: false,
            border: None,
            min_len: BITMAP + SCREEN,
        };
        match self {
            // Bitmap $6000, screen $7F40, colour $8328, background $8710.
            // Amica Paint unpacks to the same, then a table of colours to
            // cycle.
            PicFormat::Koala | PicFormat::AmicaPaint => Layout {
                colour: Some(BITMAP + SCREEN),
                background: Some(BITMAP + 2 * SCREEN),
                min_len: BITMAP + 2 * SCREEN + 1,
                ..plain
            },
            // Bitmap $2000, screen $3F40, border $4328.
            PicFormat::ArtStudio => Layout {
                border: Some(BITMAP + SCREEN),
                ..plain
            },
            // Bitmap $2000, screen $3F40, border $4328, background $4329,
            // colour $4338.
            PicFormat::AdvancedArtStudio => Layout {
                colour: Some(BITMAP + SCREEN + 16),
                background: Some(BITMAP + SCREEN + 1),
                border: Some(BITMAP + SCREEN),
                min_len: BITMAP + 2 * SCREEN + 16,
                ..plain
            },
            // Screen $5C00 (padded to 1 KB), bitmap $6000.
            PicFormat::Doodle => Layout {
                bitmap: 0x400,
                screen: 0,
                min_len: 0x400 + BITMAP,
                ..plain
            },
            // Colour $5800, screen $5C00, bitmap $6000, background $7F40.
            PicFormat::Drazpaint => Layout {
                colour: Some(0),
                screen: 0x400,
                bitmap: 0x800,
                background: Some(0x800 + BITMAP),
                min_len: 0x800 + BITMAP + 1,
                ..plain
            },
            // Backgrounds $3B00, colour $3C00, screens $4000, bitmap $6000.
            PicFormat::FliGraph => Layout {
                background: Some(0),
                backgrounds: true,
                colour: Some(0x100),
                screen: 0x500,
                fli: true,
                bitmap: 0x2500,
                min_len: 0x2500 + BITMAP,
                ..plain
            },
            // Colour $3C00, screens $4000, bitmap $6000 (or all $3F0 on).
            PicFormat::FliDesigner => Layout {
                colour: Some(0),
                screen: 0x400,
                fli: true,
                bitmap: 0x2400,
                min_len: 0x2400 + BITMAP,
                ..plain
            },
            // Bitmap $4000, screens $6000.
            PicFormat::HiresManager => Layout {
                bitmap: 0,
                screen: 0x2000,
                fli: true,
                min_len: 0x2000 + (FLI_SCREENS - 1) * 0x400 + SCREEN,
                ..plain
            },
            // Screens $4000, bitmap $6000.
            PicFormat::Afli => Layout {
                screen: 0,
                fli: true,
                bitmap: 0x2000,
                min_len: 0x2000 + BITMAP,
                ..plain
            },
        }
    }

    /// Whether `data` (after the load address) looks like this format rather
    /// than another that loads at the same place with the same length.
    fn fits(self, data: &[u8]) -> bool {
        // Hires Manager marks an unpacked picture with $FF at $4001, under
        // the part an FLI picture can't show, and saves up to $7FFE; AFLI
        // pictures run to $7F3F or $7FFF.
        let marked = data.get(1) == Some(&0xFF) && (0x3F50..0x4000).contains(&data.len());
        match self {
            PicFormat::HiresManager => marked,
            PicFormat::Afli => !marked,
            _ => true,
        }
    }

    /// The longest an unpacked file may be.
    fn max_len(self) -> usize {
        let min = self.layout().min_len;
        match self {
            // Version 1.3 saves up to $7FFE.
            PicFormat::Drazpaint => min + 0xC0,
            _ => min + SLACK,
        }
    }

    /// `data` (after the load address) unpacked, if it's one of this format's
    /// packed files.
    fn unpack(self, data: &[u8]) -> Option<Vec<u8>> {
        let max = self.max_len();
        let out = match self {
            PicFormat::Koala | PicFormat::Doodle => unpack_runs(data, 0xFE, Run::ValueCount, max)?,
            // It ends with a run of none.
            PicFormat::AmicaPaint => {
                let body = data.strip_suffix(&[0xC2, 0x00])?;
                unpack_runs(body, 0xC2, Run::CountValue, max)?
            }
            // "DRAZPAINT 2.0", the escape byte, the picture.
            PicFormat::Drazpaint => {
                let body = data.strip_prefix(b"DRAZPAINT ")?.get(3..)?;
                let (&escape, body) = body.split_first()?;
                unpack_runs(body, escape, Run::CountValue, max)?
            }
            _ => return None,
        };
        (out.len() >= self.layout().min_len).then_some(out)
    }
}

/// The order a run's two bytes come in, after the escape byte.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Run {
    ValueCount,
    CountValue,
}

/// Unpack runs marked by `escape`; a count of 0 is 256. `None` if a run is
/// cut short, there are none, or more than `max` bytes come out.
fn unpack_runs(data: &[u8], escape: u8, order: Run, max: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(max);
    let mut runs = 0;
    let mut bytes = data.iter().copied();
    while let Some(b) = bytes.next() {
        let (value, count) = if b == escape {
            runs += 1;
            let (first, second) = (bytes.next()?, bytes.next()?);
            match order {
                Run::ValueCount => (first, second),
                Run::CountValue => (second, first),
            }
        } else {
            (b, 1)
        };
        let count = if count == 0 { 256 } else { usize::from(count) };
        if out.len() + count > max {
            return None;
        }
        out.resize(out.len() + count, value);
    }
    (runs > 0).then_some(out)
}

/// A decoded picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub format: PicFormat,
    /// `WIDTH * HEIGHT` C64 colour numbers (0–15), row by row.
    pub pixels: Vec<u8>,
    /// The border colour, for formats that save one.
    pub border: Option<u8>,
    /// The file was packed.
    pub packed: bool,
}

/// Which format a PRG (load address included) is in, judged by its load
/// address and length, or by unpacking to the right length.
pub fn detect(prg: &[u8]) -> Option<PicFormat> {
    let load = u16::from_le_bytes([*prg.first()?, *prg.get(1)?]);
    let data = &prg[2..];
    PicFormat::ALL.into_iter().find(|f| {
        let loads_there = match f {
            PicFormat::FliDesigner => matches!(load, 0x3C00 | 0x3FF0),
            // Some lists give the address it unpacks to.
            PicFormat::AmicaPaint => matches!(load, 0x4000 | 0x6000),
            _ => f.load_address() == load,
        };
        let plain = || {
            *f != PicFormat::AmicaPaint
                && (f.layout().min_len..=f.max_len()).contains(&data.len())
                && f.fits(data)
        };
        loads_there && (plain() || f.unpack(data).is_some())
    })
}

/// Decode a PRG as whichever format it's in. `None` if it isn't one.
pub fn decode(prg: &[u8]) -> Option<Picture> {
    decode_as(prg, detect(prg)?)
}

/// Decode a PRG as `format`, whatever its load address. `None` if it's too
/// short to hold that format's data.
pub fn decode_as(prg: &[u8], format: PicFormat) -> Option<Picture> {
    let l = format.layout();
    let data = prg.get(2..)?;
    // An unpacked Koala or Doodle! picture may hold what looks like a run. The
    // other two say they're packed.
    let signed = matches!(format, PicFormat::AmicaPaint | PicFormat::Drazpaint);
    let unpacked = if signed || data.len() < l.min_len {
        format.unpack(data)
    } else {
        None
    };
    let packed = unpacked.is_some();
    let data = unpacked.as_deref().unwrap_or(data);
    if data.len() < l.min_len {
        return None;
    }
    let bitmap = &data[l.bitmap..l.bitmap + BITMAP];
    let colour = l.colour.map(|o| &data[o..o + SCREEN]);
    let mut pixels = vec![0u8; WIDTH * HEIGHT];
    for (y, line) in pixels.chunks_exact_mut(WIDTH).enumerate() {
        let row = y % 8;
        let screen = &data[l.screen + if l.fli { row * 0x400 } else { 0 }..][..SCREEN];
        let background = l
            .background
            .map_or(0, |o| data[o + if l.backgrounds { y } else { 0 }] & 15);
        for (x, out) in line.chunks_exact_mut(8).enumerate() {
            let cell = y / 8 * 40 + x;
            let byte = bitmap[cell * 8 + row];
            let mut hi = screen[cell] >> 4;
            let mut lo = screen[cell] & 15;
            let mut cram = colour.map_or(0, |c| c[cell] & 15);
            if l.fli && x < FLI_LOST {
                (hi, lo, cram) = (FLI_LOST_COLOUR, FLI_LOST_COLOUR, FLI_LOST_COLOUR);
            }
            if colour.is_some() {
                for (p, pair) in out.chunks_exact_mut(2).enumerate() {
                    pair.fill(match (byte >> (6 - 2 * p)) & 3 {
                        0 => background,
                        1 => hi,
                        2 => lo,
                        _ => cram,
                    });
                }
            } else {
                for (bit, px) in out.iter_mut().enumerate() {
                    *px = if byte & (0x80 >> bit) != 0 { hi } else { lo };
                }
            }
        }
    }
    Some(Picture {
        format,
        pixels,
        border: l.border.and_then(|o| data.get(o)).map(|b| b & 15),
        packed,
    })
}

/// What's known of a file by these programs that can't be shown: packed in a
/// way only the program itself unpacks here.
pub fn packed_by(prg: &[u8]) -> Option<&'static str> {
    let word = |i: usize| Some(u16::from_le_bytes([*prg.get(i)?, *prg.get(i + 1)?]));
    match word(0)? {
        // Where the packed data ends, then where the picture does.
        0x4000 if word(4)? == 0x7FF2 => Some("Hires Manager"),
        0x38F0 if word(5)? == 0x7F3F => Some("FLI Graph"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(load: u16, len: usize) -> Vec<u8> {
        let mut f = load.to_le_bytes().to_vec();
        f.resize(2 + len, 0);
        f
    }

    #[test]
    fn formats_are_told_apart_by_load_address_and_length() {
        assert_eq!(detect(&file(0x6000, 10001)), Some(PicFormat::Koala));
        assert_eq!(detect(&file(0x6000, 10004)), Some(PicFormat::Koala));
        assert_eq!(detect(&file(0x2000, 9007)), Some(PicFormat::ArtStudio));
        assert_eq!(
            detect(&file(0x2000, 10016)),
            Some(PicFormat::AdvancedArtStudio)
        );
        assert_eq!(detect(&file(0x5C00, 9216)), Some(PicFormat::Doodle));
        // Too short, far too long, or loading elsewhere.
        assert_eq!(detect(&file(0x6000, 10000)), None);
        assert_eq!(detect(&file(0x6000, 30000)), None);
        assert_eq!(detect(&file(0x0801, 10001)), None);
        assert_eq!(detect(&[0x00]), None);
    }

    #[test]
    fn koala_pairs_pick_background_screen_and_colour_ram() {
        let mut f = file(0x6000, 10001);
        let d = &mut f[2..];
        d[0] = 0b00_01_10_11; // cell 0, row 0
        d[8000] = 0x52; // screen: high 5, low 2
        d[9000] = 0xF7; // colour RAM: 7 (high nibble ignored)
        d[10000] = 0x16; // background: 6
        let p = decode(&f).unwrap();
        assert_eq!(&p.pixels[..8], &[6, 6, 5, 5, 2, 2, 7, 7]);
        assert_eq!(p.border, None);
        // Cell 41 is the second cell of the second cell row.
        let mut f = file(0x6000, 10001);
        f[2 + 41 * 8 + 3] = 0b01_00_00_00;
        f[2 + 8000 + 41] = 0xE0;
        let p = decode(&f).unwrap();
        assert_eq!(p.pixels[(8 + 3) * WIDTH + 8], 14);
        assert_eq!(p.pixels[(8 + 3) * WIDTH + 10], 0);
    }

    #[test]
    fn hires_bits_pick_the_screen_nibbles() {
        // Doodle: screen first, bitmap at +1024.
        let mut f = file(0x5C00, 9216);
        f[2] = 0x1B; // set bits white (1), clear bits light grey (11)
        f[2 + 1024 + 7] = 0b1000_0001; // cell 0, row 7
        let p = decode(&f).unwrap();
        let row = &p.pixels[7 * WIDTH..7 * WIDTH + 8];
        assert_eq!(row, &[1, 11, 11, 11, 11, 11, 11, 1]);
        // Art Studio: bitmap first; the border byte follows the screen.
        let mut f = file(0x2000, 9009);
        f[2 + 9000] = 0x0E;
        assert_eq!(decode(&f).unwrap().border, Some(14));
        // Advanced Art Studio's background sits after the border.
        let mut f = file(0x2000, 10016);
        f[2 + 9001] = 3;
        let p = decode(&f).unwrap();
        assert_eq!((p.pixels[0], p.format.multicolor()), (3, true));
    }

    #[test]
    fn pictures_that_load_at_4000_are_told_apart() {
        let mut f = file(0x4000, 0x3FFF);
        f[3] = 0xFF;
        assert_eq!(detect(&f), Some(PicFormat::HiresManager));
        f[3] = 0xF0;
        assert_eq!(detect(&f), Some(PicFormat::Afli));
        // An AFLI picture's first screen may have an $FF there.
        for len in [0x3F40, 0x4000] {
            let mut f = file(0x4000, len);
            f[3] = 0xFF;
            assert_eq!(detect(&f), Some(PicFormat::Afli), "{len:X}");
        }
        for load in [0x3C00, 0x3FF0] {
            assert_eq!(detect(&file(load, 0x43FF)), Some(PicFormat::FliDesigner));
        }
        assert_eq!(detect(&file(0x3B00, 0x4440)), Some(PicFormat::FliGraph));
        assert_eq!(detect(&file(0x5800, 0x2741)), Some(PicFormat::Drazpaint));
        assert_eq!(detect(&file(0x5800, 0x27FF)), Some(PicFormat::Drazpaint));
    }

    #[test]
    fn a_plain_picture_is_not_unpacked() {
        // FE 05 01 is a run of one 5, which would shift the rest.
        let mut f = file(0x6000, 10001);
        f[2..6].copy_from_slice(&[0xFE, 5, 3, 0x40]);
        f[2 + 8000] = 0x70;
        let p = decode(&f).unwrap();
        assert!(!p.packed);
        assert_eq!(p.pixels[3 * WIDTH], 7);
    }

    #[test]
    fn packed_files_must_come_out_the_right_length() {
        let mut gg = vec![0x00, 0x60];
        gg.extend([0xFE, 0x11, 0].repeat(39)); // 39 * 256 = 9984
        assert_eq!(detect(&gg), None);
        gg.extend([0xFE, 0x11, 17]);
        let p = decode(&gg).unwrap();
        assert_eq!((p.format, p.packed), (PicFormat::Koala, true));
        gg.extend([0xFE, 0x11, 0].repeat(2)); // far too much
        assert_eq!(detect(&gg), None);
        gg.truncate(gg.len() - 1); // a run cut short
        assert_eq!(detect(&gg), None);
        // Amica Paint's has to end with its mark.
        let mut ami = vec![0x00, 0x40];
        ami.extend([0xC2, 0, 0x11].repeat(40));
        assert_eq!(detect(&ami), None);
        ami.extend([0xC2, 0]);
        assert_eq!(detect(&ami), Some(PicFormat::AmicaPaint));
    }

    #[test]
    fn packed_fli_files_are_named() {
        let mut him = file(0x4000, 5000);
        him[4..6].copy_from_slice(&[0xF2, 0x7F]);
        assert_eq!(detect(&him), None);
        assert_eq!(packed_by(&him), Some("Hires Manager"));
        let mut bml = file(0x38F0, 5000);
        bml[5..7].copy_from_slice(&[0x3F, 0x7F]);
        assert_eq!(packed_by(&bml), Some("FLI Graph"));
        assert_eq!(packed_by(&file(0x4000, 5000)), None);
        assert_eq!(packed_by(&[0, 0x40]), None);
    }

    #[test]
    fn any_file_can_be_forced_into_a_format_if_long_enough() {
        let f = file(0x4000, 10001);
        assert_eq!(decode(&f), None);
        assert!(decode_as(&f, PicFormat::Koala).is_some());
        assert_eq!(decode_as(&f[..100], PicFormat::Koala), None);
    }
}
