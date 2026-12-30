//! The BASIC editor window and its state.

use crate::*;

/// What the BASIC editor's two load buttons read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BasicSource {
    File,
    Selected,
}

/// The BASIC editor: a program's text, and where it's to go.
pub(crate) struct BasicEditor {
    pub(crate) text: String,
    pub(crate) name: String,
    pub(crate) dialect: BasicDialect,
    /// Where the program loads, when that isn't the dialect's usual address.
    pub(crate) load: Option<u16>,
    /// The text has changed since it was loaded, saved or added.
    pub(crate) modified: bool,
    /// A load button was pressed while the text was modified: press it again
    /// to lose the changes.
    pub(crate) confirm: Option<BasicSource>,
    /// One of its fields had the keyboard last frame (Esc takes it away
    /// before this frame's widgets can tell).
    pub(crate) typing: bool,
    /// The text tokenized as it stands; `None` when it needs doing.
    pub(crate) checked: Option<Result<Tokenized, Vec<TextProblem>>>,
    /// What followed the BASIC in the program that was listed (machine code,
    /// usually), and the address it loads at: it goes after the new program
    /// at the same address.
    pub(crate) tail: Option<(u16, Vec<u8>)>,
    /// The Find and Replace boxes.
    pub(crate) find: String,
    pub(crate) replace: String,
    pub(crate) match_case: bool,
    /// Renumber's first line number and step, as typed.
    pub(crate) renumber: (String, String),
    /// What the last Renumber, Find or Replace did.
    pub(crate) note: String,
    /// The text before the last Renumber or Replace All, for its Undo
    /// button; gone at the next change.
    pub(crate) before: Option<String>,
    /// Where the text's cursor or selection is, in characters.
    pub(crate) cursor: (usize, usize),
    /// A selection to make in the text and scroll to (a match found).
    pub(crate) select: Option<(usize, usize)>,
    /// Put the keyboard in the Find box (Ctrl+F).
    pub(crate) focus_find: bool,
}

impl Default for BasicEditor {
    fn default() -> Self {
        BasicEditor {
            text: String::new(),
            name: String::new(),
            dialect: BasicDialect::V2,
            load: None,
            modified: false,
            confirm: None,
            typing: false,
            checked: None,
            tail: None,
            find: String::new(),
            replace: String::new(),
            match_case: false,
            renumber: ("10".into(), "10".into()),
            note: String::new(),
            before: None,
            cursor: (0, 0),
            select: None,
            focus_find: false,
        }
    }
}

impl BasicEditor {
    /// The text tokenized, or what's wrong with it.
    pub(crate) fn check(&mut self) -> &Result<Tokenized, Vec<TextProblem>> {
        self.checked
            .get_or_insert_with(|| tokenize(&self.text, self.dialect, self.load))
    }

    /// Start again with other text, unmodified, and nothing to go after it.
    pub(crate) fn set_text(&mut self, text: String, load: Option<u16>) {
        self.text = text;
        self.load = load;
        self.modified = false;
        self.confirm = None;
        self.checked = None;
        self.tail = None;
        self.before = None;
        self.note.clear();
        self.cursor = (0, 0);
        self.select = None;
    }

    /// The text was changed by one of the editor's own tools: `before` is
    /// what it was, for the Undo button.
    fn changed(&mut self, before: String) {
        self.before = Some(before);
        self.modified = true;
        self.confirm = None;
        self.checked = None;
    }

    /// How the kept code fits after the program as it stands: the gap left
    /// before it, or how many bytes the program runs into it by. `None`
    /// with nothing kept, or text that doesn't tokenize.
    pub(crate) fn tail_fit(&mut self) -> Option<Result<usize, usize>> {
        let address = usize::from(self.tail.as_ref()?.0);
        let t = self.check().as_ref().ok()?;
        let end = usize::from(t.load_address) + t.prg.len() - 2;
        Some(if end > address {
            Err(end - address)
        } else {
            Ok(address - end)
        })
    }

