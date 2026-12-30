//! Small windows: Help (manual, shortcuts, about), New Disk, and the unsaved-changes wording.

use crate::*;

/// The user manual, embedded so Help works with no external files.
pub(crate) const MANUAL: &str = include_str!("../MANUAL.md");

/// What the Help window shows.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum HelpPage {
    #[default]
    Manual,
    Shortcuts,
    About,
}

/// The Help window's About page: the name, version and licence.
pub(crate) fn about_ui(ui: &mut egui::Ui) {
    ui.add_space(8.0);
    ui.label(
        egui::RichText::new(format!("SECTOR64 v{}", env!("CARGO_PKG_VERSION")))
            .heading()
            .color(c64::accent())
            .strong(),
    );
    ui.label("A toolkit for Commodore disk images and archives.");
    ui.add_space(8.0);
    ui.label(egui::RichText::new("Licence: MIT or Apache-2.0").color(c64::text_dim()));
    ui.hyperlink_to(
        "github.com/gsargent70/Sector64",
        "https://github.com/gsargent70/Sector64",
    );
}

/// The text of the manual's section `title` (e.g. "KEYBOARD SHORTCUTS"):
/// everything between its heading and the next one, trimmed.
pub(crate) fn manual_section(title: &str) -> &'static str {
    let rule = "\n----------------------------------------------------------------\n";
    // A heading is "17. KEYBOARD SHORTCUTS" between two rules.
    let is_heading = |part: &str| {
        part.trim()
            .split_once(". ")
            .is_some_and(|(_, t)| t == title)
    };
    MANUAL
        .split(rule)
        .skip_while(|part| !is_heading(part))
        .nth(1)
        .map(str::trim)
        .unwrap_or("")
}

/// What the unsaved-changes prompt says, given which disks have unsaved
/// changes (e.g. "the open disk").
/// The disk formats File > New > Disk Image offers, by `new_fmt`.
/// The three 40-track D64s (FMT-26, `D64/40`) come straight after the
/// 35-track one.
pub(crate) const NEW_DISK_FORMATS: [(&str, &str); 8] = [
    ("D64", "1541, 664 blocks free"),
    ("D64/40", "SpeedDOS, 749 blocks free"),
    ("D64/40", "Dolphin, 749 blocks free"),
    ("D64/40", "stock, 664 blocks free"),
    ("D71", "1571, 1328 blocks free"),
    ("D81", "1581, 3160 blocks free"),
    ("D80", "8050, 2052 blocks free"),
    ("D82", "8250, 4133 blocks free"),
];

/// The New Disk dialog's contents: name, ID, format, and Create / Cancel.
/// `first` is true on the frame it opens, to put the cursor in the name.
pub(crate) fn new_disk_ui(
    ui: &mut egui::Ui,
    (name, id, fmt): (&mut String, &mut String, &mut usize),
    first: bool,
    create: &mut bool,
    close: &mut bool,
) {
    // One line per format: grow the window rather than wrap them.
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    egui::Grid::new("new_disk_grid")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            ui.label("Disk name");
            let field = ui.add(
                egui::TextEdit::singleline(name)
                    .char_limit(16)
                    .desired_width(180.0),
            );
            if first {
                field.request_focus();
            }
            ui.end_row();
            ui.label("ID");
            ui.add(
                egui::TextEdit::singleline(id)
                    .char_limit(2)
                    .desired_width(40.0),
            )
            .on_hover_text("two characters, shown after the name in the directory");
            ui.end_row();
        });
    // The formats go below, across the whole width, so the dialog still
    // fits a narrow window.
    ui.add_space(8.0);
    ui.label("Format");
    for (i, (label, about)) in NEW_DISK_FORMATS.iter().enumerate() {
        // The 40-track kinds go under one heading, indented, so the
        // dialog stays narrow.
        if *label != "D64/40" {
            ui.radio_value(fmt, i, format!("{label}  {about}"));
            continue;
        }
        if NEW_DISK_FORMATS[i - 1].0 != "D64/40" {
            ui.label("D64/40  40 tracks:");
        }
        let r = ui
            .indent(("new_disk_40", i), |ui| ui.radio_value(fmt, i, *about))
            .inner;
        {
            r.on_hover_text(if about.starts_with("stock") {
                "40 tracks; 36-40 are outside the BAM, as a stock 1541 formats \
                 them: only programs that know they're there use them"
            } else {
                "40 tracks, with 36-40 in the BAM where SpeedDOS or DolphinDOS \
                 keeps them, so files can use them. Needs a drive that steps \
                 past track 35"
            });
        }
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button("Create").clicked() {
            *create = true;
        }
        if ui.button("Cancel").clicked() {
            *close = true;
        }
    });
}

