//! The hex editor (EDIT-15): a whole file's bytes in hex and text, edited
//! in a window with its own Undo, and written back to the disk or archive
//! in one step (which the pane's Undo takes back).

use crate::sector::{hex_digit, text_byte, text_char};
use crate::*;

/// One edit, for the editor's own Undo and Redo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// Byte `at` went from `old` to `new`.
    Set { at: usize, old: u8, new: u8 },
    /// `byte` was put in at `at`, moving the rest along.
    Insert { at: usize, byte: u8 },
    /// `byte` was taken out of `at`.
    Delete { at: usize, byte: u8 },
}

/// The hex editor's state: which file, its bytes as they were and as
/// edited, the cursor, and the edits made.
#[derive(Default)]
pub(crate) struct HexEditor {
    /// The pane it was opened from ([`App::sector_source`]) and the file's
    /// index and name there.
    pub(crate) source: String,
    pub(crate) index: usize,
    pub(crate) name: String,
    /// The file is a PRG, so bytes 0 and 1 are its load address.
    pub(crate) is_prg: bool,
    /// The bytes as last read or written, and as edited.
    pub(crate) original: Vec<u8>,
    pub(crate) buf: Vec<u8>,
    /// The byte the cursor is on; `buf.len()` is just past the end, where
    /// typing adds bytes.
    pub(crate) cursor: usize,
    /// The next hex digit typed is the cursor byte's low one.
    pub(crate) low_nibble: bool,
    /// Typing goes into the text column (else the hex).
    pub(crate) text_mode: bool,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The file isn't in the pane any more (it was deleted, or the pane
    /// shows something else), so it can't be written.
    pub(crate) lost: bool,
    /// Scroll the grid to the cursor next frame.
    pub(crate) follow: bool,
    /// The Go To field's text.
    pub(crate) goto: String,
}

impl HexEditor {
    pub(crate) fn open(
        source: String,
        index: usize,
        name: String,
        is_prg: bool,
        data: Vec<u8>,
    ) -> Self {
        HexEditor {
            source,
            index,
            name,
            is_prg,
            buf: data.clone(),
            original: data,
            ..Default::default()
        }
    }

    pub(crate) fn modified(&self) -> bool {
        self.buf != self.original
    }

    /// Whether byte `i` differs from the file as it was (every byte after
    /// an insert or delete does, as they've moved).
    pub(crate) fn changed(&self, i: usize) -> bool {
        self.original.get(i) != self.buf.get(i)
    }

