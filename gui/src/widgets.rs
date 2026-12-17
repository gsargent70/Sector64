//! The C64 look: palette, font, theme, icons, toasts and the small widgets the menus use.

use crate::*;

/// The Commodore 64 palette this UI is themed around (Pepto values).
pub(crate) mod c64 {
    use eframe::egui::Color32;
    /// Dark-blue screen background (colour 6).
    pub const BG: Color32 = Color32::from_rgb(0x35, 0x28, 0x79);
    /// A slightly darker blue for framing panels.
    pub const BG_PANEL: Color32 = Color32::from_rgb(0x2a, 0x20, 0x60);
    /// The darkest blue, for text-input wells.
    pub const WELL: Color32 = Color32::from_rgb(0x1e, 0x17, 0x48);
    /// Faint stripe on alternate rows.
    pub const STRIPE: Color32 = Color32::from_rgb(0x3d, 0x2f, 0x87);
    /// Light-blue accent (colour 14) — the classic border/cursor colour.
    pub const ACCENT: Color32 = Color32::from_rgb(0x7c, 0x6f, 0xd0);
    pub const ACCENT_DIM: Color32 = Color32::from_rgb(0x55, 0x4a, 0x9c);
    /// Bright light-blue text, lifted from the true value for legibility.
    pub const TEXT: Color32 = Color32::from_rgb(0xc9, 0xc2, 0xf0);
    pub const TEXT_DIM: Color32 = Color32::from_rgb(0x8e, 0x82, 0xc8);
    /// Near-white for emphasis (colour 1).
    pub const BRIGHT: Color32 = Color32::from_rgb(0xf2, 0xf0, 0xff);
    // File-type badge colours.
    pub const PRG: Color32 = Color32::from_rgb(0x8c, 0xc0, 0x70);
    pub const SEQ: Color32 = Color32::from_rgb(0x78, 0xc0, 0xc0);
    pub const USR: Color32 = Color32::from_rgb(0xb0, 0x80, 0xd0);
    pub const DEL: Color32 = Color32::from_rgb(0xa8, 0xa8, 0xa8);
    pub const REL: Color32 = Color32::from_rgb(0xc8, 0xc0, 0x60);
    pub const WARN: Color32 = Color32::from_rgb(0xd8, 0x80, 0x70);
    /// Disk map: allocated blocks nothing uses.
    pub const ORPHAN: Color32 = Color32::from_rgb(0xd8, 0xb0, 0x50);
    pub const OK: Color32 = Color32::from_rgb(0x8c, 0xc0, 0x70);
}

/// Sector64's own C64 font (APP-40), made by `tools/c64-font/make_font.py`
/// from Viznut's public-domain Unscii: the same metrics and PETSCII code
/// points as C64 Pro Mono, so it stands in for it everywhere.
pub(crate) const BUILTIN_FONT: &[u8] = include_bytes!("../assets/sector64-c64.ttf");

/// The font family behind [`fixed_text`].
const FIXED: &str = "fixed";

/// The text style for interface text set out in columns (the manual, menu
/// shortcuts, a tool's output): the interface's own font, but always one
/// with every letter the same width. `sync_fixed_text` defines it.
pub(crate) fn fixed_text() -> egui::TextStyle {
    egui::TextStyle::Name(FIXED.into())
}

