//! Tabs (APP-25): several disks and archives open in each pane.
//!
//! `App::pane` and `App::back` are the two tabs that show (the focused side
//! and the other), so everything else works on them as it did before there
//! were tabs. A side's other tabs wait in its [`Tabs`], and changing tab
//! swaps one of them with the showing one.
//!
//! Opening or making something never replaces what's open: it goes in an
//! empty tab, or a new one.

use crate::*;

/// The tabs of one side that aren't showing, and the showing one's place.
#[derive(Default)]
pub(crate) struct Tabs {
    /// The others, left to right, without the showing one.
    pub(crate) others: Vec<Pane>,
    /// Where the showing tab comes among them.
    pub(crate) at: usize,
}

impl Tabs {
    pub(crate) fn count(&self) -> usize {
        self.others.len() + 1
    }

    /// The tab at `i`, left to right; `showing` is the side's showing pane.
    fn get<'a>(&'a self, i: usize, showing: &'a Pane) -> Option<&'a Pane> {
        match i.cmp(&self.at) {
            std::cmp::Ordering::Equal => Some(showing),
            std::cmp::Ordering::Less => self.others.get(i),
            std::cmp::Ordering::Greater => self.others.get(i - 1),
        }
    }
}

/// Files waiting to be opened, one after another, each in a tab of its own.
#[derive(Default)]
pub(crate) struct OpenQueue {
    pub(crate) paths: std::collections::VecDeque<PathBuf>,
    /// How many files this batch began with, and how many have opened.
    total: usize,
    opened: usize,
    failed: Vec<String>,
}

/// The most files opened at once: a whole collection dropped by mistake
/// would fill the memory.
pub(crate) const OPEN_MAX: usize = 40;

/// A pane in the order [`App::unsaved_slots`] saves them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    /// The focused side's showing tab.
    Here,
    /// Another tab of the focused side.
    Tab(usize),
    /// The other side's showing tab.
    Back,
    /// Another tab of the other side.
    BackTab(usize),
}

/// What a click on a tab strip asks for.
enum TabClick {
    Show(usize),
    Close(usize),
}

/// The most letters of a name a tab shows.
const LABEL_CHARS: usize = 20;

impl Pane {
    /// The name on this pane's tab: the file's (or the ZIP member's), or
    /// what a new disk is called.
    pub(crate) fn tab_label(&self) -> String {
        if let Some(m) = &self.member {
            return m.rsplit(['/', '\\']).next().unwrap_or(m).to_string();
        }
        if let Some(p) = &self.opened_path {
            return Path::new(p)
                .file_name()
                .map_or_else(|| p.clone(), |n| n.to_string_lossy().into_owned());
        }
        if let Some(ed) = &self.disk {
            let name = ed.disk.header().map(|h| h.name).unwrap_or_default();
            return match name.trim() {
                "" => "new disk".into(),
                name => format!("new disk {name}"),
            };
        }
        if self.archive.is_some() {
            return "new archive".into();
        }
        "empty".into()
    }

    /// Whether this pane's file is the one at `path`, whatever each is
    /// called: relative, or through a link.
    pub(crate) fn is_of(&self, path: &Path) -> bool {
        let Some(mine) = self.opened_path.as_deref().map(Path::new) else {
            return false;
        };
        mine == path
            || match (mine.canonicalize(), path.canonicalize()) {
                (Ok(a), Ok(b)) => a == b,
                _ => false,
            }
    }

    /// Whether this pane holds just what `opened` is, unchanged.
    fn holds(&self, opened: &Opened) -> bool {
        let same = |nodes: &[Node]| {
            self.nodes.len() == nodes.len()
                && self
                    .nodes
                    .iter()
                    .zip(nodes)
                    .all(|(a, b)| a.name == b.name && a.data == b.data)
        };
        match opened {
            Opened::Disk(d) => {
                !self.is_dirty()
                    && self
                        .disk
                        .as_ref()
                        .is_some_and(|ed| ed.disk.as_bytes() == d.as_bytes())
            }
            Opened::ReadOnlyDisk(_, _, d) => self
                .ro_disk
                .as_ref()
                .is_some_and(|open| open.as_bytes() == d.as_bytes()),
            Opened::ZipList(_, nodes) => self.zip_listing && same(nodes),
            Opened::List(_, nodes) => !self.editable() && !self.read_only_disk && same(nodes),
        }
    }
}

