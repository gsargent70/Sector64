//! The windows and dialogs that float over the listing, one method each.
//! `frame_ui` calls them every frame, in the order they're stacked; each
//! draws nothing while its window is closed.

use crate::*;

/// The windows that float over the listing and close with Esc. A new one
/// goes in `ESC_ORDER` and in the matches below; the Esc key, `is_open`
/// and `close_window` then follow from them. (The New Disk and Disk Name
/// dialogs take Esc for themselves, so they aren't here.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Win {
    Help,
    Settings,
    Updates,
    Drive,
    Hex,
    Sector,
    Map,
    Compare,
    Validation,
    Health,
    Identify,
    Export,
    Collection,
    Gallery,
    Undelete,
    Basic,
    Find,
    Ultimate,
}

impl Win {
    /// Front first: each Esc press closes the first of these that's open.
    pub(crate) const ESC_ORDER: [Win; 18] = [
        Win::Help,
        Win::Settings,
        Win::Updates,
        Win::Drive,
        Win::Hex,
        Win::Sector,
        Win::Map,
        Win::Compare,
        Win::Validation,
        Win::Health,
        Win::Identify,
        Win::Export,
        Win::Collection,
        Win::Ultimate,
        Win::Gallery,
        Win::Undelete,
        Win::Basic,
        Win::Find,
    ];

    fn bit(self) -> u32 {
        1 << self as u16
    }
}

/// Which of the windows that are simply open or closed are open. (Health,
/// Identify, Export, Collection, Send to Ultimate, Real Drive and Updates keep their own state; `App::is_open` asks them.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Windows(u32);

impl Windows {
    pub(crate) fn is_open(self, w: Win) -> bool {
        self.0 & w.bit() != 0
    }

    pub(crate) fn set(&mut self, w: Win, open: bool) {
        if open {
            self.0 |= w.bit();
        } else {
            self.0 &= !w.bit();
        }
    }
}

impl App {
    /// Whether `w` is open, wherever its state is kept.
    pub(crate) fn is_open(&self, w: Win) -> bool {
        match w {
            Win::Updates => self.updates.show,
            Win::Drive => self.drive.show,
            Win::Health => self.health.is_some(),
            Win::Identify => self.identify.is_some(),
            Win::Export => self.export.show,
            Win::Collection => self.collection.show,
            Win::Ultimate => self.ultimate.show,
            Win::Help
            | Win::Settings
            | Win::Hex
            | Win::Sector
            | Win::Map
            | Win::Compare
            | Win::Validation
            | Win::Gallery
            | Win::Undelete
            | Win::Basic
            | Win::Find => self.windows.is_open(w),
        }
    }

    /// Close `w` as Esc does.
    pub(crate) fn close_window(&mut self, w: Win) {
        match w {
            Win::Updates => self.updates.show = false,
            Win::Drive => {
                self.drive.show = false;
                self.drive.pending = None;
            }
            Win::Health => self.health = None,
            Win::Identify => self.identify = None,
            Win::Export => self.export.show = false,
            Win::Collection => self.collection.show = false,
            Win::Ultimate => self.ultimate.show = false,
            Win::Gallery => {
                self.windows.set(w, false);
                self.gallery = None;
            }
            // With the cursor in its text, Esc leaves the text and closes
            // nothing.
            Win::Basic => self.windows.set(w, self.basic.typing),
            Win::Help
            | Win::Settings
            | Win::Hex
            | Win::Sector
            | Win::Map
            | Win::Compare
            | Win::Validation
            | Win::Undelete
            | Win::Find => self.windows.set(w, false),
        }
    }

    /// Esc closes the window in front, one per press (`Win::ESC_ORDER`);
    /// with none open, it closes Find, which may be open but hidden. Returns
    /// whether there was one.
    pub(crate) fn esc_closes_front_window(&mut self) -> bool {
        let front = Win::ESC_ORDER.into_iter().find(|&w| self.is_open(w));
        let found = front.is_some() || self.windows.is_open(Win::Find);
        self.close_window(front.unwrap_or(Win::Find));
        found
    }