/// Load the fonts. The C64 font is an installed C64 Pro Mono, unless
/// `builtin` asks for the built-in font or there is none; egui's own fonts
/// stay behind it for characters it hasn't got (⚠).
///
/// What's on the disk (the listing, previews, editors) is drawn in the
/// Monospace family, always the C64 font. The interface is drawn in the
/// Proportional one: the C64 font too, or with `regular` (APP-47) egui's
/// ordinary font. Returns whether C64 Pro Mono was used.
pub(crate) fn load_font(ctx: &egui::Context, builtin: bool, regular: bool) -> bool {
    let installed = if builtin { None } else { find_c64_font() };
    let pro_mono = installed.is_some();
    let data = match installed {
        Some(bytes) => egui::FontData::from_owned(bytes),
        None => egui::FontData::from_static(BUILTIN_FONT),
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("c64".to_owned(), data);
    use egui::FontFamily::{Monospace, Name, Proportional};
    let plain_fixed = fonts.families[&Monospace].clone();
    let mut c64 = plain_fixed.clone();
    c64.insert(0, "c64".to_owned());
    let (body, fixed) = if regular {
        // The ordinary font hasn't got every symbol the interface uses (▸ ✓
        // ▲): those come from the fixed-width one, or the C64 font.
        let mut body = fonts.families[&Proportional].clone();
        body.extend(plain_fixed.iter().cloned());
        body.push("c64".to_owned());
        let mut fixed = plain_fixed;
        fixed.push("c64".to_owned());
        (body, fixed)
    } else {
        (c64.clone(), c64.clone())
    };
    fonts.families.insert(Proportional, body);
    fonts.families.insert(Name(FIXED.into()), fixed);
    fonts.families.insert(Monospace, c64);
    ctx.set_fonts(fonts);
    pro_mono
}

/// The C64 font as a new install has it: C64 Pro Mono when it's installed.
#[cfg(test)]
pub(crate) fn load_c64_font(ctx: &egui::Context) -> bool {
    load_font(ctx, false, false)
}

/// Define [`fixed_text`] in the style. New fonts only arrive with the next
/// frame, and egui panics on a family it hasn't got, so until then it's
/// the C64 font.
pub(crate) fn sync_fixed_text(ctx: &egui::Context) {
    use egui::{FontFamily, FontId};
    let family = FontFamily::Name(FIXED.into());
    let now = ctx.style().text_styles.get(&fixed_text()).cloned();
    if now.as_ref().is_some_and(|f| f.family == family) {
        return;
    }
    let loaded = ctx.fonts(|f| f.families().contains(&family));
    if now.is_none() || loaded {
        let family = if loaded {
            family
        } else {
            FontFamily::Monospace
        };
        ctx.all_styles_mut(|s| {
            s.text_styles
                .insert(fixed_text(), FontId::new(16.0, family.clone()));
        });
    }
}

/// The bytes of the C64 font in use (`builtin`: the
/// built-in one), for drawing PETSCII into pictures (the directory PNG,
/// text screens).
pub(crate) fn c64_font_bytes(builtin: bool) -> std::borrow::Cow<'static, [u8]> {
    if !builtin {
        if let Some(b) = find_c64_font() {
            return b.into();
        }
    }
    BUILTIN_FONT.into()
}

/// The C64 Pro Mono glyph for PETSCII byte `b` in the C64's upper-case and
/// graphics set: the font puts each printable code at U+E000 plus the code
/// (`$20`-`$7F` and `$A0`-`$FF`). `None` for control codes.
pub(crate) fn petscii_glyph(b: u8) -> Option<char> {
    matches!(b, 0x20..=0x7F | 0xA0..=0xFF)
        .then(|| char::from_u32(0xE000 + u32::from(b)))
        .flatten()
}

/// A directory name drawn with its graphics characters, when it has any
/// (bytes plain text shows as `.`); `None` when the plain name already
/// shows it.
pub(crate) fn glyph_name(raw: &[u8; 16]) -> Option<String> {
    let end = raw
        .iter()
        .position(|&b| b == sector64::petscii::PAD)
        .unwrap_or(16);
    let mut changed = false;
    let shown = raw[..end]
        .iter()
        .map(|&b| match sector64::petscii::char_of(b) {
            '.' if b != b'.' => {
                changed = true;
                petscii_glyph(b).unwrap_or('.')
            }
            c => c,
        })
        .collect();
    changed.then_some(shown)
}