    /// The PRG the editor makes: the program, and the kept code after it.
    pub(crate) fn program(&mut self) -> Result<Vec<u8>, String> {
        let prg = match self.check() {
            Ok(t) => t.prg.clone(),
            Err(problems) => return Err(format!("Error in {}", problems[0])),
        };
        match &self.tail {
            None => Ok(prg),
            Some((address, code)) => sector64::basic::with_tail(&prg, *address, code)
                .map_err(|over| too_long(over, *address)),
        }
    }

    /// Renumber the program from the boxes' numbers.
    pub(crate) fn renumber_now(&mut self) {
        let number = |s: &str| s.trim().parse::<u16>().ok();
        let (Some(start), Some(step)) = (number(&self.renumber.0), number(&self.renumber.1)) else {
            self.note = "Renumber needs a first line number and a step, such as 10 and 10".into();
            return;
        };
        match renumber_text(&self.text, self.dialect, self.load, start, step) {
            Ok((text, note)) => {
                let before = std::mem::replace(&mut self.text, text);
                self.changed(before);
                self.note = note;
            }
            Err(e) => self.note = format!("Can't renumber: {e}"),
        }
    }

    /// Select the next match after the cursor, going round to the top.
    pub(crate) fn find_next(&mut self) {
        let from = self.cursor.0.max(self.cursor.1);
        match find_next(&self.text, &self.find, from, self.match_case) {
            Some(found) => {
                self.note = if found.0 < from {
                    "Found from the top again".into()
                } else {
                    String::new()
                };
                self.cursor = found;
                self.select = Some(found);
            }
            None if self.find.is_empty() => self.note = "Type what to find first".into(),
            None => self.note = format!("\"{}\" isn't in the program", self.find),
        }
    }

    /// Replace the selected match, if that's what is selected, and go to the
    /// next one.
    pub(crate) fn replace_one(&mut self) {
        let (a, b) = (
            self.cursor.0.min(self.cursor.1),
            self.cursor.0.max(self.cursor.1),
        );
        let selected: String = self.text.chars().skip(a).take(b - a).collect();
        if !self.find.is_empty() && same(&selected, &self.find, self.match_case) {
            let start = char_to_byte(&self.text, a);
            let end = char_to_byte(&self.text, b);
            let before = self.text.clone();
            self.text.replace_range(start..end, &self.replace);
            self.changed(before);
            let end = a + self.replace.chars().count();
            self.cursor = (end, end);
        }
        self.find_next();
    }

    /// Replace every match.
    pub(crate) fn replace_all(&mut self) {
        if self.find.is_empty() {
            self.note = "Type what to find first".into();
            return;
        }
        let (text, count) = replace_all(&self.text, &self.find, &self.replace, self.match_case);
        if count == 0 {
            self.note = format!("\"{}\" isn't in the program", self.find);
            return;
        }
        let before = std::mem::replace(&mut self.text, text);
        self.changed(before);
        self.note = format!("Replaced {count} of \"{}\"", self.find);
    }

    /// Take back the last Renumber, Replace or Replace All.
    pub(crate) fn undo_tool(&mut self) {
        if let Some(before) = self.before.take() {
            self.text = before;
            self.checked = None;
            self.note = "Taken back".into();
        }
    }
}

/// Why the program can't go in front of the kept code.
fn too_long(over: usize, address: u16) -> String {
    let s = if over == 1 { "" } else { "s" };
    format!("the BASIC is {over} byte{s} too long: the code after it has to stay at ${address:04X}")
}

/// `text`'s program renumbered and listed again, and a line saying what was
/// done. Comment lines (`;`), which aren't part of the program, go to the
/// top: a petcat heading among them still says where the program loads.
pub(crate) fn renumber_text(
    text: &str,
    dialect: BasicDialect,
    load: Option<u16>,
    start: u16,
    step: u16,
) -> Result<(String, String), String> {
    let t = tokenize(text, dialect, load).map_err(|p| format!("{} (fix that first)", p[0]))?;
    let r =
        sector64::renumber::renumber(&t.prg, dialect, start, step).map_err(|e| e.to_string())?;
    let listing = sector64::detokenize_basic_as(&r.prg, dialect).ok_or("it isn't BASIC")?;
    let mut out: String = text
        .lines()
        .filter(|l| l.trim_start().starts_with(';'))
        .flat_map(|l| [l, "\n"])
        .collect();
    out.push_str(&listing.text);
    let s = |n: usize| if n == 1 { "" } else { "s" };
    let mut note = format!(
        "Renumbered {} line{}; {} jump{} changed",
        r.lines,
        s(r.lines),
        r.references,
        s(r.references)
    );
    if let Some(u) = r.unresolved.first() {
        note += &format!(". Left alone: {u}");
        if r.unresolved.len() > 1 {
            note += &format!(" (and {} more)", r.unresolved.len() - 1);
        }
    }
    Ok((out, note))
}