impl App {
    /// Every open pane: the ones showing and every other tab.
    pub(crate) fn panes(&self) -> impl Iterator<Item = &Pane> {
        [&self.pane, &self.back]
            .into_iter()
            .chain(&self.tabs.others)
            .chain(&self.back_tabs.others)
    }

    pub(crate) fn panes_mut(&mut self) -> impl Iterator<Item = &mut Pane> {
        [&mut self.pane, &mut self.back]
            .into_iter()
            .chain(&mut self.tabs.others)
            .chain(&mut self.back_tabs.others)
    }

    pub(crate) fn any_unsaved(&self) -> bool {
        self.panes().any(Pane::is_dirty)
    }

    /// The other side takes the focused one's place, tabs and all.
    pub(crate) fn swap_sides(&mut self) {
        std::mem::swap(&mut self.pane, &mut self.back);
        std::mem::swap(&mut self.tabs, &mut self.back_tabs);
    }

    /// The panes with unsaved changes, in the order Save first takes them.
    pub(crate) fn unsaved_slots(&self) -> Vec<Slot> {
        let others = |tabs: &Tabs, slot: fn(usize) -> Slot| -> Vec<Slot> {
            (0..tabs.others.len())
                .filter(|&i| tabs.others[i].is_dirty())
                .map(slot)
                .collect()
        };
        let mut v = Vec::new();
        v.extend(self.pane.is_dirty().then_some(Slot::Here));
        v.extend(others(&self.tabs, Slot::Tab));
        v.extend(self.back.is_dirty().then_some(Slot::Back));
        v.extend(others(&self.back_tabs, Slot::BackTab));
        v
    }

    pub(crate) fn slot(&mut self, slot: Slot) -> Option<&mut Pane> {
        match slot {
            Slot::Here => Some(&mut self.pane),
            Slot::Tab(i) => self.tabs.others.get_mut(i),
            Slot::Back => Some(&mut self.back),
            Slot::BackTab(i) => self.back_tabs.others.get_mut(i),
        }
    }

    pub(crate) fn slot_ref(&self, slot: Slot) -> Option<&Pane> {
        match slot {
            Slot::Here => Some(&self.pane),
            Slot::Tab(i) => self.tabs.others.get(i),
            Slot::Back => Some(&self.back),
            Slot::BackTab(i) => self.back_tabs.others.get(i),
        }
    }

    /// How the unsaved-changes question names what `slots` would lose. With
    /// one tab a side "this pane's disk" says it; with more, their names do.
    pub(crate) fn unsaved_names(&mut self, slots: &[Slot]) -> Vec<String> {
        let tabbed = self.tabs.count() > 1 || self.back_tabs.count() > 1;
        let dual = self.dual;
        slots
            .iter()
            .filter_map(|&s| {
                let pane = self.slot(s)?;
                Some(if tabbed {
                    format!("\"{}\"", pane.tab_label())
                } else {
                    pane.unsaved_name(s == Slot::Here, dual).to_string()
                })
            })
            .collect()
    }

    /// What the windows and dialogs show belongs to the pane that was
    /// showing, so it goes when another takes its place.
    fn leave_pane(&mut self) {
        self.pane.renaming = None;
        self.pane.drop_previews();
        self.windows.set(Win::Validation, false);
        self.validation.clear();
        self.health = None;
        self.compare_bytes = None;
        self.name_edit = None;
        self.file_props = None;
        self.show_disk_name = false;
        self.drop_questions();
    }

    /// Withdraw the questions about the showing pane's disk (close it, write
    /// it to the drive): a yes mustn't mean the next one.
    fn drop_questions(&mut self) {
        if matches!(self.confirm, Some(Confirm::CloseTab)) {
            self.confirm = None;
        }
        if matches!(self.drive.pending, Some(drive_ui::Pending::Write(_))) {
            self.drive.pending = None;
        }
    }

    /// Dual Panes: the other pane gets the focus.
    pub(crate) fn focus_other(&mut self) {
        self.drop_questions();
        self.swap_sides();
        self.back.renaming = None;
        self.focus_right = !self.focus_right;
        self.windows.set(Win::Validation, false);
    }

