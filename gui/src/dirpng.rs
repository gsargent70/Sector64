//! A picture of a directory as a C64 shows it (VIEW-17): the listing in
//! the C64 Pro Mono font, light blue on blue inside a light blue border,
//! 40 columns, each C64 pixel `scale` pixels square, saved as a PNG.

use sector64::dirlisting::ScreenLine;

/// The C64's blue and light blue.
const BLUE: [u8; 3] = [0x35, 0x28, 0x79];
const LIGHT_BLUE: [u8; 3] = [0x6c, 0x5e, 0xb5];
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

/// Draw `lines` with `font` (C64 Pro Mono's bytes) and encode it as a PNG.
pub(crate) fn directory_png(
    font: &[u8],
    lines: &[ScreenLine],
    scale: usize,
) -> Result<Vec<u8>, String> {
    use ab_glyph::{Font, FontRef, ScaleFont};
    let font =
        FontRef::try_from_slice(font).map_err(|e| format!("the C64 font can't be read: {e}"))?;
    let scaled = font.as_scaled(8.0);
    let rows = rows(lines);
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
            set(x, y, LIGHT_BLUE);
        }
    }
    for y in 0..rows.len() * 8 {
        for x in 0..40 * 8 {
            set(BORDER * 8 + x, BORDER * 8 + y, BLUE);
        }
    }
    for (r, row) in rows.iter().enumerate() {
        for (c, &(b, reverse)) in row.iter().enumerate() {
            let (ink, paper) = if reverse {
                (BLUE, LIGHT_BLUE)
            } else {
                (LIGHT_BLUE, BLUE)
            };
            let (x0, y0) = ((BORDER + c) * 8, (BORDER + r) * 8);
            let mut cell = [[false; 8]; 8];
            if let Some(ch) = crate::petscii_glyph(b) {
                let g = font
                    .glyph_id(ch)
                    .with_scale_and_position(8.0, ab_glyph::point(0.0, scaled.ascent()));
                if let Some(o) = font.outline_glyph(g) {
                    let b = o.px_bounds();
                    o.draw(|x, y, cover| {
                        let (x, y) = (x as i32 + b.min.x as i32, y as i32 + b.min.y as i32);
                        if cover > 0.5 && (0..8).contains(&x) && (0..8).contains(&y) {
                            cell[y as usize][x as usize] = true;
                        }
                    });
                }
            }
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