/// Whether two pieces of text match, with or without regard to case.
fn same(a: &str, b: &str, match_case: bool) -> bool {
    if match_case {
        a == b
    } else {
        a.to_lowercase() == b.to_lowercase()
    }
}

fn char_to_byte(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(i, _)| i)
}

/// Every match of `needle` in `text`, as character ranges, none overlapping.
fn matches(text: &str, needle: &str, match_case: bool) -> Vec<(usize, usize)> {
    let hay: Vec<char> = text.chars().collect();
    let want: Vec<char> = needle.chars().collect();
    let eq = |a: char, b: char| a == b || (!match_case && a.to_lowercase().eq(b.to_lowercase()));
    let mut out = Vec::new();
    let mut i = 0;
    while !want.is_empty() && i + want.len() <= hay.len() {
        if (0..want.len()).all(|k| eq(hay[i + k], want[k])) {
            out.push((i, i + want.len()));
            i += want.len();
        } else {
            i += 1;
        }
    }
    out
}

/// The first match at or after character `from`, or else the first of all.
pub(crate) fn find_next(
    text: &str,
    needle: &str,
    from: usize,
    match_case: bool,
) -> Option<(usize, usize)> {
    let all = matches(text, needle, match_case);
    let next = all.iter().find(|m| m.0 >= from).or(all.first());
    next.copied()
}

/// `text` with every match of `needle` replaced, and how many there were.
pub(crate) fn replace_all(
    text: &str,
    needle: &str,
    with: &str,
    match_case: bool,
) -> (String, usize) {
    let all = matches(text, needle, match_case);
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for &(a, b) in &all {
        out.extend(&chars[at..a]);
        out.push_str(with);
        at = b;
    }
    out.extend(&chars[at..]);
    (out, all.len())
}

/// The kept code as the settings file holds it: its address and hex bytes.
pub(crate) fn saved_tail(tail: &Option<(u16, Vec<u8>)>) -> Option<(u16, String)> {
    let (address, code) = tail.as_ref()?;
    Some((*address, code.iter().map(|b| format!("{b:02x}")).collect()))
}

pub(crate) fn restored_tail(saved: Option<(u16, String)>) -> Option<(u16, Vec<u8>)> {
    let (address, hex) = saved?;
    let code: Option<Vec<u8>> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok())
        .collect();
    code.filter(|c| !c.is_empty() && hex.len() % 2 == 0)
        .map(|c| (address, c))
}

impl BasicEditor {
    /// The program's name as a disk keeps it.
    pub(crate) fn disk_name(&self) -> String {
        self.name.trim().to_uppercase().chars().take(16).collect()
    }
}

/// Put a BASIC program on `disk`, replacing the program of that name if
/// there is one. Only an unlocked BASIC PRG is replaced, and one with machine
/// code or data after its BASIC only when the new one `keeps_code` after its
/// own. Returns whether it was; on an error the disk is unchanged.
pub(crate) fn put_basic(
    disk: &mut Disk,
    name: &str,
    prg: &[u8],
    keeps_code: bool,
) -> Result<bool, String> {
    let found = disk.find_entry(name).map_err(|e| e.to_string())?;
    let mut new = disk.clone();
    if let Some(e) = &found {
        let refuse = |why: &str| Err(format!("\"{name}\" is on the disk already and {why}"));
        if e.locked {
            return refuse("it's locked");
        }
        let old = disk.read_entry(e).ok();
        let listing = old.as_deref().and_then(sector64::detokenize_basic);
        match listing {
            Some(l) if e.file_type == FileType::Prg && (l.trailing_bytes == 0 || keeps_code) => {}
            Some(_) if e.file_type == FileType::Prg => {
                return refuse("has machine code or data after its BASIC");
            }
            _ => return refuse("isn't a BASIC program"),
        }
        new.scratch(name).map_err(|e| e.to_string())?;
    }
    new.write_file(name, FileType::Prg, prg)
        .map_err(|e| e.to_string())?;
    *disk = new;
    Ok(found.is_some())
}