    /// Whether the Sector Editor has bytes that aren't written yet, which
    /// another disk showing would lose; it says so if it has.
    pub(crate) fn block_edits_wait(&mut self) -> bool {
        let wait = self.windows.is_open(Win::Sector) && self.sector.modified();
        if wait {
            self.status = "Write or revert the Sector Editor's changes first".into();
        }
        wait
    }

    /// Show the focused side's tab at `i`, left to right.
    pub(crate) fn show_tab(&mut self, i: usize) {
        if i == self.tabs.at || i >= self.tabs.count() {
            return;
        }
        self.leave_pane();
        // Taken out of the row and the showing one put back in its place.
        let from = if i < self.tabs.at { i } else { i - 1 };
        let next = self.tabs.others.remove(from);
        let left = std::mem::replace(&mut self.pane, next);
        let back_to = if i < self.tabs.at {
            self.tabs.at - 1
        } else {
            self.tabs.at
        };
        self.tabs.others.insert(back_to, left);
        self.tabs.at = i;
    }

    /// The next tab to the right, or the left, going round at the ends.
    pub(crate) fn step_tab(&mut self, right: bool) {
        let n = self.tabs.count();
        let step = if right { 1 } else { n - 1 };
        self.show_tab((self.tabs.at + step) % n);
    }

    /// Show an empty tab: this one if it is, another that is, or a new one
    /// after the rest.
    pub(crate) fn empty_tab(&mut self) {
        if self.pane.nothing_open() {
            return;
        }
        let empty = (0..self.tabs.count())
            .find(|&i| self.tabs.get(i, &self.pane).is_some_and(Pane::nothing_open));
        if let Some(i) = empty {
            self.show_tab(i);
            return;
        }
        self.leave_pane();
        self.last_tab += 1;
        let fresh = Pane {
            id: self.last_tab,
            ..Default::default()
        };
        let left = std::mem::replace(&mut self.pane, fresh);
        self.tabs.others.insert(self.tabs.at, left);
        self.tabs.at = self.tabs.others.len();
    }

