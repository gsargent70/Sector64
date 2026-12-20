//! Pictures, pixel by pixel, against the VIC-II in VICE.
//!
//! A picture of random bytes is put in a C64's memory and shown by a small
//! display program (for FLI, one that makes the VIC-II read a new screen on
//! every line), and the screenshot's colour numbers are compared with what
//! `sector64::picture` makes of the same bytes laid out as each paint program
//! saves them. Skipped without `x64sc`.

mod vice;

use std::path::PathBuf;
use std::time::Duration;

use sector64::picture::{decode, detect, HEIGHT, WIDTH};
use sector64::PicFormat;

/// What the VIC-II shows: 8 screens, a bitmap, colour RAM, and a background
/// for every line.
struct Scene {
    name: &'static str,
    multi: bool,
    fli: bool,
    screens: Vec<[u8; 1000]>,
    bitmap: Vec<u8>,
    colour: Vec<u8>,
    backgrounds: Vec<u8>,
}

impl Scene {
    fn random(name: &'static str, seed: u32, multi: bool, fli: bool) -> Scene {
        let mut x = seed;
        let mut byte = || {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 24) as u8
        };
        let mut bytes = |n: usize| -> Vec<u8> { (0..n).map(|_| byte()).collect() };
        Scene {
            name,
            multi,
            fli,
            screens: (0..8).map(|_| bytes(1000).try_into().unwrap()).collect(),
            bitmap: bytes(8000),
            colour: bytes(1000),
            backgrounds: bytes(200),
        }
    }

    /// The display program, at $0900: the picture's in VIC bank 1, screens
    /// at $4000, bitmap at $6000, and the colours to copy at $2000.
    fn program(&self) -> Vec<u8> {
        let mut p = Vec::new();
        let set = |p: &mut Vec<u8>, at: u16, v: u8| {
            p.extend([0xA9, v, 0x8D, at as u8, (at >> 8) as u8]);
        };
        p.push(0x78); // SEI
        p.extend([0xA9, 0x37, 0x85, 0x01]);
        for (at, v) in [
            (0xDC0D, 0x7F),
            (0xD01A, 0),
            (0xD015, 0),
            (0xDD02, 0x3F),
            (0xDD00, 2),
            (0xD020, 14),
            (0xD016, if self.multi { 0x18 } else { 0x08 }),
        ] {
            set(&mut p, at, v);
        }
        p.extend([0xA2, 0]); // LDX #0
        let copy = p.len();
        for page in 0..4 {
            p.extend([0xBD, 0, 0x20 + page, 0x9D, 0, 0xD8 + page]); // LDA,X STA,X
        }
        p.push(0xE8); // INX
        p.push(0xD0);
        p.push((copy as i32 - (p.len() as i32 + 1)) as u8);

        let frame = 0x0900 + p.len() as u16;
        set(&mut p, 0xD011, 0x3B);
        set(&mut p, 0xD018, 0x08);
        set(&mut p, 0xD021, self.backgrounds[0]);
        if self.fli {
            // The top of a frame, then line 48.
            p.extend([0xAD, 0x11, 0xD0, 0x10, 0xFB]);
            p.extend([0xAD, 0x11, 0xD0, 0x30, 0xFB]);
            p.extend([0xA9, 48, 0xCD, 0x12, 0xD0, 0xD0, 0xFB]);
            // To the end of line 51, the first of the picture. The first
            // $D011 below comes up to 7 cycles late; the VIC-II then holds
            // the processor to the same cycle on every line.
            p.extend([0xEA].repeat(LEAD_NOPS));
            for y in 1..HEIGHT {
                set(&mut p, 0xD018, ((y % 8) as u8) << 4 | 8);
                set(&mut p, 0xD021, self.backgrounds[y]);
                p.extend([0x24, 0xEA, 0xEA]); // BIT $EA, NOP
                set(&mut p, 0xD011, 0x38 | ((51 + y) % 8) as u8);
            }
        }
        // Without FLI there's nothing more to do: writing $D021 again would
        // put a grey dot on the screen, as a C64C does.
        let next = if self.fli {
            frame
        } else {
            0x0900 + p.len() as u16
        };
        p.extend([0x4C, next as u8, (next >> 8) as u8]);
        assert!(p.len() < 0x1700, "the program runs into the colours");
        p
    }

    /// The 320×200 colour numbers VICE shows.
    fn shown(&self) -> Vec<u8> {
        let dir: PathBuf =
            std::env::temp_dir().join(format!("s64-pic-{}-{}", std::process::id(), self.name));
        std::fs::create_dir_all(&dir).unwrap();
        let mut c64 = vice::Vice::start(&["-VICIIfilter", "0", "-VICIIborders", "0"], &dir);
        let mut load = |at: u16, data: &[u8]| {
            let file = dir.join(format!("{at:04x}.bin"));
            std::fs::write(&file, data).unwrap();
            c64.cmd(&format!("bload \"{}\" 0 {at:04x}", file.display()));
        };
        for (i, s) in self.screens.iter().enumerate() {
            load(0x4000 + 0x400 * i as u16, s);
        }
        load(0x6000, &self.bitmap);
        load(0x2000, &self.colour);
        load(0x0900, &self.program());
        c64.cmd("r pc = 0900");
        c64.run();
        std::thread::sleep(Duration::from_secs(2));
        let file = dir.join("shown.bmp");
        c64.cmd(&format!("screenshot \"{}\" 0", file.display()));
        let bmp = std::fs::read(&file).expect("VICE wrote no screenshot");
        drop(c64);
        let _ = std::fs::remove_dir_all(&dir);

        // 384×272 with the screen at 32,35; four bits a pixel, which are the
        // C64's colour numbers, rows from the bottom up.
        let word = |at: usize| u32::from_le_bytes(bmp[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((word(18), word(22), bmp[28]), (384, 272, 4));
        let rows = &bmp[word(10)..];
        let mut out = Vec::with_capacity(WIDTH * HEIGHT);
        for y in 0..HEIGHT {
            let row = &rows[(271 - (35 + y)) * 192..][..192];
            out.extend((32..32 + WIDTH).map(|x| row[x / 2] >> (4 - x % 2 * 4) & 15));
        }
        out
    }

    /// Whether the program above shows this pixel for certain.
    fn certain(&self, x: usize, y: usize) -> bool {
        if !self.fli {
            return true;
        }
        let cell = x / 8;
        // The first line is read in the usual way, the second starts late.
        if y == 0 && cell < 3 || y == 1 && cell < 12 {
            return false;
        }
        // The VIC-II reads no screen below raster line $F7, so the last three
        // lines keep the colours of the one before.
        if y >= 0xF8 - 51 {
            return false;
        }
        // The colour the VIC-II takes for colour RAM's when it can't read is
        // whatever the processor is reading.
        let pair = self.bitmap[(y / 8 * 40 + cell) * 8 + y % 8] >> (6 - x % 8 / 2 * 2) & 3;
        !(self.multi && cell < 3 && pair == 3)
    }

    /// Check each file decodes to what VICE shows.
    fn check(&self, files: &[(PicFormat, bool, Vec<u8>)]) {
        let shown = self.shown();
        for (format, packed, file) in files {
            let name = format.name();
            assert_eq!(detect(file), Some(*format), "{name}");
            let pic = decode(file).unwrap();
            assert_eq!(pic.packed, *packed, "{name}");
            let wrong: Vec<_> = (0..WIDTH * HEIGHT)
                .map(|i| (i % WIDTH, i / WIDTH))
                .filter(|&(x, y)| self.certain(x, y))
                .filter(|&(x, y)| pic.pixels[y * WIDTH + x] != shown[y * WIDTH + x])
                .collect();
            assert!(
                wrong.is_empty(),
                "{name}: {} pixels differ, the first at {:?}",
                wrong.len(),
                &wrong[..wrong.len().min(8)]
            );
        }
    }

    /// The eight screens, 1 KB apart.
    fn padded_screens(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for s in &self.screens {
            out.extend(s);
            out.resize(out.len().next_multiple_of(0x400), 0);
        }
        out
    }
}

/// NOPs from line 48 to the end of line 51.
const LEAD_NOPS: usize = 101;

/// A file of `parts`, each at its address, up to `end`.
fn file(load: u16, end: u16, parts: &[(u16, &[u8])]) -> Vec<u8> {
    let mut out = load.to_le_bytes().to_vec();
    out.resize(2 + usize::from(end - load) + 1, 0);
    for (at, data) in parts {
        let at = 2 + usize::from(at - load);
        out[at..at + data.len()].copy_from_slice(data);
    }
    out
}

/// Pack runs of 4 and over, and the escape byte itself.
fn pack(data: &[u8], escape: u8, count_first: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        let b = data[i];
        let n = data[i..].iter().take(255).take_while(|&&c| c == b).count();
        if n > 3 || b == escape {
            out.extend(if count_first {
                [escape, n as u8, b]
            } else {
                [escape, b, n as u8]
            });
            i += n;
        } else {
            out.push(b);
            i += 1;
        }
    }
    out
}