pub(crate) fn unsaved_message(which: &[&str]) -> String {
    let list = match which {
        [] => "Nothing".to_string(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    let verb = if which.len() > 1 { "have" } else { "has" };
    let mut s = format!("{list} {verb} unsaved changes.");
    s[..1].make_ascii_uppercase();
    s
}

/// The Disk Name dialog: the name and ID in the directory's header line.
/// `first` is true on the frame it opens, to put the cursor in the name.
pub(crate) fn disk_name_ui(
    ui: &mut egui::Ui,
    (name, id): (&mut String, &mut String),
    first: bool,
    ok: &mut bool,
    close: &mut bool,
) {
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    egui::Grid::new("disk_name_grid")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            ui.label("Disk name");
            let field = ui.add(
                egui::TextEdit::singleline(name)
                    .char_limit(16)
                    .desired_width(180.0),
            );
            if first {
                field.request_focus();
            }
            ui.end_row();
            ui.label("ID");
            ui.add(
                egui::TextEdit::singleline(id)
                    .char_limit(2)
                    .desired_width(40.0),
            )
            .on_hover_text("two characters, shown after the name in the directory");
            ui.end_row();
        });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button("OK").clicked() {
            *ok = true;
        }
        if ui.button("Cancel").clicked() {
            *close = true;
        }
    });
}

/// The Name Characters dialog: one directory entry's 16 name bytes being
/// edited a character at a time, PETSCII graphics included.
pub(crate) struct NameEdit {
    /// The entry, in directory order.
    pub(crate) index: usize,
    pub(crate) bytes: [u8; 16],
    /// How many bytes are in use; the rest is `$A0` padding.
    pub(crate) len: usize,
    /// Where the next character goes (16 when the name is full).
    pub(crate) cursor: usize,
}

impl NameEdit {
    pub(crate) fn new(index: usize, raw: [u8; 16]) -> NameEdit {
        let len = raw
            .iter()
            .position(|&b| b == sector64::petscii::PAD)
            .unwrap_or(16);
        NameEdit {
            index,
            bytes: raw,
            len,
            cursor: len,
        }
    }

    /// Put `b` at the cursor (over what's there) and move on.
    pub(crate) fn put(&mut self, b: u8) {
        if self.cursor < 16 && b != sector64::petscii::PAD {
            self.bytes[self.cursor] = b;
            self.cursor += 1;
            self.len = self.len.max(self.cursor);
        }
    }

    /// Remove the character at the cursor; the rest move left.
    pub(crate) fn delete(&mut self) {
        if self.cursor < self.len {
            self.bytes
                .copy_within(self.cursor + 1..self.len, self.cursor);
            self.len -= 1;
            self.bytes[self.len] = sector64::petscii::PAD;
        }
    }

    /// Remove the character before the cursor.
    pub(crate) fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.delete();
        }
    }

    pub(crate) fn move_cursor(&mut self, right: bool) {
        self.cursor = if right {
            (self.cursor + 1).min(self.len)
        } else {
            self.cursor.saturating_sub(1)
        };
    }

    /// The 16 bytes as they'll be written: the name, then `$A0` padding.
    pub(crate) fn raw(&self) -> [u8; 16] {
        let mut out = [sector64::petscii::PAD; 16];
        out[..self.len].copy_from_slice(&self.bytes[..self.len]);
        out
    }
}

/// The byte a typed character puts in a name: as the C64 shows it in its
/// upper-case set (letters in either case become `$41`-`$5A`).
pub(crate) fn typed_name_byte(c: char) -> Option<u8> {
    let u = c.to_ascii_uppercase();
    (u.is_ascii() && (0x20..=0x5F).contains(&(u as u32))).then_some(u as u8)
}

