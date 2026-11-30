//! Minimal PETSCII-to-UTF-8 rendering for display of filenames and disk names.
//!
//! This is deliberately a small, legible approximation of the uppercase/
//! graphics PETSCII set — enough to print a readable directory. It is not a
//! full character-set emulation, and it uses none of the original program's
//! font or rendering code. Shifted letters (`$C1`-`$DA`, and `$61`-`$7A`,
//! which the C64 draws the same way and GEOS uses for its mixed-case
//! names) show in lower case; bytes it does not map are shown as `.`.

/// Trailing padding byte used in CBM filenames (shifted space).
pub const PAD: u8 = 0xA0;

/// Render a PETSCII byte as a UTF-8 `char` for display.
pub fn char_of(b: u8) -> char {
    match b {
        0x20..=0x3F => b as char,            // space, digits, punctuation
        0x40..=0x5A => b as char,            // @, A-Z (uppercase PETSCII)
        0x5B..=0x5F => b as char,            // [ \ ] ^ _
        0xC1..=0xDA => (b - 0x60) as char,   // shifted letters -> a-z
        // The same letters again: the C64 draws $61-$7A as it draws
        // $C1-$DA. GEOS writes its mixed-case names in ASCII, so its
        // lower-case letters are these bytes ("QuickMove128").
        0x61..=0x7A => b as char,
        _ => '.',                            // graphics and controls: placeholder
    }
}

/// Decode a fixed-width CBM field, stopping at the first `PAD` byte, into a
/// trimmed display string.
pub fn field_to_string(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == PAD).unwrap_or(field.len());
    field[..end].iter().map(|&b| char_of(b)).collect()
}

/// Encode one display character as an uppercase-PETSCII byte. Characters
/// outside the printable `$20..=$5F` range become `?`.
pub fn encode_char(c: char) -> u8 {
    let u = c.to_ascii_uppercase() as u32;
    if (0x20..=0x5F).contains(&u) {
        u as u8
    } else {
        b'?'
    }
}

/// Encode a name into a fixed-width CBM field, truncated to `width` and padded
/// with `PAD` (shifted space).
pub fn encode_field(name: &str, width: usize) -> Vec<u8> {
    let mut v: Vec<u8> = name.chars().take(width).map(encode_char).collect();
    v.resize(width, PAD);
    v
}

/// Text as a C64 text file (a SEQ) holds it, in the C64's lower/upper-case
/// character set, the way `petcat -text` converts it:
/// - lower-case a-z become `$41`-`$5A` and upper-case A-Z `$C1`-`$DA`
///   (shown as lower and upper case on a C64 in that set);
/// - a line break (`\n`, `\r\n` or `\r`) becomes `$0D`;
/// - digits, space and the punctuation the C64 has stay as they are; `£`
///   (or `\\`) is `$5C`, `^` is `$5E` (↑), `_` is `$5F` (←), `π` (or `~`) is
///   `$FF`, and a tab becomes a space;
/// - `{$xx}` is byte `$xx`, so codes [`petscii_to_text`] wrote come back;
/// - anything else becomes `?`.
pub fn text_to_petscii(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let b = match c {
            'a'..='z' => c as u8 - 0x20,
            'A'..='Z' => c as u8 + 0x80,
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                0x0D
            }
            '\n' => 0x0D,
            '\t' => b' ',
            '£' | '\\' => 0x5C,
            'π' | '~' => 0xFF,
            '{' => {
                // `{$xx}`: a byte by number.
                let code: String = chars.clone().take(4).collect();
                let whole = code.chars().count() == 4 && code.is_ascii();
                match (code.strip_prefix('$'), code.ends_with('}') && whole) {
                    (Some(rest), true) => match u8::from_str_radix(&rest[..2], 16) {
                        Ok(v) => {
                            chars.nth(3);
                            v
                        }
                        Err(_) => b'?',
                    },
                    _ => b'?',
                }
            }
            ' '..='@' | '[' | ']' | '^' | '_' => c as u8,
            _ => b'?',
        };
        out.push(b);
    }
    out
}