#[test]
fn multicolour_pictures_match_the_vic() {
    if !vice::available("x64sc") {
        return;
    }
    let mut s = Scene::random("multi", 1, true, false);
    // Something to pack.
    s.bitmap[2000..5000].fill(0x1B);
    s.screens[0][300..700].fill(0xFE);
    let bg = [s.backgrounds[0]];
    let koala = file(
        0x6000,
        0x8710,
        &[
            (0x6000, &s.bitmap),
            (0x7F40, &s.screens[0]),
            (0x8328, &s.colour),
            (0x8710, &bg),
        ],
    );
    let draz = file(
        0x5800,
        0x7F40,
        &[
            (0x5800, &s.colour),
            (0x5C00, &s.screens[0]),
            (0x6000, &s.bitmap),
            (0x7F40, &bg),
        ],
    );
    let packed = |load: u16, parts: &[&[u8]]| {
        let mut f = load.to_le_bytes().to_vec();
        parts.iter().for_each(|p| f.extend(*p));
        f
    };
    let mut amica = koala[2..].to_vec();
    amica.extend([0; 256]);
    s.check(&[
        (
            PicFormat::Koala,
            true,
            packed(0x6000, &[&pack(&koala[2..], 0xFE, false)]),
        ),
        (
            PicFormat::Drazpaint,
            true,
            packed(
                0x5800,
                &[b"DRAZPAINT 2.0", &[0x77], &pack(&draz[2..], 0x77, true)],
            ),
        ),
        (
            PicFormat::AmicaPaint,
            true,
            packed(0x4000, &[&pack(&amica, 0xC2, true), &[0xC2, 0]]),
        ),
        (PicFormat::Koala, false, koala),
        (PicFormat::Drazpaint, false, draz),
    ]);
}