/// The BASIC dialects, with a button label and a description each.
pub(crate) const BASIC_DIALECTS: [(BasicDialect, &str, &str); 5] = [
    (BasicDialect::V2, "V2", "Commodore BASIC V2 (C64, VIC-20)"),
    (BasicDialect::V35, "3.5", "BASIC 3.5 (C16, Plus/4)"),
    (BasicDialect::V4, "4.0", "BASIC 4.0 (PET)"),
    (BasicDialect::V7, "7.0", "the C128's BASIC 7.0"),
    (BasicDialect::Simons, "SIMONS", "Simons' BASIC (C64)"),
];

/// The numbers the settings file keeps the editor's dialect as: never change
/// one, only add to the end.
const SAVED_DIALECTS: [BasicDialect; 5] = [
    BasicDialect::V2,
    BasicDialect::V7,
    BasicDialect::Simons,
    BasicDialect::V35,
    BasicDialect::V4,
];

pub(crate) fn saved_dialect(d: BasicDialect) -> u8 {
    SAVED_DIALECTS.iter().position(|&s| s == d).unwrap_or(0) as u8
}

pub(crate) fn restored_dialect(n: u8) -> BasicDialect {
    let d = SAVED_DIALECTS.get(usize::from(n));
    d.copied().unwrap_or(BasicDialect::V2)
}

/// Where the BASIC editor's program would go.
pub(crate) struct BasicTarget {
    pub(crate) editable: bool,
    pub(crate) is_archive: bool,
    /// There's a file of that name already.
    pub(crate) exists: bool,
    /// A file is selected in the list.
    pub(crate) selected: bool,
}

