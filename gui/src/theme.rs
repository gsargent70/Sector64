//! The interface's colours (APP-22): C64 blue, light and high contrast.
//!
//! A colour is asked for by what it's for (`c64::bg()`, `c64::accent()`),
//! and comes from the theme in use. What's drawn from a disk, such as
//! pictures and sprites, has the C64's own colours in every theme.
//!
//! The theme in use is kept per thread, not for the whole program: only the
//! window's thread draws, and tests run side by side in threads of their own.

use eframe::egui::Color32;

/// A theme's colours, each named for its use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Colors {
    /// Behind everything.
    pub(crate) bg: Color32,
    /// Panels, windows and buttons.
    pub(crate) bg_panel: Color32,
    /// Text fields and other wells.
    pub(crate) well: Color32,
    /// Alternate rows.
    pub(crate) stripe: Color32,
    /// Headings and frames, and the fill of the selected row (its text is
    /// drawn in `bg`).
    pub(crate) accent: Color32,
    /// Thin lines, and the fill under the pointer (text on it: `bright`).
    pub(crate) accent_dim: Color32,
    /// The fill of a chosen button or tab, and of selected text.
    pub(crate) select: Color32,
    pub(crate) text: Color32,
    pub(crate) text_dim: Color32,
    /// Emphasised text.
    pub(crate) bright: Color32,
    // File types.
    pub(crate) prg: Color32,
    pub(crate) seq: Color32,
    pub(crate) usr: Color32,
    pub(crate) del: Color32,
    pub(crate) rel: Color32,
    pub(crate) warn: Color32,
    pub(crate) ok: Color32,
    /// Disk map: allocated blocks nothing uses.
    pub(crate) orphan: Color32,
    /// The fill behind what Find found, in the Sector Editor.
    pub(crate) found: Color32,
    /// The fill behind bytes that differ, in Compare.
    pub(crate) differs: Color32,
}

/// The themes in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Theme {
    #[default]
    C64,
    Light,
    HighContrast,
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// The C64's start-up screen: dark blue (its colour 6) and light blue (14),
/// with the text lifted from the true value to read well.
const C64: Colors = Colors {
    bg: rgb(0x352879),
    bg_panel: rgb(0x2a2060),
    well: rgb(0x1e1748),
    stripe: rgb(0x3d2f87),
    accent: rgb(0x7c6fd0),
    accent_dim: rgb(0x554a9c),
    select: rgb(0x7c6fd0),
    text: rgb(0xc9c2f0),
    text_dim: rgb(0x8e82c8),
    bright: rgb(0xf2f0ff),
    prg: rgb(0x8cc070),
    seq: rgb(0x78c0c0),
    usr: rgb(0xb080d0),
    del: rgb(0xa8a8a8),
    rel: rgb(0xc8c060),
    warn: rgb(0xd88070),
    ok: rgb(0x8cc070),
    orphan: rgb(0xd8b050),
    found: rgb(0x3e5c3a),
    differs: rgb(0x8a3c48),
};

/// Dark blue ink on a pale page.
const LIGHT: Colors = Colors {
    bg: rgb(0xf1eff9),
    bg_panel: rgb(0xe3e0f2),
    well: rgb(0xffffff),
    stripe: rgb(0xe7e4f4),
    accent: rgb(0x483aa0),
    accent_dim: rgb(0xb4acdc),
    select: rgb(0xc3bbea),
    text: rgb(0x2b2450),
    text_dim: rgb(0x625a8c),
    bright: rgb(0x120d2c),
    prg: rgb(0x2f6b1c),
    seq: rgb(0x0f6464),
    usr: rgb(0x7a2fa6),
    del: rgb(0x5a5a5a),
    rel: rgb(0x6b5c00),
    warn: rgb(0xa8301c),
    ok: rgb(0x2f6b1c),
    orphan: rgb(0x8a5a00),
    found: rgb(0xb9e2ae),
    differs: rgb(0xf6b9bd),
};