    /// Close the focused side's tab at `i`, asking first if it has unsaved
    /// changes.
    pub(crate) fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.count() {
            return;
        }
        let dirty = self.tabs.get(i, &self.pane).is_some_and(Pane::is_dirty);
        if dirty {
            // The question is about the disk that's showing.
            self.show_tab(i);
            self.confirm = Some(Confirm::CloseTab);
        } else if i == self.tabs.at {
            self.drop_tab();
        } else {
            let from = if i < self.tabs.at { i } else { i - 1 };
            let gone = self.tabs.others.remove(from);
            if i < self.tabs.at {
                self.tabs.at -= 1;
            }
            self.closed(&gone);
        }
    }

    /// Close the showing tab, whatever it holds. The one to its right shows
    /// next, or the one to its left; the last tab leaves an empty one.
    pub(crate) fn drop_tab(&mut self) {
        self.leave_pane();
        let next = if self.tabs.others.is_empty() {
            self.last_tab += 1;
            Pane {
                id: self.last_tab,
                ..Default::default()
            }
        } else {
            let from = self.tabs.at.min(self.tabs.others.len() - 1);
            self.tabs.at = from;
            self.tabs.others.remove(from)
        };
        let gone = std::mem::replace(&mut self.pane, next);
        self.closed(&gone);
    }

    fn closed(&mut self, gone: &Pane) {
        if !gone.nothing_open() {
            self.status = format!("Closed {}", gone.tab_label());
        }
    }

    /// The tab that `path` (or `member` of that ZIP) is open in, left to
    /// right, and whether it's on the other side.
    fn tab_with(&self, path: &Path, member: Option<&str>) -> Option<(bool, usize)> {
        let sides = [
            (false, &self.tabs, &self.pane),
            (true, &self.back_tabs, &self.back),
        ];
        sides.into_iter().find_map(|(other, tabs, showing)| {
            let i = (0..tabs.count()).find(|&i| {
                tabs.get(i, showing)
                    .is_some_and(|p| p.is_of(path) && p.member.as_deref() == member)
            })?;
            Some((other, i))
        })
    }

    /// Take the other side's tab at `i` away from it.
    fn take_from_other(&mut self, i: usize) -> Pane {
        let tabs = &mut self.back_tabs;
        if i != tabs.at {
            let from = if i < tabs.at { i } else { i - 1 };
            if i < tabs.at {
                tabs.at -= 1;
            }
            return tabs.others.remove(from);
        }
        let next = if tabs.others.is_empty() {
            self.last_tab += 1;
            Pane {
                id: self.last_tab,
                ..Default::default()
            }
        } else {
            tabs.at = tabs.at.min(tabs.others.len() - 1);
            tabs.others.remove(tabs.at)
        };
        std::mem::replace(&mut self.back, next)
    }

    /// Whether `path` is open in a tab other than the showing one; it says
    /// so if it is. Saving over it would leave that tab with what the file
    /// used to be, to be saved over this one later.
    pub(crate) fn open_elsewhere(&mut self, path: &Path) -> bool {
        let there = self.panes().skip(1).any(|p| p.is_of(path));
        if there {
            self.status =
                format!(
                "Not saved: {} is open in another tab. Close it there first, or use another name",
                path.file_name().unwrap_or(path.as_os_str()).to_string_lossy()
            );
        }
        there
    }

    /// Make ready for `opened`: show the tab it belongs in. Returns false
    /// when it's open there already, as it is or with unsaved changes, and
    /// has only to be shown. An open file that has changed since is read
    /// into its own tab again.
    pub(crate) fn tab_for(&mut self, path: &Path, member: Option<&str>, opened: &Opened) -> bool {
        match self.tab_with(path, member) {
            None => {
                self.empty_tab();
                return true;
            }
            Some((false, i)) => self.show_tab(i),
            Some((true, i)) if self.dual => {
                self.focus_other();
                self.show_tab(i);
            }
            // The other pane is hidden: its tab moves to this one.
            Some((true, i)) => {
                let found = self.take_from_other(i);
                self.empty_tab();
                self.pane = found;
            }
        }
        let name = self.pane.tab_label();
        if self.pane.is_dirty() {
            self.status = format!("{name} is open already, with unsaved changes");
            return false;
        }
        if self.pane.holds(opened) {
            self.status = format!("{name} is open already");
            return false;
        }
        true
    }

    /// Open these files (or folders, as new disks), each in a tab, one
    /// after another. Any still waiting from before go on.
    pub(crate) fn open_files(&mut self, paths: Vec<PathBuf>) {
        if self.block_edits_wait() {
            return;
        }
        let q = &mut self.opening;
        if q.paths.is_empty() && self.loading.is_none() {
            *q = OpenQueue::default();
        } else if q.total == 0 {
            // One that's loading by itself becomes the batch's first.
            q.total = 1;
        }
        let room = OPEN_MAX.saturating_sub(q.paths.len());
        let extra = paths.len().saturating_sub(room);
        q.total += paths.len();
        q.paths.extend(paths.into_iter().take(room));
        if extra > 0 {
            q.failed.push(format!(
                "{extra} more left out (at most {OPEN_MAX} at once)"
            ));
        }
        if self.loading.is_none() {
            self.open_next();
        }
    }

    /// Open the files another copy has handed over, and bring this window
    /// forward, as far as the desktop lets a program do that itself: on
    /// Wayland it can only ask for attention.
    pub(crate) fn take_handed_over(&mut self, ctx: &egui::Context) {
        self.handed_over.extend(self.one_copy.take());
        if self.handed_over.is_empty() || self.block_edits_wait() {
            return;
        }
        let files = std::mem::take(&mut self.handed_over);
        self.open_files(files);
        use egui::{UserAttentionType, ViewportCommand};
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        if ctx.input(|i| i.viewport().focused != Some(true)) {
            let ask = UserAttentionType::Informational;
            ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(ask));
        }
    }

    /// Start on the next file waiting; with none left, say how a batch went.
    pub(crate) fn open_next(&mut self) {
        while let Some(p) = self.opening.paths.pop_front() {
            self.start_open(p, None);
            if self.loading.is_some() {
                return;
            }
            // A folder is made into a disk at once.
            self.count_opened();
        }
        let q = std::mem::take(&mut self.opening);
        if q.total > 1 {
            self.status = if q.failed.is_empty() {
                format!("Opened {} files", q.opened)
            } else {
                let why = q.failed.join("; ");
                format!("Error: opened {} of {} files: {why}", q.opened, q.total)
            };
        }
    }

    /// Note how the file just opened went, for the batch's report.
    pub(crate) fn count_opened(&mut self) {
        let s = &self.status;
        match s.strip_prefix("Error: ") {
            Some(e) => self.opening.failed.push(e.to_string()),
            None if s.starts_with("Cannot ") => self.opening.failed.push(s.clone()),
            None => self.opening.opened += 1,
        }
    }

    /// The other side's strip, above its pane.
    pub(crate) fn back_tab_strip(&self, ui: &mut egui::Ui, side: &str, acts: &mut Vec<Act>) {
        strip(ui, &self.back_tabs, &self.back, side, acts);
    }

    /// The focused side's strip, above its pane.
    pub(crate) fn tab_strip(&self, ui: &mut egui::Ui, side: &str, acts: &mut Vec<Act>) {
        strip(ui, &self.tabs, &self.pane, side, acts);
    }
}