/// Locate the "C64 Pro Mono" TrueType file, via fontconfig first and then a few
/// common font directories. Only a path that actually names a C64 font is used
/// (fontconfig falls back to a default otherwise).
pub(crate) fn find_c64_font() -> Option<Vec<u8>> {
    #[cfg(not(windows))]
    if let Ok(out) = std::process::Command::new("fc-match")
        .args(["--format=%{file}", "C64 Pro Mono"])
        .output()
    {
        if out.status.success() {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if p.to_lowercase().contains("c64") {
                if let Ok(b) = std::fs::read(&p) {
                    return Some(b);
                }
            }
        }
    }
    // The folder holding the executable comes first, so a portable install
    // (zip next to the .exe) can keep a user-supplied font beside it.
    let mut dirs: Vec<String> = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.display().to_string()))
        .into_iter()
        .collect();
    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            dirs.push(format!("{local}/Microsoft/Windows/Fonts"));
        }
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:/Windows".into());
        dirs.push(format!("{windir}/Fonts"));
    }
    #[cfg(target_os = "macos")]
    {
        // Font Book installs to the first of these.
        let home = std::env::var("HOME").unwrap_or_default();
        dirs.push(format!("{home}/Library/Fonts"));
        dirs.push("/Library/Fonts".into());
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let home = std::env::var("HOME").unwrap_or_default();
        dirs.push(format!("{home}/.local/share/fonts"));
        dirs.push(format!("{home}/.fonts"));
        dirs.push("/usr/share/fonts".into());
        dirs.push("/usr/local/share/fonts".into());
    }
    let names = [
        "C64_Pro_Mono-STYLE.ttf",
        "C64 Pro Mono.ttf",
        "C64_Pro_Mono.ttf",
    ];
    for dir in dirs {
        for name in names {
            if let Ok(b) = std::fs::read(format!("{dir}/{name}")) {
                return Some(b);
            }
        }
    }
    None
}

/// Apply the retro C64 theme: the C64 font (see [`load_font`]), dark-blue panels,
/// light-blue text, square (un-rounded) widgets, a light-blue selection.
pub(crate) fn apply_c64_theme(ctx: &egui::Context) {
    use egui::{
        FontFamily::{Monospace, Proportional},
        FontId, Rounding, Stroke, TextStyle,
    };
    let mut style = (*ctx.style()).clone();

    // Sizes are multiples of 8 so the C64 Pro pixel grid renders crisp (2×/3×).
    style.text_styles = [
        (TextStyle::Heading, FontId::new(24.0, Proportional)),
        (TextStyle::Body, FontId::new(16.0, Proportional)),
        (TextStyle::Monospace, FontId::new(16.0, Monospace)),
        (TextStyle::Button, FontId::new(16.0, Proportional)),
        (TextStyle::Small, FontId::new(16.0, Proportional)),
        (fixed_text(), FontId::new(16.0, Monospace)),
    ]
    .into();

    let mut v = egui::Visuals::dark();
    v.panel_fill = c64::BG;
    v.window_fill = c64::BG_PANEL;
    v.extreme_bg_color = c64::WELL;
    v.faint_bg_color = c64::STRIPE;
    v.override_text_color = Some(c64::TEXT);
    v.hyperlink_color = c64::ACCENT;
    v.selection.bg_fill = c64::ACCENT;
    v.selection.stroke = Stroke::new(1.0, c64::BRIGHT);
    v.window_rounding = Rounding::ZERO;
    v.menu_rounding = Rounding::ZERO;

    let square = Rounding::ZERO;
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.rounding = square;
    }
    v.widgets.noninteractive.bg_fill = c64::BG_PANEL;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c64::ACCENT_DIM);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, c64::TEXT);
    v.widgets.inactive.bg_fill = c64::BG_PANEL;
    v.widgets.inactive.weak_bg_fill = c64::BG_PANEL;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, c64::ACCENT_DIM);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, c64::TEXT);
    v.widgets.hovered.bg_fill = c64::ACCENT_DIM;
    v.widgets.hovered.weak_bg_fill = c64::ACCENT_DIM;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, c64::ACCENT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, c64::BRIGHT);
    v.widgets.active.bg_fill = c64::ACCENT;
    v.widgets.active.weak_bg_fill = c64::ACCENT;
    v.widgets.active.bg_stroke = Stroke::new(1.0, c64::BRIGHT);
    v.widgets.active.fg_stroke = Stroke::new(1.0, c64::BG);

    style.visuals = v;
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    // egui keeps separate dark and light styles and, by default, follows the
    // OS theme; `set_style` alone only replaces the one active right now. On a
    // light-themed OS (common on Windows) egui would then switch to its stock
    // light style. Use the C64 look for both and pin the app to dark.
    let style = std::sync::Arc::new(style);
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
    ctx.set_theme(egui::ThemePreference::Dark);
}