    /// New Disk dialog. It takes Esc and Enter for itself, so nothing
    /// behind it closes or extracts while it's open.
    pub(crate) fn new_disk_window(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if self.show_new_disk {
            let (cancel, enter) = ctx.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                )
            });
            let mut create = enter;
            let mut close = cancel;
            // Put the cursor in the name field when the dialog opens.
            let was_open = egui::Id::new("new_disk_was_open");
            let first = !ctx.data_mut(|d| d.get_temp(was_open).unwrap_or(false));
            ctx.data_mut(|d| d.insert_temp(was_open, true));
            egui::Window::new(
                egui::RichText::new("NEW DISK IMAGE")
                    .color(c64::accent())
                    .strong(),
            )
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                let form = (&mut self.new_name, &mut self.new_id, &mut self.new_fmt);
                new_disk_ui(ui, form, first, &mut create, &mut close)
            });
            if create {
                acts.push(Act::Create);
                close = true;
            }
            if close {
                self.show_new_disk = false;
                ctx.data_mut(|d| d.remove::<bool>(was_open));
            }
        }
    }

    /// Disk Name dialog: like New Disk, it takes Esc and Enter for itself.
    pub(crate) fn disk_name_window(
        &mut self,
        ctx: &egui::Context,
        acts: &mut Vec<Act>,
        is_disk: bool,
    ) {
        if self.show_disk_name {
            let (cancel, enter) = ctx.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                )
            });
            let mut ok = enter;
            let mut close = cancel;
            let was_open = egui::Id::new("disk_name_was_open");
            let first = !ctx.data_mut(|d| d.get_temp(was_open).unwrap_or(false));
            ctx.data_mut(|d| d.insert_temp(was_open, true));
            egui::Window::new(
                egui::RichText::new("DISK NAME")
                    .color(c64::accent())
                    .strong(),
            )
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                disk_name_ui(
                    ui,
                    (&mut self.disk_name, &mut self.disk_id),
                    first,
                    &mut ok,
                    &mut close,
                )
            });
            if ok {
                acts.push(Act::SetHeader);
                close = true;
            }
            if close || !is_disk {
                self.show_disk_name = false;
                ctx.data_mut(|d| d.remove::<bool>(was_open));
            }
        }
    }

    /// Type and Address dialog: Enter is OK and Esc is Cancel.
    pub(crate) fn file_props_window(
        &mut self,
        ctx: &egui::Context,
        acts: &mut Vec<Act>,
        editable: bool,
    ) {
        if let Some(p) = &mut self.file_props {
            let (cancel, enter) = ctx.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                )
            });
            let mut ok = enter && p.new_address().is_ok();
            let mut close = cancel || !editable;
            egui::Window::new(
                egui::RichText::new("TYPE AND ADDRESS")
                    .color(c64::accent())
                    .strong(),
            )
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| file_props_ui(ui, p, &mut ok, &mut close));
            if ok {
                acts.push(Act::SetFileProps);
            } else if close {
                self.file_props = None;
            }
        }
    }

    /// Name Characters dialog. It takes the keyboard while it's open:
    /// typing, arrows, Backspace and Delete edit the name (so Delete
    /// doesn't scratch the file), Enter is OK and Esc is Cancel.
    pub(crate) fn name_chars_window(
        &mut self,
        ctx: &egui::Context,
        acts: &mut Vec<Act>,
        is_disk: bool,
    ) {
        if let Some(ed) = &mut self.name_edit {
            let mut ok = false;
            let mut close = !is_disk;
            ctx.input_mut(|i| {
                i.events.retain(|e| match e {
                    egui::Event::Text(t) => {
                        t.chars()
                            .filter_map(typed_name_byte)
                            .for_each(|b| ed.put(b));
                        false
                    }
                    egui::Event::Key { key, pressed, .. } => {
                        use egui::Key::*;
                        let key = *key;
                        if !matches!(
                            key,
                            Backspace | Delete | ArrowLeft | ArrowRight | Enter | Escape
                        ) {
                            return true;
                        }
                        // Each key acts once, on the press; the release is
                        // taken too, so nothing else sees either.
                        if *pressed {
                            match key {
                                Backspace => ed.backspace(),
                                Delete => ed.delete(),
                                ArrowLeft => ed.move_cursor(false),
                                ArrowRight => ed.move_cursor(true),
                                Enter => ok = true,
                                _ => close = true,
                            }
                        }
                        false
                    }
                    _ => true,
                })
            });
            egui::Window::new(
                egui::RichText::new("NAME CHARACTERS")
                    .color(c64::accent())
                    .strong(),
            )
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| name_chars_ui(ui, ed, &mut ok, &mut close));
            if ok {
                acts.push(Act::SetNameRaw);
            }
            if close && !ok {
                self.name_edit = None;
            }
        }
    }

    /// Undelete window: the scratched files the directory remembers.
    pub(crate) fn undelete_window(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if self.windows.is_open(Win::Undelete) {
            let found = self
                .pane
                .disk
                .as_ref()
                .and_then(|e| e.disk.scratched().ok());
            let mut close = found.is_none();
            if let Some(found) = found {
                let screen = ctx.screen_rect();
                egui::Window::new(
                    egui::RichText::new("UNDELETE")
                        .color(c64::accent())
                        .strong(),
                )
                .collapsible(false)
                .resizable(false)
                .max_height(screen.height() - 60.0)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    undelete_ui(ui, &found, &mut self.undelete_type, acts, &mut close)
                });
            }
            if close {
                self.windows.set(Win::Undelete, false);
            }
        }
    }

    /// Validation window: what the check found, and the fixes it offers.
    pub(crate) fn validation_window(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if self.windows.is_open(Win::Validation) {
            let screen = ctx.screen_rect();
            let mut close = false;
            egui::Window::new(
                egui::RichText::new("DISK VALIDATION")
                    .color(c64::accent())
                    .strong(),
            )
            .collapsible(false)
            .resizable(false)
            .max_height(screen.height() - 60.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_max_width(640.0_f32.min(screen.width() - 60.0));
                validation_ui(
                    ui,
                    &self.validation,
                    self.validation_bad,
                    &mut self.repair,
                    &mut close,
                    acts,
                );
            });
            if close {
                self.windows.set(Win::Validation, false);
            }
        }
    }

    /// Disk Health window: the report on the disk that was open when it
    /// was asked for.
    pub(crate) fn health_window(&mut self, ctx: &egui::Context) {
        if let Some(report) = &self.health {
            let screen = ctx.screen_rect();
            let mut close = false;
            egui::Window::new(
                egui::RichText::new("DISK HEALTH")
                    .color(c64::accent())
                    .strong(),
            )
            .collapsible(false)
            .resizable(false)
            .max_height(screen.height() - 60.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_max_width(680.0_f32.min(screen.width() - 60.0));
                health_ui(ui, report, &mut close);
            });
            if close {
                self.health = None;
            }
        }
    }

    /// Picture Gallery: the focused pane's pictures as thumbnails, made
    /// again when its listing changes.
    pub(crate) fn gallery_window(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if self.windows.is_open(Win::Gallery) {
            let names: Vec<String> = self.pane.nodes.iter().map(|n| n.name.clone()).collect();
            let colors = palette::current();
            if self
                .gallery
                .as_ref()
                .is_none_or(|g| g.names != names || g.colors != colors)
            {
                let pics = gallery_pictures(&self.pane.nodes)
                    .into_iter()
                    .map(|(node, pic)| {
                        let img = egui::ColorImage {
                            size: [sector64::picture::WIDTH, sector64::picture::HEIGHT],
                            pixels: pic.pixels.iter().map(|&c| c64_color(c)).collect(),
                        };
                        GalleryPic {
                            node,
                            name: self.pane.nodes[node].name.clone(),
                            format: pic.format,
                            border: pic.border,
                            tex: ctx.load_texture(
                                format!("gallery-{node}"),
                                img,
                                egui::TextureOptions::LINEAR,
                            ),
                        }
                    })
                    .collect();
                self.gallery = Some(Gallery {
                    names,
                    colors,
                    pics,
                });
            }
            let screen = ctx.screen_rect();
            let mut open = true;
            if let Some(gallery) = &self.gallery {
                egui::Window::new(
                    egui::RichText::new("PICTURE GALLERY")
                        .color(c64::accent())
                        .strong(),
                )
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_width(560.0_f32.min(screen.width() - 60.0))
                .default_height(420.0_f32.min(screen.height() - 60.0))
                .max_height(screen.height() - 60.0)
                .show(ctx, |ui| gallery_ui(ui, gallery, self.pane.selected, acts));
            }
            if !open {
                self.windows.set(Win::Gallery, false);
                self.gallery = None;
            }
        }
    }

    /// Help window: the user manual, its keyboard shortcuts, or what this
    /// program is. Esc or the Close button dismisses it.
    pub(crate) fn help_window(&mut self, ctx: &egui::Context) {
        if self.windows.is_open(Win::Help) {
            let screen = ctx.screen_rect();
            egui::Window::new(
                egui::RichText::new("SECTOR64 — HELP")
                    .color(c64::accent())
                    .strong(),
            )
            .collapsible(false)
            .resizable(true)
            .default_width(620.0)
            .default_height((screen.height() * 0.8).min(680.0))
            .max_height(screen.height() - 60.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (page, label) in [
                        (HelpPage::Manual, "MANUAL"),
                        (HelpPage::Shortcuts, "SHORTCUTS"),
                        (HelpPage::About, "ABOUT"),
                    ] {
                        if ui.selectable_label(self.help_page == page, label).clicked() {
                            self.help_page = page;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            self.windows.set(Win::Help, false);
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt(("help_scroll", self.help_page))
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.help_page {
                        HelpPage::Manual => {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(MANUAL).text_style(fixed_text()),
                                )
                                .wrap_mode(egui::TextWrapMode::Extend),
                            );
                        }
                        HelpPage::Shortcuts => {
                            let text = manual_section("KEYBOARD SHORTCUTS");
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(text).text_style(fixed_text()),
                                )
                                .wrap_mode(egui::TextWrapMode::Extend),
                            );
                        }
                        HelpPage::About => about_ui(ui),
                    });
            });
        }
    }

    /// Disk map window: every block, coloured by owner. Clicking a file's
    /// block selects it in the listing.
    pub(crate) fn map_window(
        &mut self,
        ctx: &egui::Context,
        acts: &mut Vec<Act>,
        sel_now: Option<usize>,
    ) {
        if self.windows.is_open(Win::Map) {
            if self.pane.map_cache.is_none() {
                self.pane.map_cache = self.pane.map_disk().map(Disk::block_map);
            }
            if let Some(map) = &self.pane.map_cache {
                let screen = ctx.screen_rect();
                egui::Window::new(
                    egui::RichText::new("DISK MAP")
                        .color(c64::accent())
                        .strong(),
                )
                .collapsible(false)
                .resizable(true)
                .default_width((screen.width() * 0.8).min(760.0))
                .max_height(screen.height() - 60.0)
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(screen.center())
                .show(ctx, |ui| {
                    ui.horizontal_top(|ui| {
                        // The summary wraps in the space left of the button.
                        let w = (ui.available_width() - 90.0).max(100.0);
                        ui.allocate_ui_with_layout(
                            egui::vec2(w, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(map_summary(map))
                                            .color(c64::text_dim()),
                                    )
                                    .wrap(),
                                );
                            },
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            if ui.button("Close").clicked() {
                                self.windows.set(Win::Map, false);
                            }
                        });
                    });
                    let writable = self.pane.disk.is_some();
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled(
                            writable,
                            egui::Checkbox::new(&mut self.map_bam_edit, "Edit BAM"),
                        )
                        .on_hover_text(
                            "clicking a block marks it used or free in the BAM \
                                 (each click is one Undo step)",
                        )
                        .on_disabled_hover_text("this disk is read-only");
                        if self.map_bam_edit && writable {
                            ui.label(
                                egui::RichText::new(
                                    "Click a block to mark it used or free. Freeing a \
                                         block a file uses lets a new file overwrite it.",
                                )
                                .color(c64::text_dim()),
                            );
                        }
                    });
                    ui.separator();
                    let click = disk_map_ui(ui, map, sel_now, self.map_bam_edit, writable);
                    if let Some(i) = click.select {
                        acts.push(Act::Select(i));
                    }
                    if let Some((t, s)) = click.open {
                        acts.push(Act::SectorOpen(t, s));
                    }
                    if let Some((t, s, used)) = click.bam {
                        acts.push(Act::BamSet(t, s, used));
                    }
                });
            }
        }
    }

    /// Sector Editor window: one block in hex, edits staged until written.
    pub(crate) fn sector_window(
        &mut self,
        ctx: &egui::Context,
        acts: &mut Vec<Act>,
        sel_now: Option<usize>,
    ) {
        let mut open = self.windows.is_open(Win::Sector);
        if self.windows.is_open(Win::Sector) {
            if self.pane.map_cache.is_none() {
                self.pane.map_cache = self.pane.map_disk().map(Disk::block_map);
            }
            let writable = self.pane.disk.is_some();
            if let (Some(disk), Some(map)) = (self.pane.map_disk(), &self.pane.map_cache) {
                let screen = ctx.screen_rect();
                egui::Window::new(
                    egui::RichText::new("SECTOR EDITOR")
                        .color(c64::accent())
                        .strong(),
                )
                .collapsible(false)
                .resizable(false)
                .max_height(screen.height() - 60.0)
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(screen.center())
                .show(ctx, |ui| {
                    let view = SectorView {
                        disk,
                        map,
                        selected: sel_now,
                        writable,
                    };
                    sector_ui(ui, &mut self.sector, &view, &mut open, acts);
                });
            }
        }
        self.windows.set(Win::Sector, open);
    }

    /// Hex editor window: the whole file's bytes, written back in one step.
    pub(crate) fn hex_window(
        &mut self,
        ctx: &egui::Context,
        acts: &mut Vec<Act>,
        hex: &mut Option<HexEditor>,
    ) {
        let mut open = self.windows.is_open(Win::Hex);
        if let (true, Some(h)) = (self.windows.is_open(Win::Hex), hex.as_mut()) {
            let screen = ctx.screen_rect();
            let view = HexView {
                writable: self.pane.editable(),
            };
            egui::Window::new(
                egui::RichText::new("HEX EDITOR")
                    .color(c64::accent())
                    .strong(),
            )
            .collapsible(false)
            .resizable(false)
            .max_height(screen.height() - 60.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(screen.center())
            .show(ctx, |ui| hex_editor_ui(ui, h, &view, &mut open, acts));
        }
        self.windows.set(Win::Hex, open);
    }

    /// Find window: search the listing's files for text or bytes.
    pub(crate) fn find_window(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let mut open = self.windows.is_open(Win::Find);
        if self.windows.is_open(Win::Find) {
            let source = self.sector_source();
            let stale = !self.find.source.is_empty() && self.find.source != source;
            let on_disk = self.pane.map_disk().is_some();
            let screen = ctx.screen_rect();
            egui::Window::new(egui::RichText::new("FIND").color(c64::accent()).strong())
                .collapsible(false)
                .resizable(false)
                .max_height(screen.height() - 80.0)
                .pivot(egui::Align2::RIGHT_TOP)
                .default_pos(screen.right_top() + egui::vec2(-24.0, 70.0))
                .show(ctx, |ui| {
                    find_ui(ui, &mut self.find, stale, on_disk, &mut open, acts);
                });
        }
        self.windows.set(Win::Find, open);
    }

    /// Compare window: the two panes' files side by side, by name. It shows
    /// both panes, so it brings Dual back if Preview had hidden one.
    pub(crate) fn compare_window(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let mut open = self.windows.is_open(Win::Compare);
        if self.windows.is_open(Win::Compare) {
            if !self.dual {
                self.dual = true;
                self.show_preview = false;
            }
            let (left, right) = if self.focus_right {
                (&self.back, &self.pane)
            } else {
                (&self.pane, &self.back)
            };
            let rows = sector64::compare::compare(&compare_items(left), &compare_items(right));
            let screen = ctx.screen_rect();
            // The byte view wants room for two hex columns side by side.
            let min_width = if self.compare_bytes.is_some() {
                1100.0_f32.min(screen.width() - 40.0)
            } else {
                0.0
            };
            egui::Window::new(egui::RichText::new("COMPARE").color(c64::accent()).strong())
                .collapsible(false)
                .resizable(true)
                .default_width(680.0_f32.min(screen.width() - 40.0))
                .min_width(min_width)
                .max_height(screen.height() - 60.0)
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(screen.center())
                .show(ctx, |ui| {
                    compare_ui(
                        ui,
                        [left, right],
                        &rows,
                        &mut self.compare_all,
                        &mut self.compare_bytes,
                        &mut open,
                        acts,
                    );
                });
        }
        self.windows.set(Win::Compare, open);
    }

    /// BASIC editor window. Esc leaves the text first, then closes it.
    pub(crate) fn basic_window(
        &mut self,
        ctx: &egui::Context,
        acts: &mut Vec<Act>,
        editable: bool,
        is_archive: bool,
        sel_now: Option<usize>,
    ) {
        let mut open = self.windows.is_open(Win::Basic);
        if self.windows.is_open(Win::Basic) {
            let screen = ctx.screen_rect();
            let exists = match (&self.pane.disk, &self.pane.archive) {
                (Some(ed), _) => ed
                    .disk
                    .find_entry(&self.basic.disk_name())
                    .is_ok_and(|e| e.is_some()),
                (None, Some(stage)) => stage.iter().any(|f| f.name == self.basic.disk_name()),
                (None, None) => false,
            };
            egui::Window::new(
                egui::RichText::new("BASIC EDITOR")
                    .color(c64::accent())
                    .strong(),
            )
            .collapsible(false)
            .resizable(true)
            .default_size([
                680.0_f32.min(screen.width() - 40.0),
                460.0_f32.min(screen.height() - 80.0),
            ])
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(screen.center())
            .show(ctx, |ui| {
                basic_editor_ui(
                    ui,
                    &mut self.basic,
                    BasicTarget {
                        editable,
                        is_archive,
                        exists,
                        selected: sel_now.is_some(),
                    },
                    &mut open,
                    acts,
                );
            });
        }
        self.windows.set(Win::Basic, open);
    }

    /// The update checker: the first-run question and its window.
    /// Restart Now closes the window as Quit does, unsaved changes asked
    /// about first; the new copy starts in `on_exit`.
    pub(crate) fn update_windows(&mut self, ctx: &egui::Context) {
        self.update_question_ui(ctx);
        if self.update_window_ui(ctx) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Unsaved-changes confirmation (before closing a tab or quitting).
    /// `hex` is the Hex Editor, which a frame holds apart from `self`.
    pub(crate) fn unsaved_window(&mut self, ctx: &egui::Context, hex: &mut Option<HexEditor>) {
        self.hex = hex.take();
        self.unsaved_question(ctx);
        *hex = self.hex.take();
    }

    fn unsaved_question(&mut self, ctx: &egui::Context) {
        if self.confirm.is_some() {
            let quitting = matches!(self.confirm, Some(Confirm::Quit));
            let unwritten = if quitting {
                self.unwritten()
            } else {
                Vec::new()
            };
            let slots = self.slots_at_risk();
            let names = self.unsaved_names(&slots);
            let mut action: Option<u8> = None; // 0 discard, 1 cancel, 2 save
            egui::Window::new(
                egui::RichText::new("UNSAVED CHANGES")
                    .color(c64::warn())
                    .strong(),
            )
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_max_width(520.0f32.min(ctx.screen_rect().width() - 60.0));
                let which: Vec<&str> = names.iter().map(String::as_str).collect();
                if !which.is_empty() || unwritten.is_empty() {
                    ui.label(unsaved_message(&which));
                }
                for line in &unwritten {
                    ui.label(line);
                }
                if !unwritten.is_empty() {
                    ui.label("Save first writes them to the disk and saves it.");
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("💾 Save first").clicked() {
                        action = Some(2);
                    }
                    if ui.button("Discard").clicked() {
                        action = Some(0);
                    }
                    if ui.button("Cancel").clicked() {
                        action = Some(1);
                    }
                });
            });
            match action {
                Some(0) => match self.confirm.take() {
                    Some(Confirm::CloseTab) => self.drop_tab(),
                    Some(Confirm::Quit) => {
                        for pane in self.panes_mut() {
                            if let Some(ed) = &mut pane.disk {
                                ed.dirty = false;
                            }
                            pane.archive_saved = pane.archive.clone();
                        }
                        self.drop_unwritten();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    None => {}
                },
                Some(1) => {
                    // Cancelling the quit also cancels a Restart Now.
                    if matches!(self.confirm, Some(Confirm::Quit)) {
                        self.updates.restart = None;
                    }
                    self.confirm = None;
                }
                Some(2) => {
                    self.start_save_first(ctx);
                }
                _ => {}
            }
        }
    }
}