    /// How many bytes differ from the file as it was.
    pub(crate) fn changed_count(&self) -> usize {
        sector64::compare::bytes_differing(&self.original, &self.buf)
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn apply(&mut self, step: Step) {
        match step {
            Step::Set { at, new, .. } => self.buf[at] = new,
            Step::Insert { at, byte } => self.buf.insert(at, byte),
            Step::Delete { at, .. } => {
                self.buf.remove(at);
            }
        }
    }

    fn unapply(&mut self, step: Step) {
        match step {
            Step::Set { at, old, .. } => self.buf[at] = old,
            Step::Insert { at, .. } => {
                self.buf.remove(at);
            }
            Step::Delete { at, byte } => self.buf.insert(at, byte),
        }
    }

    fn push(&mut self, step: Step) {
        self.apply(step);
        self.undo.push(step);
        self.redo.clear();
    }

    /// Where an edit happened, for putting the cursor back there.
    fn at(step: Step) -> usize {
        match step {
            Step::Set { at, .. } | Step::Insert { at, .. } | Step::Delete { at, .. } => at,
        }
    }

    pub(crate) fn undo(&mut self) {
        if let Some(step) = self.undo.pop() {
            self.unapply(step);
            self.redo.push(step);
            self.place(Self::at(step));
        }
    }

    pub(crate) fn redo(&mut self) {
        if let Some(step) = self.redo.pop() {
            self.apply(step);
            self.undo.push(step);
            self.place(Self::at(step));
        }
    }

    /// Put byte `value` at the cursor: over the byte there, or added at
    /// the end. With `merge`, an edit of this same byte just made (the
    /// high hex digit) takes the new value instead of being a new step.
    fn put(&mut self, value: u8, merge: bool) {
        let at = self.cursor;
        if merge {
            match self.undo.last_mut() {
                Some(Step::Set { at: a, new, .. }) | Some(Step::Insert { at: a, byte: new })
                    if *a == at =>
                {
                    *new = value;
                    self.buf[at] = value;
                    self.redo.clear();
                    return;
                }
                _ => {}
            }
        }
        if at == self.buf.len() {
            self.push(Step::Insert { at, byte: value });
        } else if self.buf[at] != value || merge {
            let old = self.buf[at];
            self.push(Step::Set {
                at,
                old,
                new: value,
            });
        }
    }

    /// Type a hex digit into the cursor byte: the high digit, then the low
    /// one, then on to the next byte.
    pub(crate) fn type_digit(&mut self, digit: u8) {
        let cur = self.buf.get(self.cursor).copied().unwrap_or(0);
        if self.low_nibble {
            self.put((cur & 0xF0) | digit, true);
            self.low_nibble = false;
            self.move_cursor(1);
        } else {
            // A step of its own even when the digit matches, so the low
            // digit has one to join.
            let at = self.cursor;
            let value = (digit << 4) | (cur & 0x0F);
            if at == self.buf.len() {
                self.push(Step::Insert { at, byte: value });
            } else {
                self.push(Step::Set {
                    at,
                    old: cur,
                    new: value,
                });
            }
            self.low_nibble = true;
        }
    }

    /// Type a character into the text column: its C64 byte at the cursor,
    /// then on to the next.
    pub(crate) fn type_char(&mut self, c: char) {
        if let Some(b) = text_byte(c) {
            self.put(b, false);
            self.move_cursor(1);
        }
    }

    /// Put a zero byte in at the cursor, moving the rest along.
    pub(crate) fn insert(&mut self) {
        let at = self.cursor;
        self.push(Step::Insert { at, byte: 0 });
        self.low_nibble = false;
        self.follow = true;
    }

    /// Take out the byte at the cursor.
    pub(crate) fn delete(&mut self) {
        let at = self.cursor;
        if let Some(&byte) = self.buf.get(at) {
            self.push(Step::Delete { at, byte });
        }
        self.low_nibble = false;
        self.follow = true;
    }

    /// Take out the byte before the cursor.
    pub(crate) fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.delete();
        }
    }

    pub(crate) fn move_cursor(&mut self, delta: i64) {
        let to = (self.cursor as i64 + delta).clamp(0, self.buf.len() as i64);
        self.place(to as usize);
    }

    pub(crate) fn place(&mut self, i: usize) {
        self.cursor = i.min(self.buf.len());
        self.low_nibble = false;
        self.follow = true;
    }

    /// Forget the edits: back to the file as it was.
    pub(crate) fn revert(&mut self) {
        self.buf = self.original.clone();
        self.undo.clear();
        self.redo.clear();
        self.place(self.cursor);
    }

    /// The bytes were written: they're now the file as it is.
    pub(crate) fn written(&mut self) {
        self.original = self.buf.clone();
    }

    /// The file changed underneath (the pane's Undo, say) while nothing
    /// was edited here: show it as it is now.
    pub(crate) fn reload(&mut self, data: Vec<u8>) {
        self.buf = data.clone();
        self.original = data;
        self.undo.clear();
        self.redo.clear();
        self.place(self.cursor);
    }

    /// The C64 address of byte `i` of a PRG (after its two-byte load
    /// address), if it is one.
    pub(crate) fn address(&self, i: usize) -> Option<u16> {
        if !self.is_prg || i < 2 || self.buf.len() < 2 {
            return None;
        }
        let load = u16::from_le_bytes([self.buf[0], self.buf[1]]);
        Some(load.wrapping_add((i - 2) as u16))
    }

    /// The offset the Go To field names: `$1F`/`0x1F` hex, or decimal.
    /// With `@` first, a PRG's C64 address (`@$0810`).
    pub(crate) fn parse_goto(&self, text: &str) -> Option<usize> {
        let t = text.trim();
        let (addr, t) = match t.strip_prefix('@') {
            Some(rest) => (true, rest.trim()),
            None => (false, t),
        };
        let n = if let Some(h) = t.strip_prefix('$').or_else(|| t.strip_prefix("0x")) {
            usize::from_str_radix(h, 16).ok()?
        } else {
            t.parse().ok()?
        };
        if addr {
            let load = self.address(2)? as usize;
            n.checked_sub(load).map(|o| o + 2)
        } else {
            Some(n)
        }
        .filter(|&o| o <= self.buf.len())
    }
}