/// 8×8 pixel-art button icons (`#` = ink, anything else = transparent),
/// doubled to 16×16 so they render as chunky C64-style pixels beside 16px text.
pub(crate) mod art {
    pub const FOLDER: [&str; 8] = [
        "........", ".###....", "######..", "#.....#.", "#.....#.", "#.....#.", "########",
        "........",
    ];
    pub const PLUS: [&str; 8] = [
        "........", "...##...", "...##...", "########", "########", "...##...", "...##...",
        "........",
    ];
    pub const FLOPPY: [&str; 8] = [
        "########", "#..##..#", "#..##..#", "#......#", "#.####.#", "#.#..#.#", "#.####.#",
        "########",
    ];
    pub const DOWN: [&str; 8] = [
        "...##...", "...##...", "...##...", "...##...", ".######.", "..####..", "...##...",
        "........",
    ];
    pub const TRASH: [&str; 8] = [
        "..####..", "########", "........", ".######.", ".#.##.#.", ".#.##.#.", ".######.",
        "..####..",
    ];
    pub const PENCIL: [&str; 8] = [
        "......##", ".....###", "....###.", "...###..", "..###...", ".###....", "###.....",
        "#.......",
    ];
    /// An eye: the preview pane.
    pub const EYE: [&str; 8] = [
        "........", "..####..", ".#....#.", "#..##..#", "#..##..#", ".#....#.", "..####..",
        "........",
    ];
    /// Two panes side by side.
    pub const PANES: [&str; 8] = [
        "########", "#..#...#", "#..#...#", "#..#...#", "#..#...#", "#..#...#", "#..#...#",
        "########",
    ];
    pub const DOC: [&str; 8] = [
        "######..", "#....#..", "#.##.#..", "#....#..", "#.##.#..", "#....#..", "#.##.#..",
        "######..",
    ];
}

/// Button-icon textures, built once from the pixel art.
#[derive(Clone)]
pub(crate) struct Icons {
    pub(crate) folder: egui::TextureHandle,
    pub(crate) plus: egui::TextureHandle,
    pub(crate) floppy: egui::TextureHandle,
    pub(crate) down: egui::TextureHandle,
    pub(crate) trash: egui::TextureHandle,
    pub(crate) pencil: egui::TextureHandle,
    pub(crate) doc: egui::TextureHandle,
    pub(crate) eye: egui::TextureHandle,
    pub(crate) panes: egui::TextureHandle,
    /// A transparent icon, so menu items without one line up with those with.
    pub(crate) blank: egui::TextureHandle,
    /// The app's floppy-disk logo (the window icon), for the menu bar.
    pub(crate) logo: egui::TextureHandle,
}

impl Icons {
    pub(crate) fn load(ctx: &egui::Context) -> Self {
        let mk = |name: &str, a: &[&str; 8]| {
            ctx.load_texture(
                name,
                pixel_image(a, c64::BRIGHT),
                egui::TextureOptions::NEAREST,
            )
        };
        Icons {
            folder: mk("i_folder", &art::FOLDER),
            plus: mk("i_plus", &art::PLUS),
            floppy: mk("i_floppy", &art::FLOPPY),
            down: mk("i_down", &art::DOWN),
            trash: mk("i_trash", &art::TRASH),
            pencil: mk("i_pencil", &art::PENCIL),
            doc: mk("i_doc", &art::DOC),
            eye: mk("i_eye", &art::EYE),
            panes: mk("i_panes", &art::PANES),
            blank: mk("i_blank", &["........"; 8]),
            logo: {
                let icon = make_icon();
                let img = egui::ColorImage::from_rgba_unmultiplied(
                    [icon.width as usize, icon.height as usize],
                    &icon.rgba,
                );
                ctx.load_texture("i_logo", img, egui::TextureOptions::LINEAR)
            },
        }
    }
}