/// White and yellow on black, with every line and mark bright.
const HIGH_CONTRAST: Colors = Colors {
    bg: rgb(0x000000),
    bg_panel: rgb(0x0c0c0c),
    well: rgb(0x262626),
    stripe: rgb(0x1c1c1c),
    accent: rgb(0xffe600),
    accent_dim: rgb(0x6a6a6a),
    select: rgb(0x2458d0),
    text: rgb(0xffffff),
    text_dim: rgb(0xd4d4d4),
    bright: rgb(0xffffff),
    prg: rgb(0x7dff5a),
    seq: rgb(0x5affff),
    usr: rgb(0xf0a0ff),
    del: rgb(0xdadada),
    rel: rgb(0xffe600),
    warn: rgb(0xff9a80),
    ok: rgb(0x7dff5a),
    orphan: rgb(0xffb020),
    found: rgb(0x00602a),
    differs: rgb(0xa00020),
};

thread_local! {
    static CURRENT: std::cell::Cell<Theme> = const { std::cell::Cell::new(Theme::C64) };
}

impl Theme {
    pub(crate) const ALL: [Theme; 3] = [Theme::C64, Theme::Light, Theme::HighContrast];

    /// The name Settings shows, and keeps.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Theme::C64 => "C64 blue",
            Theme::Light => "Light",
            Theme::HighContrast => "High contrast",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Theme> {
        Theme::ALL.into_iter().find(|t| t.name() == name)
    }

    pub(crate) fn about(self) -> &'static str {
        match self {
            Theme::C64 => "light blue on dark blue, as a C64 starts up",
            Theme::Light => "dark ink on a pale page",
            Theme::HighContrast => "white and yellow on black",
        }
    }

    pub(crate) fn is_light(self) -> bool {
        self == Theme::Light
    }

    pub(crate) const fn colors(self) -> &'static Colors {
        match self {
            Theme::C64 => &C64,
            Theme::Light => &LIGHT,
            Theme::HighContrast => &HIGH_CONTRAST,
        }
    }

    /// The theme this thread draws in.
    pub(crate) fn current() -> Theme {
        CURRENT.get()
    }

    pub(crate) fn make_current(self) {
        CURRENT.set(self);
    }
}

/// The colours of the theme in use.
pub(crate) mod c64 {
    use super::{Color32, Theme};

    macro_rules! colors {
        ($($name:ident)*) => {
            $(pub(crate) fn $name() -> Color32 {
                Theme::current().colors().$name
            })*
        };
    }
    colors! {
        bg bg_panel well stripe accent accent_dim select text text_dim bright
        prg seq usr del rel warn ok orphan found differs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG's contrast ratio, 1 (the same) to 21 (black on white).
    fn contrast(a: Color32, b: Color32) -> f64 {
        let lum = |c: Color32| {
            let f = |v: u8| {
                let v = f64::from(v) / 255.0;
                if v <= 0.040_45 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
        };
        let (a, b) = (lum(a), lum(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The new themes read well wherever text goes: at least WCAG's 4.5 for
    /// Light and 7 for High contrast.
    #[test]
    fn text_stands_out_in_the_new_themes() {
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
        for (theme, least) in [(Theme::Light, 4.5), (Theme::HighContrast, 7.0)] {
            let c = theme.colors();
            for (what, ink) in [
                ("text", c.text),
                ("text_dim", c.text_dim),
                ("bright", c.bright),
                ("accent", c.accent),
                ("prg", c.prg),
                ("seq", c.seq),
                ("usr", c.usr),
                ("del", c.del),
                ("rel", c.rel),
                ("warn", c.warn),
                ("ok", c.ok),
                ("orphan", c.orphan),
            ] {
                for paper in [c.bg, c.bg_panel, c.well, c.stripe] {
                    let r = contrast(ink, paper);
                    assert!(r >= least, "{theme:?} {what} on {paper:?}: {r:.1}");
                }
            }
            // On the fills, 4.5 in both.
            for (what, ink, fill) in [
                ("selected row", c.bg, c.accent),
                ("hovered", c.text, c.accent_dim),
                ("chosen", c.text, c.select),
                ("found", c.text, c.found),
                ("differs", c.bright, c.differs),
                ("main button", c.well, c.text),
            ] {
                let r = contrast(ink, fill);
                assert!(r >= 4.5, "{theme:?} {what}: {r:.1}");
            }
        }
    }

    #[test]
    fn names_come_back_as_their_theme() {
        for t in Theme::ALL {
            assert_eq!(Theme::from_name(t.name()), Some(t));
        }
        assert_eq!(Theme::from_name("Mauve"), None);
    }
}