/// The grid's columns: the offset (`digits` wide), two spaces, sixteen
/// hex bytes (a gap after the eighth), two spaces, the text.
struct Cols {
    digits: usize,
}

impl Cols {
    fn hex0(&self) -> usize {
        self.digits + 2
    }
    fn hex(&self, i: usize) -> usize {
        self.hex0() + i * 3 + usize::from(i >= 8)
    }
    fn text0(&self) -> usize {
        self.hex0() + 16 * 3 + 1 + 1
    }
    fn total(&self) -> usize {
        self.text0() + 16
    }
    /// The byte (0..16) of a row under column `col`, and whether it's in
    /// the text part.
    fn byte_at(&self, col: usize) -> Option<(usize, bool)> {
        if (self.text0()..self.total()).contains(&col) {
            return Some((col - self.text0(), true));
        }
        (0..16)
            .find(|&i| (self.hex(i)..self.hex(i) + 2).contains(&col))
            .map(|i| (i, false))
    }
}

/// What the hex editor window needs from the app.
pub(crate) struct HexView {
    /// The pane can take the bytes back (an editable disk or a new archive).
    pub(crate) writable: bool,
}

/// Draw the hex editor: the file and its size, Undo / Redo / Insert /
/// Delete / Go To, the grid, where the cursor is, and Write / Revert.
pub(crate) fn hex_editor_ui(
    ui: &mut egui::Ui,
    ed: &mut HexEditor,
    v: &HexView,
    open: &mut bool,
    acts: &mut Vec<Act>,
) {
    let cols = Cols {
        digits: if ed.buf.len() > 0xFFFF { 6 } else { 4 },
    };
    // The grid's font: the usual monospace, smaller if the grid wouldn't
    // fit the screen (the C64 font is wide).
    let mut font = egui::TextStyle::Monospace.resolve(ui.style());
    let cw = ui.fonts(|f| f.glyph_width(&font, '0'));
    let fit = (ui.ctx().screen_rect().width() - 80.0) / (cols.total() as f32 * cw);
    if fit < 1.0 {
        font.size = (font.size * fit).floor().max(7.0);
    }
    let cw = ui.fonts(|f| f.glyph_width(&font, '0'));
    let rh = ui.fonts(|f| f.row_height(&font)) + 3.0;
    let width = cols.total() as f32 * cw;
    ui.set_max_width(width + 16.0);
    let editable = v.writable && !ed.lost;

    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(format!("\"{}\"", ed.name)).color(c64::bright()));
        let mut size = format!("{} bytes", ed.buf.len());
        if ed.buf.len() != ed.original.len() {
            size += &format!(" (was {})", ed.original.len());
        }
        ui.label(egui::RichText::new(size).color(c64::text_dim()));
    });
    if ed.lost {
        ui.label(
            egui::RichText::new(
                "⚠ This file isn't in the pane any more, so it can't be written back.",
            )
            .color(c64::warn()),
        );
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(ed.can_undo(), egui::Button::new("Undo"))
            .on_hover_text("take back the last edit here (Ctrl+Z in the grid)")
            .clicked()
        {
            ed.undo();
        }
        if ui
            .add_enabled(ed.can_redo(), egui::Button::new("Redo"))
            .on_hover_text("do again what Undo took back (Ctrl+Y in the grid)")
            .clicked()
        {
            ed.redo();
        }
        ui.separator();
        if ui
            .add_enabled(editable, egui::Button::new("Insert"))
            .on_hover_text("put a zero byte in at the cursor (Insert)")
            .clicked()
        {
            ed.insert();
        }
        let on_byte = ed.cursor < ed.buf.len();
        if ui
            .add_enabled(editable && on_byte, egui::Button::new("Delete"))
            .on_hover_text("take out the byte at the cursor (Delete)")
            .clicked()
        {
            ed.delete();
        }
        ui.separator();
        ui.label("Go to");
        let hint = if ed.is_prg {
            "$1F or @$0810"
        } else {
            "$1F or 31"
        };
        let field = ui.add(
            egui::TextEdit::singleline(&mut ed.goto)
                .desired_width(110.0)
                .hint_text(hint),
        );
        let tip = if ed.is_prg {
            "an offset in the file ($ for hex), or @ and a C64 address"
        } else {
            "an offset in the file ($ for hex)"
        };
        let field = field.on_hover_text(tip);
        if field.lost_focus()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
        {
            if let Some(o) = ed.parse_goto(&ed.goto.clone()) {
                ed.place(o);
            }
        }
    });
    ui.add_space(4.0);

    // The grid, a row at a time as it scrolls into view.
    let rows = ed.buf.len() / 16 + 1;
    let total_h = rows as f32 * rh;
    let view_h = (ui.ctx().screen_rect().height() * 0.55).clamp(6.0 * rh, 24.0 * rh);
    let id = ui.make_persistent_id("hex_grid");
    let mut area = egui::ScrollArea::vertical()
        .id_salt("hex_scroll")
        .max_height(view_h)
        .auto_shrink([false, true]);
    if std::mem::take(&mut ed.follow) {
        let y = (ed.cursor / 16) as f32 * rh;
        let state = egui::scroll_area::State::load(ui.ctx(), ui.make_persistent_id("hex_scroll"));
        let top = state.map_or(0.0, |s| s.offset.y);
        if y < top {
            area = area.vertical_scroll_offset(y);
        } else if y + rh > top + view_h {
            area = area.vertical_scroll_offset(y + rh - view_h);
        }
    }
    let mut focused = false;
    area.show_viewport(ui, |ui, viewport| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, total_h), egui::Sense::hover());
        let resp = ui.interact(rect, id, egui::Sense::click());
        if resp.clicked() {
            resp.request_focus();
            if let Some(p) = resp.interact_pointer_pos() {
                let col = ((p.x - rect.min.x) / cw) as usize;
                let row = ((p.y - rect.min.y) / rh) as usize;
                if let Some((i, text)) = cols.byte_at(col) {
                    ed.place(row * 16 + i);
                    ed.follow = false;
                    ed.text_mode = text;
                }
            }
        }
        focused = resp.has_focus();
        if focused {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        tab: true,
                        escape: false,
                    },
                )
            });
            keys(ui, ed, editable, (view_h / rh) as i64);
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(viewport.translate(rect.min.to_vec2()), 2.0, c64::well());
        let at =
            |col: usize, row: usize| rect.min + egui::vec2(col as f32 * cw, row as f32 * rh + 1.5);
        let cursor_fill = if focused {
            c64::accent_dim()
        } else {
            c64::stripe()
        };
        let first = (viewport.min.y / rh).floor().max(0.0) as usize;
        let last = ((viewport.max.y / rh).ceil() as usize).min(rows);
        for row in first..last {
            painter.text(
                at(0, row),
                egui::Align2::LEFT_TOP,
                format!("{:0w$X}", row * 16, w = cols.digits),
                font.clone(),
                c64::text_dim(),
            );
            for i in 0..16 {
                let n = row * 16 + i;
                if n > ed.buf.len() {
                    break;
                }
                let (hx, tx) = (at(cols.hex(i), row), at(cols.text0() + i, row));
                let cell = |p: egui::Pos2, w: f32| {
                    egui::Rect::from_min_size(p - egui::vec2(0.0, 1.5), egui::vec2(w, rh))
                };
                if n == ed.cursor {
                    let (hex_fill, text_fill) = if ed.text_mode {
                        (c64::stripe(), cursor_fill)
                    } else {
                        (cursor_fill, c64::stripe())
                    };
                    painter.rect_filled(cell(hx, 2.0 * cw), 1.0, hex_fill);
                    painter.rect_filled(cell(tx, cw), 1.0, text_fill);
                    if ed.low_nibble {
                        let y = hx.y + rh - 2.5;
                        painter.line_segment(
                            [egui::pos2(hx.x + cw, y), egui::pos2(hx.x + 2.0 * cw, y)],
                            egui::Stroke::new(2.0, c64::bright()),
                        );
                    }
                }
                let Some(&b) = ed.buf.get(n) else {
                    // Just past the end: where typing adds bytes.
                    painter.text(
                        hx,
                        egui::Align2::LEFT_TOP,
                        "··",
                        font.clone(),
                        c64::text_dim(),
                    );
                    continue;
                };
                let color = if ed.changed(n) {
                    c64::orphan()
                } else if ed.is_prg && n < 2 {
                    c64::accent()
                } else {
                    c64::text()
                };
                painter.text(
                    hx,
                    egui::Align2::LEFT_TOP,
                    format!("{b:02X}"),
                    font.clone(),
                    color,
                );
                painter.text(
                    tx,
                    egui::Align2::LEFT_TOP,
                    text_char(b).to_string(),
                    font.clone(),
                    color,
                );
            }
        }
    });
    ui.add_space(4.0);

    // Where the cursor is, and Write / Revert.
    let mut info = match ed.buf.get(ed.cursor) {
        Some(&b) => format!("Offset ${0:X} ({0}) = ${1:02X} ({1})", ed.cursor, b),
        None => format!(
            "Offset ${0:X} ({0}): the end, where typing adds bytes",
            ed.cursor
        ),
    };
    if let Some(a) = ed.address(ed.cursor) {
        info += &format!(" · address ${a:04X}");
    }
    let changed = ed.changed_count();
    if changed > 0 {
        info += &format!(
            " · {changed} byte{} changed",
            if changed == 1 { "" } else { "s" }
        );
    }
    ui.label(info);
    ui.horizontal(|ui| {
        if ui.button("Close").clicked() {
            *open = false;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let modified = ed.modified();
            let write_tip = "write the bytes back to the file (the main Undo takes them back; \
                             Save writes the disk file)";
            let why = if ed.lost {
                "the file isn't in the pane any more"
            } else if !v.writable {
                "this pane is read-only: open a disk image, or copy the file to a new archive"
            } else {
                "nothing has changed yet"
            };
            if ui
                .add_enabled(editable && modified, egui::Button::new("Write"))
                .on_hover_text(write_tip)
                .on_disabled_hover_text(why)
                .clicked()
            {
                acts.push(Act::HexWrite);
            }
            if ui
                .add_enabled(modified || ed.can_undo(), egui::Button::new("Revert"))
                .on_hover_text("forget the edits made here since the file was opened or written")
                .clicked()
            {
                ed.revert();
            }
        });
    });
    let hint = if editable {
        "Click a byte in the hex to type hex digits, or in the text to type text (Tab \
         switches). Insert and Delete add and remove bytes; typing past the end adds them."
    } else {
        "View only. Arrows, PgUp/PgDn and Ctrl+Home/End move."
    };
    ui.label(egui::RichText::new(hint).color(c64::text_dim()));
}