/// The BASIC editor's contents: name, dialect, the text, what's wrong with
/// it, and the buttons.
pub(crate) fn basic_editor_ui(
    ui: &mut egui::Ui,
    ed: &mut BasicEditor,
    target: BasicTarget,
    open: &mut bool,
    acts: &mut Vec<Act>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Name");
        let name = ui.add(
            egui::TextEdit::singleline(&mut ed.name)
                .char_limit(16)
                .desired_width(150.0),
        );
        ed.typing = name.has_focus();
        ui.separator();
        for (d, label, tip) in BASIC_DIALECTS {
            if ui
                .selectable_label(ed.dialect == d, label)
                .on_hover_text(tip)
                .clicked()
                && ed.dialect != d
            {
                ed.dialect = d;
                ed.load = None;
                ed.checked = None;
            }
        }
        ui.separator();
        let sources = [
            (
                BasicSource::File,
                "Open Text…",
                "load a program's text from a file",
            ),
            (
                BasicSource::Selected,
                "List Selected",
                "load the program selected in the list",
            ),
        ];
        for (source, label, tip) in sources {
            let sure = ed.confirm == Some(source);
            let label = if sure { "Lose changes?" } else { label };
            let colour = if sure { c64::warn() } else { c64::text() };
            let usable = source == BasicSource::File || target.selected;
            if ui
                .add_enabled(
                    usable,
                    egui::Button::new(egui::RichText::new(label).color(colour)),
                )
                .on_hover_text(tip)
                .on_disabled_hover_text("select a BASIC program in the list first")
                .clicked()
            {
                if ed.modified && !ed.text.trim().is_empty() && !sure {
                    ed.confirm = Some(source);
                } else {
                    ed.confirm = None;
                    acts.push(match source {
                        BasicSource::File => Act::BasicOpen,
                        BasicSource::Selected => Act::BasicFromSelected,
                    });
                }
            }
        }
    });
    basic_tools_ui(ui, ed);
    ui.add_space(2.0);

    // The buttons and messages sit at the bottom; the text gets the rest.
    egui::TopBottomPanel::bottom("basic_bottom")
        .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(0.0, 4.0)))
        .show_inside(ui, |ui| {
            basic_check_ui(ui, ed);
            ui.add_space(4.0);
            let ok = ed.check().is_ok() && !matches!(ed.tail_fit(), Some(Err(_)));
            let named = !ed.disk_name().is_empty();
            ui.horizontal(|ui| {
                let to = if target.is_archive { "Archive" } else { "Disk" };
                let label = if target.exists && named {
                    format!("Replace on {to}")
                } else {
                    format!("Add to {to}")
                };
                let tip = if !target.editable {
                    "open an editable disk or start a new archive first"
                } else if !named {
                    "give the program a name first"
                } else if ed.check().is_ok() {
                    "the program is too long for the code kept after it"
                } else {
                    "the text has problems, listed above"
                };
                if ui
                    .add_enabled(ok && named && target.editable, egui::Button::new(label))
                    .on_hover_text("make it a PRG; Undo takes it back")
                    .on_disabled_hover_text(tip)
                    .clicked()
                {
                    acts.push(Act::BasicAdd);
                }
                if ui
                    .add_enabled(!ed.text.is_empty(), egui::Button::new("Save Text…"))
                    .on_hover_text("save the text to a file")
                    .clicked()
                {
                    acts.push(Act::BasicSaveText);
                }
                if ui.button("Close").clicked() {
                    *open = false;
                }
            });
        });
    egui::ScrollArea::both()
        .id_salt("basic_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let id = egui::Id::new("basic_text");
            // A match to show: select it, with the keyboard in the text so
            // the selection is drawn.
            let show = ed.select.take();
            if let Some((a, b)) = show {
                let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                let range = egui::text::CCursorRange::two(
                    egui::text::CCursor::new(a),
                    egui::text::CCursor::new(b),
                );
                state.cursor.set_char_range(Some(range));
                egui::TextEdit::store_state(ui.ctx(), id, state);
                ui.memory_mut(|m| m.request_focus(id));
            }
            let out = egui::TextEdit::multiline(&mut ed.text)
                .id(id)
                .font(egui::TextStyle::Monospace)
                .hint_text("10 PRINT \"{CLR}HELLO\"\n20 GOTO 10")
                .desired_width(f32::INFINITY)
                .min_size(ui.available_size())
                .lock_focus(true)
                .show(ui);
            if let Some((a, _)) = show {
                let at = out.galley.pos_from_ccursor(egui::text::CCursor::new(a));
                let at = at.translate(out.galley_pos.to_vec2()).expand(40.0);
                ui.scroll_to_rect(at, None);
            }
            if let Some(range) = out.state.cursor.char_range() {
                ed.cursor = (range.secondary.index, range.primary.index);
            }
            ed.typing |= out.response.has_focus();
            if out.response.changed() {
                ed.modified = true;
                ed.confirm = None;
                ed.checked = None;
                ed.before = None;
                ed.note.clear();
            }
        });
}