/// How one PETSCII code is drawn in the dialog, as the C64 shows it in its
/// upper-case and graphics set: plain text for `$20`-`$5F`, the C64 font's
/// glyph for the rest (so `$C1`-`$DA` are graphics, not letters), or the hex
/// code for a control code.
pub(crate) fn name_cell_text(b: u8) -> String {
    if (0x20..=0x5F).contains(&b) {
        return char::from(b).to_string();
    }
    match petscii_glyph(b) {
        Some(g) => g.to_string(),
        None => format!("{b:02X}"),
    }
}

/// The Name Characters dialog's contents: the name's 16 cells (click one to
/// put the cursor there), every printable PETSCII character to click in,
/// and OK / Cancel. Typing, arrows, Backspace and Delete are handled by the
/// caller.
pub(crate) fn name_chars_ui(ui: &mut egui::Ui, ed: &mut NameEdit, ok: &mut bool, close: &mut bool) {
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    ui.label(
        egui::RichText::new(
            "Click a cell to move the cursor, then click characters below or type.",
        )
        .color(c64::text_dim()),
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.label("\"");
        for i in 0..16 {
            let text = if i < ed.len {
                name_cell_text(ed.bytes[i])
            } else {
                " ".into()
            };
            let cell = egui::Button::new(egui::RichText::new(text).monospace())
                .selected(i == ed.cursor)
                .min_size(egui::vec2(22.0, 22.0));
            let tip = if i < ed.len {
                format!("${:02X}", ed.bytes[i])
            } else {
                "padding ($A0)".into()
            };
            if ui.add(cell).on_hover_text(tip).clicked() {
                ed.cursor = i.min(ed.len);
            }
        }
        ui.label("\"");
    });
    ui.horizontal(|ui| {
        if ui.button("◀").on_hover_text("cursor left").clicked() {
            ed.move_cursor(false);
        }
        if ui.button("▶").on_hover_text("cursor right").clicked() {
            ed.move_cursor(true);
        }
        if ui
            .button("Delete")
            .on_hover_text("remove the character at the cursor")
            .clicked()
        {
            ed.delete();
        }
        if ui.button("Clear").clicked() {
            *ed = NameEdit::new(ed.index, [sector64::petscii::PAD; 16]);
        }
        ui.label(format!("{} of 16", ed.len));
    });
    ui.add_space(6.0);
    // Every printable code: $20-$7F, then $A1-$FF ($A0 pads the name).
    egui::Grid::new("petscii_chars")
        .spacing([2.0, 2.0])
        .show(ui, |ui| {
            for row in (0x20..0x80u16)
                .step_by(16)
                .chain((0xA0..0x100u16).step_by(16))
            {
                for b in row..row + 16 {
                    let b = b as u8;
                    if b == sector64::petscii::PAD {
                        ui.label("");
                        continue;
                    }
                    let cell =
                        egui::Button::new(egui::RichText::new(name_cell_text(b)).monospace())
                            .min_size(egui::vec2(22.0, 22.0));
                    if ui.add(cell).on_hover_text(format!("${b:02X}")).clicked() {
                        ed.put(b);
                    }
                }
                ui.end_row();
            }
        });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button("OK").clicked() {
            *ok = true;
        }
        if ui.button("Cancel").clicked() {
            *close = true;
        }
    });
}

/// The loading overlay: the whole window dimmed (and not clickable), with
/// the file's name, how much is read, and Cancel. Returns whether Cancel
/// was clicked.
pub(crate) fn loading_ui(ctx: &egui::Context, l: &Loading) -> bool {
    let screen = ctx.screen_rect();
    let mut cancel = false;
    egui::Area::new(egui::Id::new("loading_shade"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click_and_drag());
            ui.painter()
                .rect_filled(rect, 0.0, egui::Color32::from_black_alpha(140));
        });
    egui::Window::new(egui::RichText::new("OPENING").color(c64::accent()).strong())
        .order(egui::Order::Tooltip)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            // At least this wide; the progress line widens it if it needs
            // to, and a long name is cut short rather than widening it.
            let width = 320.0f32.min(screen.width() - 60.0);
            ui.set_min_width(width);
            let name = l.path.file_name().unwrap_or(l.path.as_os_str());
            ui.set_max_width(width.max(420.0f32.min(screen.width() - 60.0)));
            ui.add(egui::Label::new(name.to_string_lossy()).truncate());
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            let read = l.read.load(std::sync::atomic::Ordering::Relaxed);
            // The words go above the bar: in the wide C64 font they don't
            // fit inside it.
            let (bar, text) = loading_progress(read, l.size);
            ui.label(egui::RichText::new(text).color(c64::text_dim()));
            ui.add(egui::ProgressBar::new(bar).animate(read >= l.size));
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    cancel
}