/// Turn an 8×8 pixel-art grid into a 16×16 `ColorImage` (each cell a 2×2 block).
pub(crate) fn pixel_image(grid: &[&str; 8], ink: Color32) -> egui::ColorImage {
    let mut pixels = vec![Color32::TRANSPARENT; 16 * 16];
    for (y, row) in grid.iter().enumerate() {
        for (x, ch) in row.chars().enumerate().take(8) {
            if ch == '#' {
                for dy in 0..2 {
                    for dx in 0..2 {
                        pixels[(y * 2 + dy) * 16 + (x * 2 + dx)] = ink;
                    }
                }
            }
        }
    }
    egui::ColorImage {
        size: [16, 16],
        pixels,
    }
}

/// Shortcut keys as this platform names them: "Ctrl+K" is "Cmd+K" on a Mac
/// (the shortcuts test egui's `command` modifier, which is ⌘ there).
pub(crate) fn key_name(keys: &str) -> String {
    if cfg!(target_os = "macos") {
        keys.replace("Ctrl", "Cmd")
    } else {
        keys.to_string()
    }
}

/// A menu item's shortcut, set off from its name by a dash ("— Ctrl+K"). The
/// leading spaces keep a gap before the dash on the menu's widest item, and
/// the keys are padded to one width, in a fixed-width font, so the dashes
/// line up even though shortcuts are right-aligned.
pub(crate) fn key_hint(keys: &str) -> egui::RichText {
    egui::RichText::new(format!("    — {:<6}", key_name(keys))).text_style(fixed_text())
}

/// The one main action on a screen, in C64 inverse video: dark text on
/// the light text colour (9.8:1), brighter under the pointer.
pub(crate) fn primary_button(ui: &egui::Ui, label: &str) -> egui::Button<'static> {
    let id = egui::Id::new(("primary_button", label));
    let hovered = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    egui::Button::new(
        egui::RichText::new(label.to_string())
            .color(c64::WELL)
            .strong(),
    )
    .fill(if hovered { c64::BRIGHT } else { c64::TEXT })
    .stroke(egui::Stroke::new(1.0, c64::BRIGHT))
    .min_size(egui::vec2(0.0, 26.0))
}

/// Draw a [`primary_button`] and remember whether it's under the pointer,
/// so the next frame can light it.
pub(crate) fn add_primary(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let resp = ui.add(primary_button(ui, label));
    let id = egui::Id::new(("primary_button", label));
    let hovered = resp.hovered();
    ui.ctx().data_mut(|d| d.insert_temp(id, hovered));
    resp
}

/// A 16×16-icon button carrying `label` text.
pub(crate) fn icon_button<'a>(tex: &egui::TextureHandle, label: &'a str) -> egui::Button<'a> {
    let img = egui::Image::new(egui::load::SizedTexture::new(
        tex.id(),
        egui::vec2(16.0, 16.0),
    ));
    egui::Button::image_and_text(img, label)
}

/// A menu item: `label` with an icon (`blank` for none, so names line up)
/// and, unless `keys` is empty, its shortcut.
pub(crate) fn entry<'a>(
    icon: &egui::TextureHandle,
    label: &'a str,
    keys: &str,
) -> egui::Button<'a> {
    let b = icon_button(icon, label);
    if keys.is_empty() {
        b
    } else {
        b.shortcut_text(key_hint(keys))
    }
}