/// The editor's tools: Renumber, and Find and Replace.
fn basic_tools_ui(ui: &mut egui::Ui, ed: &mut BasicEditor) {
    let has_text = !ed.text.trim().is_empty();
    ui.horizontal_wrapped(|ui| {
        let number = |ui: &mut egui::Ui, text: &mut String, tip: &str| {
            let r = ui
                .add(
                    egui::TextEdit::singleline(text)
                        .char_limit(5)
                        .desired_width(48.0),
                )
                .on_hover_text(tip);
            r.has_focus()
        };
        ui.label("Renumber from");
        ed.typing |= number(ui, &mut ed.renumber.0, "the first line's new number");
        ui.label("step");
        ed.typing |= number(ui, &mut ed.renumber.1, "how far apart the line numbers are");
        if ui
            .add_enabled(has_text, egui::Button::new("Renumber"))
            .on_hover_text(
                "give the lines new numbers, and change the GOTOs, GOSUBs and the rest to match",
            )
            .clicked()
        {
            ed.renumber_now();
        }
    });
    // A row of its own, so "Find" stays beside its box in a narrow window.
    ui.horizontal_wrapped(|ui| {
        ui.label("Find");
        let find = ui.add(
            egui::TextEdit::singleline(&mut ed.find)
                .id(egui::Id::new("basic_find"))
                .desired_width(110.0),
        );
        if std::mem::take(&mut ed.focus_find) {
            find.request_focus();
        }
        let enter =
            |r: &egui::Response| r.lost_focus() && r.ctx.input(|i| i.key_pressed(egui::Key::Enter));
        let mut next = enter(&find);
        ui.label("Replace");
        let replace = ui.add(egui::TextEdit::singleline(&mut ed.replace).desired_width(110.0));
        ed.typing |= find.has_focus() || replace.has_focus();
        next |= ui
            .add_enabled(has_text, egui::Button::new("Next"))
            .on_hover_text(format!("select the next match ({})", key_name("F3")))
            .clicked();
        if next {
            ed.find_next();
        }
        if ui
            .add_enabled(has_text, egui::Button::new("Replace"))
            .on_hover_text("replace the selected match and go to the next")
            .clicked()
            || enter(&replace)
        {
            ed.replace_one();
        }
        if ui
            .add_enabled(has_text, egui::Button::new("All"))
            .on_hover_text("replace every match")
            .clicked()
        {
            ed.replace_all();
        }
        ui.checkbox(&mut ed.match_case, "Match case")
            .on_hover_text("off: a matches A");
    });
    if !ed.note.is_empty() || ed.before.is_some() {
        ui.horizontal_wrapped(|ui| {
            if ed.before.is_some()
                && ui
                    .button("Undo")
                    .on_hover_text("put the text back as it was before that")
                    .clicked()
            {
                ed.undo_tool();
            }
            ui.add(egui::Label::new(egui::RichText::new(&ed.note).color(c64::text_dim())).wrap());
        });
    }
}

/// The line under the BASIC editor's text: what it makes, or what's wrong.
pub(crate) fn basic_check_ui(ui: &mut egui::Ui, ed: &mut BasicEditor) {
    if ed.text.trim().is_empty() {
        ui.label(
            egui::RichText::new("Type or paste a program, one numbered line per line.")
                .color(c64::text_dim()),
        );
        return;
    }
    const SHOWN: usize = 4;
    let fit = ed.tail_fit();
    let kept = ed
        .tail
        .as_ref()
        .map(|(address, code)| (*address, code.len()));
    let mut drop_code = false;
    let (problems, colour) = match ed.check() {
        Ok(t) => {
            let s = if t.lines == 1 { "" } else { "s" };
            let made = format!(
                "{} line{s}, {} bytes, loads at ${:04X}",
                t.lines,
                t.prg.len(),
                t.load_address
            );
            ui.label(egui::RichText::new(made).color(c64::ok()));
            if let Some((address, len)) = kept {
                ui.horizontal_wrapped(|ui| {
                    match fit {
                        Some(Err(over)) => {
                            let why = format!("Too long: {}", too_long(over, address));
                            ui.label(egui::RichText::new(why).color(c64::warn()));
                        }
                        _ => {
                            let s = if len == 1 { "" } else { "s" };
                            let kept = format!(
                                "then the {len} byte{s} of code or data that followed it, still at ${address:04X}"
                            );
                            ui.label(egui::RichText::new(kept).color(c64::ok()));
                        }
                    }
                    drop_code = ui
                        .small_button("Leave It Out")
                        .on_hover_text("make the BASIC program alone, without what followed it")
                        .clicked();
                });
            }
            (&t.warnings, c64::orphan())
        }
        Err(p) => (p, c64::warn()),
    };
    for p in problems.iter().take(SHOWN) {
        ui.add(egui::Label::new(egui::RichText::new(p.to_string()).color(colour)).wrap());
    }
    if problems.len() > SHOWN {
        let more = format!("and {} more", problems.len() - SHOWN);
        ui.label(egui::RichText::new(more).color(colour));
    }
    if drop_code {
        ed.tail = None;
        ed.modified = true;
    }
}