/// The progress bar's fill and words: how much of the file is read, then
/// "decoding" while the archive or disk is worked through.
pub(crate) fn loading_progress(read: u64, size: u64) -> (f32, String) {
    let mb = |n: u64| n as f64 / (1024.0 * 1024.0);
    if size == 0 || read >= size {
        (1.0, "Decoding…".into())
    } else {
        (
            read as f32 / size as f32,
            format!("Reading {:.1} of {:.1} MB", mb(read), mb(size)),
        )
    }
}

/// The types the Type and Address dialog offers, in order.
pub(crate) const PROP_TYPES: [(FileType, &str); 4] = [
    (FileType::Prg, "PRG"),
    (FileType::Seq, "SEQ"),
    (FileType::Usr, "USR"),
    (FileType::Del, "DEL"),
];

/// The Type and Address dialog: one file's type, and its load address
/// (its first two bytes), being changed.
pub(crate) struct FileProps {
    /// The file, by its row.
    pub(crate) index: usize,
    pub(crate) name: String,
    /// Which of [`PROP_TYPES`] is chosen.
    pub(crate) type_sel: usize,
    /// The address as typed, and what it was (`None` for a file too short
    /// to have one).
    pub(crate) addr: String,
    pub(crate) was: Option<u16>,
}

impl FileProps {
    pub(crate) fn new(index: usize, name: &str, file_type: FileType, data: &[u8]) -> FileProps {
        let was = (data.len() >= 2).then(|| u16::from_le_bytes([data[0], data[1]]));
        FileProps {
            index,
            name: name.to_string(),
            type_sel: PROP_TYPES
                .iter()
                .position(|t| t.0 == file_type)
                .unwrap_or(0),
            addr: was.map_or_else(String::new, |a| format!("${a:04X}")),
            was,
        }
    }

    /// The chosen type.
    pub(crate) fn file_type(&self) -> FileType {
        PROP_TYPES[self.type_sel.min(PROP_TYPES.len() - 1)].0
    }

    /// The address to write: `Ok(None)` when it's unchanged (or the file
    /// has none), `Err` when what's typed isn't an address.
    pub(crate) fn new_address(&self) -> Result<Option<u16>, String> {
        let Some(was) = self.was else { return Ok(None) };
        match sector64::diredit::parse_address(&self.addr) {
            Some(a) if a == was => Ok(None),
            Some(a) => Ok(Some(a)),
            None => Err(format!(
                "'{}' isn't an address: type $0801, 0x0801 or 2049",
                self.addr.trim()
            )),
        }
    }
}

/// The Type and Address dialog's contents.
pub(crate) fn file_props_ui(ui: &mut egui::Ui, p: &mut FileProps, ok: &mut bool, close: &mut bool) {
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    ui.label(format!("\"{}\"", p.name));
    ui.add_space(4.0);
    egui::Grid::new("file_props_grid")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            ui.label("Type");
            ui.horizontal(|ui| {
                for (i, (_, label)) in PROP_TYPES.iter().enumerate() {
                    ui.selectable_value(&mut p.type_sel, i, *label);
                }
            });
            ui.end_row();
            ui.label("Load address");
            if p.was.is_some() {
                ui.add(
                    egui::TextEdit::singleline(&mut p.addr)
                        .char_limit(6)
                        .desired_width(80.0),
                )
                .on_hover_text("where a PRG loads: its first two bytes ($0801 is BASIC's)");
            } else {
                ui.label(egui::RichText::new("(too short to have one)").color(c64::text_dim()));
            }
            ui.end_row();
        });
    if let Err(e) = p.new_address() {
        ui.label(egui::RichText::new(e).color(c64::warn()));
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui
            .add_enabled(p.new_address().is_ok(), egui::Button::new("OK"))
            .clicked()
        {
            *ok = true;
        }
        if ui.button("Cancel").clicked() {
            *close = true;
        }
    });
}