/// A C64 text file (a SEQ) as UTF-8 text, the reverse of
/// [`text_to_petscii`]: `$41`-`$5A` as a-z, `$C1`-`$DA` (and `$61`-`$7A`)
/// as A-Z, `$0D` as a line break, `$A0` as a space, and any code with no
/// text form (graphics, colours, cursor moves) as `{$xx}`.
pub fn petscii_to_text(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            0x41..=0x5A => out.push((b + 0x20) as char),
            0xC1..=0xDA => out.push((b - 0x80) as char),
            0x61..=0x7A => out.push((b - 0x20) as char),
            0x0D => out.push('\n'),
            0xA0 => out.push(' '),
            0x5C => out.push('£'),
            0xFF => out.push('π'),
            0x20..=0x40 | 0x5B | 0x5D | 0x5E | 0x5F => out.push(b as char),
            _ => out.push_str(&format!("{{${b:02x}}}")),
        }
    }
    out
}

#[cfg(test)]
mod text_tests {
    #[test]
    fn text_goes_both_ways() {
        let text = "Hello World, 1+1=2!\nlower UPPER\r\n\tt\u{e9}st \u{a3}5 {$93}cls\n";
        let p = super::text_to_petscii(text);
        assert_eq!(&p[..6], &[0xC8, 0x45, 0x4C, 0x4C, 0x4F, b' ']);
        assert_eq!(
            p.iter().filter(|&&b| b == 0x0D).count(),
            3,
            "three line breaks"
        );
        assert!(
            p.windows(2).any(|w| w == [b' ', b'T']),
            "tab became a space"
        );
        assert!(p.contains(&b'?'), "the accented letter has no PETSCII");
        assert!(p.windows(2).any(|w| w == [0x5C, b'5']), "the pound sign");
        assert!(p.contains(&0x93), "a code by number");
        let back = super::petscii_to_text(&p);
        assert!(
            back.starts_with("Hello World, 1+1=2!\nlower UPPER\n t?st \u{a3}5 {$93}cls\n"),
            "{back}"
        );
        // Codes with no text form come out as {$xx} and go back in exactly.
        let all: Vec<u8> = (0..=255u8).collect();
        let round = super::text_to_petscii(&super::petscii_to_text(&all));
        let same = |a: u8, b: u8| {
            a == b || (0x61..=0x7A).contains(&a) && b == a + 0x60 || a == 0xA0 && b == b' '
        };
        assert!(
            all.iter().zip(&round).all(|(&a, &b)| same(a, b)),
            "{round:x?}"
        );
    }

    #[test]
    fn odd_braces_and_any_text_dont_panic() {
        for t in [
            "{", "{$", "{$}", "{$4", "{$4}", "{$zz}", "{$41", "{$é1}", "x{$41}y",
        ] {
            let _ = super::text_to_petscii(t);
        }
        assert_eq!(super::text_to_petscii("x{$41}y"), [b'X', 0x41, b'Y']);
        let mut x = 0x1234_5678u32;
        for _ in 0..3000 {
            let s: String = (0..12)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    ['{', '$', '}', 'a', '4', 'é', '\r', '\n', '£'][x as usize % 9]
                })
                .collect();
            let _ = super::text_to_petscii(&s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geos_mixed_case_names_read_as_letters() {
        // GEOS writes names in ASCII; the C64 draws $61-$7A like $C1-$DA.
        assert_eq!(
            field_to_string(b"QuickMove128\xA0\xA0\xA0\xA0"),
            "QuickMove128"
        );
        assert_eq!(char_of(0x61), char_of(0xC1));
        assert_eq!(char_of(0x7A), 'z');
        assert_eq!(char_of(0x60), '.', "still graphics");
        assert_eq!(char_of(0x7B), '.', "still graphics");
    }

    #[test]
    fn maps_letters_and_padding() {
        // "TEST" padded with shifted spaces.
        let mut f = [PAD; 16];
        f[..4].copy_from_slice(b"TEST");
        assert_eq!(field_to_string(&f), "TEST");
    }

    #[test]
    fn shifted_letters_become_lowercase() {
        assert_eq!(char_of(0xC1), 'a');
        assert_eq!(char_of(0xDA), 'z');
    }
}