#[test]
fn fli_pictures_match_the_vic() {
    if !vice::available("x64sc") {
        return;
    }
    let s = Scene::random("fli", 2, true, true);
    let graph = file(
        0x3B00,
        0x7F3F,
        &[
            (0x3B00, &s.backgrounds),
            (0x3C00, &s.colour),
            (0x4000, &s.padded_screens()),
            (0x6000, &s.bitmap),
        ],
    );
    s.check(&[(PicFormat::FliGraph, false, graph)]);
}

#[test]
fn fli_designer_pictures_match_the_vic() {
    if !vice::available("x64sc") {
        return;
    }
    let mut s = Scene::random("flidesigner", 3, true, true);
    s.backgrounds.fill(0);
    let at = |load: u16| {
        let on = load - 0x3C00;
        let parts: [(u16, &[u8]); 3] = [
            (0x3C00 + on, &s.colour),
            (0x4000 + on, &s.padded_screens()),
            (0x6000 + on, &s.bitmap),
        ];
        file(load, load + 0x43FE, &parts)
    };
    s.check(&[
        (PicFormat::FliDesigner, false, at(0x3C00)),
        (PicFormat::FliDesigner, false, at(0x3FF0)),
    ]);
}

#[test]
fn hires_fli_pictures_match_the_vic() {
    if !vice::available("x64sc") {
        return;
    }
    let mut s = Scene::random("afli", 4, false, true);
    s.bitmap[1] = 0xFF; // Hires Manager's mark
    let screens = s.padded_screens();
    let afli = file(0x4000, 0x7FFF, &[(0x4000, &screens), (0x6000, &s.bitmap)]);
    let him = file(
        0x4000,
        0x7FFE,
        &[(0x4000, &s.bitmap), (0x6000, &screens[..0x1FE8])],
    );
    s.check(&[
        (PicFormat::Afli, false, afli),
        (PicFormat::HiresManager, false, him),
    ]);
}