/// Add a menu item, enabled or not, with a tooltip for each state (empty
/// for none). Returns whether it was clicked, closing the menu if so.
pub(crate) fn menu_entry(
    ui: &mut egui::Ui,
    enabled: bool,
    button: egui::Button<'_>,
    tip: &str,
    disabled_tip: &str,
) -> bool {
    let mut r = ui.add_enabled(enabled, button);
    if !tip.is_empty() {
        r = r.on_hover_text(tip);
    }
    if !disabled_tip.is_empty() {
        r = r.on_disabled_hover_text(disabled_tip);
    }
    let clicked = r.clicked();
    if clicked {
        ui.close_menu();
    }
    clicked
}

/// The accent colour for a file-type mnemonic badge.
pub(crate) fn badge_color(mnemonic: &str) -> Color32 {
    match mnemonic {
        "prg" => c64::PRG,
        "seq" => c64::SEQ,
        "usr" => c64::USR,
        "del" => c64::DEL,
        "rel" => c64::REL,
        _ => c64::TEXT_DIM,
    }
}

/// How long a toast stays fully visible before it starts to fade, and how long
/// the fade-out lasts (seconds).
pub(crate) const TOAST_TTL: f64 = 4.5;
pub(crate) const TOAST_FADE: f64 = 0.6;

/// Severity of a transient toast, which picks its border colour and tag.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum ToastKind {
    Success,
    Error,
    Info,
}

impl ToastKind {
    /// Classify a status message into a toast severity by its wording.
    pub(crate) fn of(msg: &str) -> ToastKind {
        let l = msg.to_ascii_lowercase();
        if l.contains("fail")
            || l.contains("error")
            || l.contains("cannot")
            || l.contains("unknown")
        {
            ToastKind::Error
        } else if l.starts_with("select ")
            || l.starts_with("enter ")
            || l.contains("at least")
            || l.contains("nothing to")
            || l.contains("holds exactly")
            || l.starts_with("run in vice: ")
        {
            ToastKind::Info
        } else {
            ToastKind::Success
        }
    }

    pub(crate) fn color(self) -> egui::Color32 {
        match self {
            ToastKind::Success => c64::OK,
            ToastKind::Error => c64::WARN,
            ToastKind::Info => c64::ACCENT,
        }
    }

    pub(crate) fn tag(self) -> &'static str {
        match self {
            ToastKind::Success => "OK",
            ToastKind::Error => "ERR",
            ToastKind::Info => "i",
        }
    }
}

/// A transient on-screen notification, stacked at the bottom-right.
pub(crate) struct Toast {
    pub(crate) kind: ToastKind,
    pub(crate) text: String,
    /// `ctx.input().time` at which this toast was created.
    pub(crate) born: f64,
}

/// A small procedurally-drawn 3.5" floppy icon (48×48 RGBA) for the window.
pub(crate) fn make_icon() -> egui::IconData {
    let (w, h) = (48usize, 48usize);
    let mut rgba = vec![0u8; w * h * 4];
    let mut fill = |x0: usize, y0: usize, x1: usize, y1: usize, c: [u8; 4]| {
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                let i = (y * w + x) * 4;
                rgba[i..i + 4].copy_from_slice(&c);
            }
        }
    };
    let body = [0x2b, 0x4b, 0x7a, 0xff];
    let shutter = [0xb8, 0xbe, 0xc8, 0xff];
    let label = [0xef, 0xef, 0xe6, 0xff];
    fill(5, 5, 43, 43, body); // disk body
    fill(16, 7, 32, 19, shutter); // metal shutter, centred on the top edge
    fill(23, 9, 27, 17, body); // its window, off-centre as on a real disk
    fill(10, 24, 38, 40, label); // write-on label
    let lines = [0x9a, 0x92, 0xc0, 0xff];
    fill(12, 29, 36, 31, lines); // ruled lines on the label, as in the
    fill(12, 32, 36, 34, lines); // launcher icon (packaging/sector64.svg)
    fill(12, 36, 28, 38, lines);
    // Bevel both top corners: 4 pixels cut at 45°.
    for y in 5..9 {
        for k in 0..9 - y {
            for x in [5 + k, 42 - k] {
                let i = (y * w + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    egui::IconData {
        rgba,
        width: w as u32,
        height: h as u32,
    }
}