/// One side's tabs in a row, wrapping onto more when they don't fit. With
/// only one there's no strip.
fn strip(ui: &mut egui::Ui, tabs: &Tabs, showing: &Pane, side: &str, acts: &mut Vec<Act>) {
    if tabs.count() < 2 {
        return;
    }
    let mut clicked = None;
    // Three rows, then it scrolls, so the listing always has room.
    let row = ui.text_style_height(&egui::TextStyle::Button) + 14.0;
    egui::ScrollArea::vertical()
        .id_salt(("tabs", side))
        .max_height(3.0 * row)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for i in 0..tabs.count() {
                    let Some(pane) = tabs.get(i, showing) else {
                        continue;
                    };
                    if let Some(c) = tab_ui(ui, pane, i, i == tabs.at) {
                        clicked = Some(c);
                    }
                }
            });
        });
    ui.add_space(2.0);
    match clicked {
        Some(TabClick::Show(i)) => acts.push(Act::ShowTab(i)),
        Some(TabClick::Close(i)) => acts.push(Act::CloseTab(i)),
        None => {}
    }
}

/// One tab: its name, a dot when it has unsaved changes, and a cross that
/// closes it. A middle click closes it too.
fn tab_ui(ui: &mut egui::Ui, pane: &Pane, i: usize, on: bool) -> Option<TabClick> {
    let label = pane.tab_label();
    let mut shown: String = label.chars().take(LABEL_CHARS).collect();
    if shown.len() < label.len() {
        shown.push('…');
    }
    if pane.is_dirty() {
        shown.insert_str(0, "• ");
    }
    let font = egui::TextStyle::Button.resolve(ui.style());
    let color = if on { c64::bright() } else { c64::text() };
    let galley = ui.fonts(|f| f.layout_no_wrap(shown, font, color));
    let (pad, cross) = (egui::vec2(8.0, 4.0), 16.0);
    let size = egui::vec2(
        galley.size().x + pad.x * 2.0 + cross,
        galley.size().y.max(cross) + pad.y * 2.0,
    );
    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
    let close_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - pad.x * 0.5 - cross * 0.5, rect.center().y),
        egui::vec2(cross, cross),
    );
    let close = ui.interact(close_rect, r.id.with("close"), egui::Sense::click());
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, &label)
    });
    let p = ui.painter();
    let fill = if on {
        c64::bg()
    } else if r.hovered() {
        c64::stripe()
    } else {
        c64::well()
    };
    p.rect(
        rect,
        0.0,
        fill,
        egui::Stroke::new(1.0, if on { c64::accent() } else { c64::well() }),
    );
    let at = egui::pos2(rect.left() + pad.x, rect.center().y - galley.size().y / 2.0);
    p.galley(at, galley, color);
    let ink = if close.hovered() {
        c64::warn()
    } else {
        c64::text_dim()
    };
    let c = close_rect.shrink(4.5);
    let pen = egui::Stroke::new(1.5, ink);
    p.line_segment([c.left_top(), c.right_bottom()], pen);
    p.line_segment([c.right_top(), c.left_bottom()], pen);
    let closing = close
        .on_hover_text(format!("close this tab ({})", key_name("Ctrl+W")))
        .clicked();
    let hover = match (&pane.opened_path, &pane.member) {
        (Some(p), Some(m)) => format!("{m} in {p}"),
        (Some(p), None) => p.clone(),
        _ => label,
    };
    let r = r.on_hover_text(hover);
    if closing || r.middle_clicked() {
        Some(TabClick::Close(i))
    } else if r.clicked() {
        Some(TabClick::Show(i))
    } else {
        None
    }
}
