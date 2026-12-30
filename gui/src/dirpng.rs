//! A picture of a directory as a C64 shows it (VIEW-17): the listing in
//! the C64 Pro Mono font, light blue on blue inside a light blue border,
//! 40 columns, each C64 pixel `scale` pixels square, saved as a PNG.

use sector64::dirlisting::ScreenLine;

/// The border, in characters, around the 40-column screen.
const BORDER: usize = 4;

/// The listing's rows as on the screen: lines wrapped at 40 columns, then
/// `READY.` as a C64 leaves it.
fn rows(lines: &[ScreenLine]) -> Vec<Vec<(u8, bool)>> {
    let mut out = Vec::new();
    for l in lines {
        let cells: Vec<(u8, bool)> = l
            .chars
            .iter()
            .copied()
            .zip(l.reverse.iter().copied())
            .collect();
        if cells.is_empty() {
            out.push(Vec::new());
        }
        out.extend(cells.chunks(40).map(<[_]>::to_vec));
    }
    out.push(b"READY.".iter().map(|&c| (c, false)).collect());
    out
}

fn font_ref(font: &[u8]) -> Result<ab_glyph::FontRef<'_>, String> {
    ab_glyph::FontRef::try_from_slice(font).map_err(|e| format!("the C64 font can't be read: {e}"))
}

/// The 8×8 pixels of character `ch` in C64 Pro Mono, row by row.
pub(crate) fn glyph_bits(font: &ab_glyph::FontRef, ch: char) -> [[bool; 8]; 8] {
    use ab_glyph::{Font, ScaleFont};
    let mut cell = [[false; 8]; 8];
    let ascent = font.as_scaled(8.0).ascent();
    let g = font
        .glyph_id(ch)
        .with_scale_and_position(8.0, ab_glyph::point(0.0, ascent));
    if let Some(o) = font.outline_glyph(g) {
        let b = o.px_bounds();
        o.draw(|x, y, cover| {
            let (x, y) = (x as i32 + b.min.x as i32, y as i32 + b.min.y as i32);
            if cover > 0.5 && (0..8).contains(&x) && (0..8).contains(&y) {
                cell[y as usize][x as usize] = true;
            }
        });
    }
    cell
}

/// The C64 Pro Mono character for screen code `code` (`$80`–`$FF`
/// reversed): the font holds both character sets in screen-code order,
/// the upper-case and graphics set from U+EE00 and the lower-case set
/// from U+EF00.
pub(crate) fn screen_glyph(code: u8, lower: bool) -> char {
    let base = if lower { 0xEF00 } else { 0xEE00 };
    char::from_u32(base + u32::from(code)).unwrap_or(' ')
}

/// A text-screen dump drawn as the C64 shows it (VIEW-12): 320×200 C64
/// colour numbers, each cell's character in its colour on the background.
pub(crate) fn screen_pixels(
    font: &[u8],
    dump: &sector64::screendump::ScreenDump,
    lower: bool,
) -> Result<Vec<u8>, String> {
    let font = font_ref(font)?;
    let paper = dump.paper();
    let mut px = vec![paper; 320 * 200];
    let mut glyphs = std::collections::HashMap::new();
    for (i, &code) in dump.chars.iter().enumerate() {
        let bits = *glyphs
            .entry(code)
            .or_insert_with(|| glyph_bits(&font, screen_glyph(code, lower)));
        let ink = dump.ink(i);
        let (x0, y0) = (i % 40 * 8, i / 40 * 8);
        for (y, line) in bits.iter().enumerate() {
            for (x, &on) in line.iter().enumerate() {
                if on {
                    px[(y0 + y) * 320 + x0 + x] = ink;
                }
            }
        }
    }
    Ok(px)
}

/// Draw `lines` with `font` (C64 Pro Mono's bytes) and encode it as a PNG.
pub(crate) fn directory_png(
    font: &[u8],
    lines: &[ScreenLine],
    scale: usize,
) -> Result<Vec<u8>, String> {
    let font = font_ref(font)?;
    let rows = rows(lines);
    // The C64's blue and light blue, in the palette in use.
    let colors = crate::palette::current();
    let (blue, light_blue) = (colors[6], colors[14]);
    let (cols, lines_n) = (40 + 2 * BORDER, rows.len() + 2 * BORDER);
    let (w, h) = (cols * 8 * scale, lines_n * 8 * scale);
    let mut px = vec![0u8; w * h * 3];
    let mut set = |x: usize, y: usize, c: [u8; 3]| {
        for dy in 0..scale {
            for dx in 0..scale {
                let at = ((y * scale + dy) * w + x * scale + dx) * 3;
                px[at..at + 3].copy_from_slice(&c);
            }
        }
    };
    // The border, then the screen.
    for y in 0..lines_n * 8 {
        for x in 0..cols * 8 {
            set(x, y, light_blue);
        }
    }
    for y in 0..rows.len() * 8 {
        for x in 0..40 * 8 {
            set(BORDER * 8 + x, BORDER * 8 + y, blue);
        }
    }
    for (r, row) in rows.iter().enumerate() {
        for (c, &(b, reverse)) in row.iter().enumerate() {
            let (ink, paper) = if reverse {
                (blue, light_blue)
            } else {
                (light_blue, blue)
            };
            let (x0, y0) = ((BORDER + c) * 8, (BORDER + r) * 8);
            let cell = crate::petscii_glyph(b).map_or([[false; 8]; 8], |ch| glyph_bits(&font, ch));
            for (y, line) in cell.iter().enumerate() {
                for (x, &on) in line.iter().enumerate() {
                    set(x0 + x, y0 + y, if on { ink } else { paper });
                }
            }
        }
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(&px).map_err(|e| e.to_string())?;
    }
    Ok(out)
}