/// The grid's keys, while it has the keyboard.
fn keys(ui: &egui::Ui, ed: &mut HexEditor, editable: bool, page: i64) {
    let events = ui.input(|i| i.events.clone());
    for e in events {
        match e {
            egui::Event::Text(text) if editable => {
                if ed.text_mode {
                    text.chars().for_each(|c| ed.type_char(c));
                } else {
                    text.chars()
                        .filter_map(hex_digit)
                        .for_each(|d| ed.type_digit(d));
                }
            }
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                let command = modifiers.command;
                match key {
                    egui::Key::Z if command && modifiers.shift => ed.redo(),
                    egui::Key::Z if command => ed.undo(),
                    egui::Key::Y if command => ed.redo(),
                    egui::Key::ArrowLeft => ed.move_cursor(-1),
                    egui::Key::ArrowRight => ed.move_cursor(1),
                    egui::Key::ArrowUp => ed.move_cursor(-16),
                    egui::Key::ArrowDown => ed.move_cursor(16),
                    egui::Key::PageUp => ed.move_cursor(-16 * page.max(1)),
                    egui::Key::PageDown => ed.move_cursor(16 * page.max(1)),
                    egui::Key::Home if command => ed.place(0),
                    egui::Key::End if command => ed.place(ed.buf.len()),
                    egui::Key::Home => ed.place(ed.cursor / 16 * 16),
                    egui::Key::End => ed.place((ed.cursor / 16 * 16 + 15).min(ed.buf.len())),
                    egui::Key::Tab => ed.text_mode = !ed.text_mode,
                    egui::Key::Insert if editable => ed.insert(),
                    egui::Key::Delete if editable => ed.delete(),
                    egui::Key::Backspace if editable => ed.backspace(),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ed(data: &[u8]) -> HexEditor {
        HexEditor::open(String::new(), 0, "F".into(), true, data.to_vec())
    }

    #[test]
    fn two_hex_digits_are_one_edit_and_move_on() {
        let mut e = ed(&[1, 8, 0x11, 0x22]);
        e.place(2);
        e.type_digit(0xA);
        assert!(e.low_nibble);
        assert_eq!(e.buf[2], 0xA1);
        e.type_digit(0xB);
        assert_eq!((e.buf[2], e.cursor), (0xAB, 3));
        assert_eq!(e.changed_count(), 1);
        e.undo();
        assert_eq!(e.buf, [1, 8, 0x11, 0x22]);
        assert!(!e.modified() && e.can_redo());
        e.redo();
        assert_eq!(e.buf[2], 0xAB);
        // Retyping the same digits is still an edit (Undo steps through it).
        e.place(3);
        e.type_digit(2);
        e.type_digit(2);
        assert_eq!(e.buf[3], 0x22);
        e.undo();
        e.undo();
        assert_eq!(e.buf[2], 0x11);
    }

    #[test]
    fn typing_past_the_end_adds_bytes_and_insert_delete_move_the_rest() {
        let mut e = ed(&[1, 8, 0x41]);
        e.place(3);
        e.type_digit(0xC);
        e.type_digit(0xD);
        e.type_char('B');
        assert_eq!(e.buf, [1, 8, 0x41, 0xCD, 0x42]);
        assert_eq!(e.cursor, 5);
        e.place(2);
        e.insert();
        assert_eq!(e.buf, [1, 8, 0, 0x41, 0xCD, 0x42]);
        e.delete();
        e.delete();
        assert_eq!(e.buf, [1, 8, 0xCD, 0x42]);
        e.place(4);
        e.backspace();
        assert_eq!((e.buf.as_slice(), e.cursor), (&[1, 8, 0xCD][..], 3));
        // Every step comes back, in order.
        while e.can_undo() {
            e.undo();
        }
        assert_eq!(e.buf, [1, 8, 0x41]);
        // Delete at the end does nothing.
        e.place(3);
        e.delete();
        assert!(!e.can_undo());
    }

    #[test]
    fn writing_reverting_and_reloading() {
        let mut e = ed(&[1, 8, 5]);
        e.place(2);
        e.type_char('A');
        assert!(e.modified());
        e.revert();
        assert!(!e.modified() && !e.can_undo());
        e.type_char('A');
        e.written();
        assert!(!e.modified() && e.can_undo());
        e.reload(vec![9]);
        assert_eq!((e.buf.as_slice(), e.cursor), (&[9][..], 1));
    }

    #[test]
    fn go_to_takes_offsets_and_c64_addresses() {
        let mut data = vec![0x01, 0x08];
        data.extend([0; 40]);
        let e = ed(&data);
        assert_eq!(e.parse_goto("$1F"), Some(0x1F));
        assert_eq!(e.parse_goto("0x10"), Some(0x10));
        assert_eq!(e.parse_goto("31"), Some(31));
        assert_eq!(e.parse_goto("@$0810"), Some(0x11));
        assert_eq!(e.parse_goto("@$0700"), None);
        assert_eq!(e.parse_goto("999"), None);
        assert_eq!(e.parse_goto("zz"), None);
        assert_eq!(e.address(2), Some(0x0801));
        assert_eq!(e.address(0x12), Some(0x0811));
        let not_prg = HexEditor::open(String::new(), 0, "S".into(), false, data);
        assert_eq!(not_prg.address(5), None);
        assert_eq!(not_prg.parse_goto("@$0810"), None);
    }

    #[test]
    fn columns_map_back_to_bytes() {
        let c = Cols { digits: 4 };
        for i in 0..16 {
            assert_eq!(c.byte_at(c.hex(i)), Some((i, false)));
            assert_eq!(c.byte_at(c.hex(i) + 1), Some((i, false)));
            assert_eq!(c.byte_at(c.text0() + i), Some((i, true)));
        }
        assert_eq!(c.byte_at(0), None);
        assert_eq!(c.byte_at(c.hex(7) + 2), None);
    }
}
