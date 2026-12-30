//! The 16 colours pictures and the C64's screen are drawn in (APP-56):
//! built in, or read from one of VICE's palette files (`.vpl`).
//!
//! The file is plain text: a line of `RR GG BB` in hex for each colour in
//! the C64's order, sometimes with a fourth number (a dither value, not
//! used), and `#` comments, two of which VICE's files use for `TYPE:` (the
//! video chip) and `NAME:`. The colours are kept in the settings, so the
//! file isn't needed again.
//!
//! Like the theme, the palette in use is kept per thread.

use crate::C64_PALETTE;
use std::path::Path;

pub(crate) type Rgb16 = [[u8; 3]; 16];

/// A palette read from a file, and what it's called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Palette {
    pub(crate) name: String,
    pub(crate) colors: Rgb16,
}

/// The built-in palette's colours.
pub(crate) const fn built_in() -> Rgb16 {
    let mut out = [[0; 3]; 16];
    let mut i = 0;
    while i < 16 {
        let (r, g, b, _) = C64_PALETTE[i];
        out[i] = [r, g, b];
        i += 1;
    }
    out
}

thread_local! {
    static CURRENT: std::cell::Cell<Rgb16> = const { std::cell::Cell::new(built_in()) };
}

/// The colours this thread draws C64 pictures in.
pub(crate) fn current() -> Rgb16 {
    CURRENT.get()
}

/// Draw C64 pictures in `palette`'s colours, or the built-in ones.
pub(crate) fn make_current(palette: Option<&Palette>) {
    CURRENT.set(palette.map_or(built_in(), |p| p.colors));
}

/// The most of a file that's read; VICE's largest is under 4 KB.
const MOST: u64 = 64 * 1024;

impl Palette {
    pub(crate) fn load(path: &Path) -> Result<Palette, String> {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(MOST).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        let stem = path
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        Palette::parse(&String::from_utf8_lossy(&bytes), &stem)
    }

    /// Read a palette file's text; `stem` names it when it doesn't.
    pub(crate) fn parse(text: &str, stem: &str) -> Result<Palette, String> {
        let mut name = String::new();
        let mut colors = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if let Some(comment) = line.strip_prefix('#') {
                let comment = comment.trim();
                if let Some(t) = comment.strip_prefix("TYPE:").map(str::trim) {
                    if !t.eq_ignore_ascii_case("VICII") {
                        return Err(format!(
                            "its colours are for another machine's video chip ({t}), not the C64's"
                        ));
                    }
                } else if let Some(t) = comment.strip_prefix("NAME:") {
                    name = t.trim().chars().take(40).collect();
                }
                continue;
            }
            if line.is_empty() {
                continue;
            }
            let nums: Option<Vec<u8>> = line
                .split_whitespace()
                .take(3)
                .map(|w| {
                    let hex = w.len() <= 2 && w.bytes().all(|b| b.is_ascii_hexdigit());
                    hex.then(|| u8::from_str_radix(w, 16).ok()).flatten()
                })
                .collect();
            match nums.as_deref() {
                Some(&[r, g, b]) => colors.push([r, g, b]),
                _ => {
                    return Err(format!(
                        "it isn't a VICE palette: line {} isn't three hex numbers",
                        n + 1
                    ))
                }
            }
        }
        let count = colors.len();
        let colors = colors
            .try_into()
            .map_err(|_| format!("a C64 palette has 16 colours and this file has {count}"))?;
        if name.is_empty() {
            name = stem.to_string();
        }
        Ok(Palette { name, colors })
    }
}

/// Where VICE keeps its C64 palettes, for the file window to start in.
pub(crate) fn vice_folder(vice_dir: &str) -> Option<std::path::PathBuf> {
    let mut places = Vec::new();
    if !vice_dir.is_empty() {
        let d = Path::new(vice_dir);
        // Windows: beside bin\ or the programs; elsewhere, under share/.
        places.extend([d.join("C64"), d.join("../C64"), d.join("../share/vice/C64")]);
    }
    places.extend([
        "/usr/share/vice/C64".into(),
        "/usr/local/share/vice/C64".into(),
    ]);
    places.into_iter().find(|p| p.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sixteen() -> String {
        (0..16).map(|i| format!("{i:02X} 0{i:x} ff\n")).collect()
    }

    #[test]
    fn a_palette_file_is_read() {
        let p = Palette::parse(&sixteen(), "mine").unwrap();
        assert_eq!(p.name, "mine");
        assert_eq!(p.colors[10], [0x10 - 6, 0x0a, 0xff]);
        // Comments, a name, Windows line ends, a fourth number.
        let text = sixteen().replace(" ff\n", " ff E\r\n\r\n");
        let p = Palette::parse(&format!("#\r\n# TYPE:VICII\r\n# NAME: Two\r\n{text}"), "x");
        assert_eq!(p.unwrap().name, "Two");
    }

    #[test]
    fn what_isnt_a_c64_palette_is_refused_with_the_reason() {
        let err = |t: &str| Palette::parse(t, "x").unwrap_err();
        assert!(err("").contains("this file has 0"));
        assert!(err(&(sixteen() + "00 00 00\n")).contains("this file has 17"));
        assert!(err("00 00\n").contains("line 1"));
        assert!(err("# ok\n00 00 GG\n").contains("line 2"));
        assert!(err("+1 00 00\n").contains("line 1"));
        assert!(err("\u{e9}\u{fffd} 00 00\n").contains("line 1"));
        assert!(err(&("# TYPE:TED\n".to_owned() + &sixteen())).contains("TED"));
    }

    /// Every C64 palette VICE comes with loads, and its Pepto (PAL) is the
    /// built-in one. Skipped without VICE.
    #[test]
    fn vices_own_palettes_load() {
        let Some(dir) = vice_folder("") else {
            return;
        };
        let mut n = 0;
        for f in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = f.path();
            if path.extension().is_some_and(|e| e == "vpl") {
                let p = Palette::load(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
                assert!(!p.name.is_empty());
                if path.ends_with("pepto-pal.vpl") {
                    assert_eq!(p.colors, built_in());
                }
                n += 1;
            }
        }
        assert!(n > 0);
    }
}
