//! `App::frame_ui`: one frame of the whole window.

use crate::*;

impl App {
    /// One frame of the whole window: `update` without eframe's `Frame`, so
    /// tests can run it on a bare context.
    pub(crate) fn frame_ui(&mut self, ctx: &egui::Context) {
        let mut acts: Vec<Act> = Vec::new();
        self.text_size.sync(ctx);
        self.full_screen_keys(ctx);
        // A new font choice (Settings, Reset Appearance) takes effect on the
        // next frame.
        let fonts = (self.builtin_font, self.regular_font);
        if self.font_loaded != Some(fonts) {
            self.font_builtin = !load_font(ctx, fonts.0, fonts.1);
            self.font_loaded = Some(fonts);
            // A text screen in the preview is drawn again in the new font.
            self.pane.pic_cache = None;
            ctx.request_repaint();
        }
        palette::make_current(self.palette.as_ref());
        if Theme::current() != self.theme {
            apply_theme(ctx, self.theme);
            // The icons are drawn in the theme's ink.
            self.icons = None;
            ctx.request_repaint();
        }
        sync_fixed_text(ctx);
        // A file opening in the background: take it if it's ready, else look
        // again shortly (the loader thread can't wake the window itself).
        // A file window open: its answer, or wait for it. Nothing that would
        // change the panes is taken in meanwhile.
        self.poll_asking(ctx);
        self.save_first(ctx);
        if self.asking.is_none() {
            self.take_handed_over(ctx);
        }
        if self.asking.is_none() && self.poll_loading() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        if self.poll_updates() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if self.icons.is_none() {
            self.icons = Some(Icons::load(ctx));
        }
        let ic = self.icons.clone().unwrap();
        // Tab switches panes when no text field has the keyboard. Checked
        // before any widget runs, while focus is still last frame's.
        let tab_switch = self.dual
            && !ctx.wants_keyboard_input()
            && ctx.input(|i| i.modifiers.is_none() && i.key_pressed(egui::Key::Tab));

        // Enter pressed in a text field is the field's. egui takes the
        // keyboard from it in that same frame, so this too is asked before
        // any widget runs.
        let enter_in_field = ctx.wants_keyboard_input();

        // Guard the window close against unsaved disk edits, and edits in the
        // Sector and Hex Editors that haven't reached their disk.
        let any_dirty = self.any_unsaved() || !self.unwritten().is_empty();
        #[cfg(target_os = "macos")]
        if mac::quit_refused(any_dirty) {
            if self.confirm.is_none() {
                self.confirm = Some(Confirm::Quit);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if ctx.input(|i| i.viewport().close_requested()) && any_dirty {
            if self.confirm.is_none() {
                self.confirm = Some(Confirm::Quit);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        let editable = self.pane.editable();
        let is_disk = self.pane.disk.is_some();
        let is_archive = self.pane.archive.is_some();

        // Refresh the hex preview cache when the selection changes (done before
        // the panels so the closures only read `self` immutably).
        match self.pane.selected {
            Some(i) if i < self.pane.nodes.len() => {
                let mode = self.preview_mode;
                let dialect = self.basic_dialect;
                let stale = self
                    .pane
                    .hex_cache
                    .as_ref()
                    .map(|(ci, cm, cd, _)| *ci != i || *cm != mode || *cd != dialect)
                    .unwrap_or(true);
                if stale {
                    let text = match &self.pane.nodes[i].data {
                        Ok(d) => match mode {
                            PreviewMode::Hex => hexdump(d, PREVIEW_CAP),
                            PreviewMode::Text => petscii_text(d, 64 * 1024),
                            PreviewMode::Basic => basic_preview(d, dialect),
                            PreviewMode::Dis => dis_preview(d, self.pane.nodes[i].badge == "prg"),
                            // Drawn from the bytes by the pane itself; this
                            // only marks that there is something to show.
                            PreviewMode::Gfx | PreviewMode::Pic => "gfx".into(),
                            PreviewMode::Sid => sid_preview(d),
                            PreviewMode::Crt => crt_preview(d),
                        },
                        Err(e) => format!("(not extractable: {e})"),
                    };
                    self.pane.hex_cache = Some((i, mode, dialect, text));
                }
            }
            _ => {
                self.pane.drop_previews();
            }
        }
        let preview = self
            .pane
            .hex_cache
            .as_ref()
            .map(|(_, _, _, s)| s.clone())
            .unwrap_or_default();
        let preview_name = self
            .pane
            .selected
            .and_then(|i| self.pane.nodes.get(i))
            .map(|n| n.name.clone());

        // Context flags that drive which buttons are enabled.
        let sel_now = self.pane.selected;
        let has_sel = self.pane.selected.is_some();
        let sel_extractable = self
            .pane
            .selected
            .and_then(|i| self.pane.nodes.get(i))
            .map(|n| n.data.is_ok())
            .unwrap_or(false);
        let any_extractable = self.pane.nodes.iter().any(|n| n.data.is_ok());
        // A CMD subdirectory row opens with Enter or a double-click.
        let sel_dir = self.pane.disk.is_some()
            && self
                .pane
                .selected
                .and_then(|i| self.pane.nodes.get(i))
                .is_some_and(|n| n.badge == "dir");
        let in_subdir = self
            .pane
            .disk
            .as_ref()
            .is_some_and(|ed| !ed.disk.current_path().is_empty());

        // Local copies of edited strings (write back after the frame).
        let mut rename_to = std::mem::take(&mut self.pane.rename_to);
        let mut renaming = self.pane.renaming.filter(|&i| i < self.pane.nodes.len());
        let mut rename_focus = self.pane.rename_focus;
        let mut filter = std::mem::take(&mut self.pane.filter);
        let shown = self.pane.id;
        let mut quit = false;
        let has_map = self.pane.map_disk().is_some();
        // The disk map and sector editor close when there's no disk to show.
        if !has_map {
            self.windows.set(Win::Map, false);
            self.windows.set(Win::Sector, false);
        }
        let find_was_open = self.windows.is_open(Win::Find);
        // Find results (and the match the preview highlights) belong to the
        // listing they were searched in.
        let find_live = self.find.source == self.sector_source();
        if self.windows.is_open(Win::Sector) {
            self.sector_sync();
        }
        self.hex_sync();
        let mut hex = self.hex.take();
        if hex.is_none() {
            self.windows.set(Win::Hex, false);
        }
        // The hex editor opens on a readable file that isn't a subdirectory.
        let can_hex = sel_extractable && !sel_dir;
        let can_compare = !self.pane.nodes.is_empty() && !self.back.nodes.is_empty();
        if !can_compare {
            self.windows.set(Win::Compare, false);
        }
        let can_run = self.vice_plan().is_ok();
        let can_cart = self
            .pane
            .selected
            .and_then(|i| self.pane.nodes.get(i))
            .is_some_and(Node::is_program);
        // Reordering works on directory order, so not while sorted.
        let in_dir_order = self.pane.sort.is_none();
        let back_editable = self.back.editable();
        let many_tabs = self.tabs.count() > 1;
        let can_close = many_tabs || !self.pane.nothing_open();

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(2.0);
            egui::menu::bar(ui, |ui| {
                // The floppy-disk logo, as tall as the title beside it.
                let h = ui.text_style_height(&egui::TextStyle::Heading) + 4.0;
                ui.add(egui::Image::new((ic.logo.id(), egui::vec2(h, h))));
                // The title goes when the window is too narrow for it and
                // every menu; the menus' width is measured as they're drawn.
                let menus_id = egui::Id::new("menu_bar_menus_width");
                let menus_w: f32 = ctx.data(|d| d.get_temp(menus_id)).unwrap_or(0.0);
                let title = egui::RichText::new("SECTOR64")
                    .heading()
                    .color(c64::accent())
                    .strong();
                let title_w = egui::WidgetText::from(title.clone())
                    .into_galley(
                        ui,
                        Some(egui::TextWrapMode::Extend),
                        f32::INFINITY,
                        egui::TextStyle::Heading,
                    )
                    .size()
                    .x;
                let gap = ui.spacing().item_spacing.x;
                if title_w + 4.0 * gap + menus_w <= ui.available_width() {
                    ui.label(title);
                }
                ui.separator();
                let menus_x = ui.cursor().min.x;

                ui.menu_button("File", |ui| {
                    // A submenu's close_menu only closes the submenu; the
                    // File menu closes itself after a pick in one.
                    let before = (acts.len(), self.show_new_disk);
                    ui.set_min_width(180.0);
                    // Grow the menu to fit rather than wrap an item's name.
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    // New ▸ (a disk image, set up in a dialog, or an archive)
                    egui::menu::menu_custom_button(ui, icon_button(&ic.doc, "New ▸"), |ui| {
                        ui.set_min_width(200.0);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        if menu_entry(
                            ui,
                            true,
                            entry(&ic.floppy, "Disk Image…", "Ctrl+N"),
                            "a blank D64, D71 or D81: pick its name, ID and format",
                            "",
                        ) {
                            self.show_new_disk = true;
                        }
                        if menu_entry(
                            ui,
                            true,
                            entry(&ic.blank, "Empty Archive", ""),
                            "add files to it, then Save As… a T64, LNX, LBR or P00",
                            "",
                        ) {
                            acts.push(Act::NewArchive);
                        }
                        if menu_entry(
                            ui,
                            true,
                            entry(&ic.folder, "Disk from Folder…", ""),
                            "a new disk of a folder's files, in name order (or drop \
                             a folder on the window)",
                            "",
                        ) {
                            acts.push(Act::DiskFromFolder);
                        }
                    });
                    if menu_entry(ui, true, entry(&ic.folder, "Open…", "Ctrl+O"), "", "") {
                        acts.push(Act::OpenDialog);
                    }
                    // Open Recent ▸ (newest first; disabled when empty)
                    ui.add_enabled_ui(!self.recent.is_empty(), |ui| {
                        egui::menu::menu_custom_button(
                            ui,
                            icon_button(&ic.folder, "Open Recent ▸"),
                            |ui| {
                                ui.set_min_width(220.0);
                                for (label, path) in recent_labels(&self.recent) {
                                    if ui.button(label).on_hover_text(&path).clicked() {
                                        acts.push(Act::OpenRecent(PathBuf::from(path)));
                                        ui.close_menu();
                                    }
                                }
                                ui.separator();
                                if ui.button("Clear list").clicked() {
                                    acts.push(Act::ClearRecent);
                                    ui.close_menu();
                                }
                            },
                        );
                    });
                    ui.separator();
                    if menu_entry(
                        ui,
                        !self.pane.nothing_open(),
                        entry(&ic.blank, "New Tab", "Ctrl+T"),
                        "an empty tab beside what's open (opening a file makes \
                         its own)",
                        "this tab is empty already",
                    ) {
                        acts.push(Act::NewTab);
                    }
                    if menu_entry(
                        ui,
                        can_close,
                        entry(&ic.blank, "Close Tab", "Ctrl+W"),
                        "close this disk or archive, asking first about unsaved changes",
                        "nothing is open to close",
                    ) {
                        acts.push(Act::CloseThisTab);
                    }
                    ui.separator();
                    if menu_entry(
                        ui,
                        is_disk,
                        entry(&ic.floppy, "Save", "Ctrl+S"),
                        "",
                        "open a disk image to save it",
                    ) {
                        acts.push(Act::Save);
                    }
                    if menu_entry(
                        ui,
                        is_disk || is_archive,
                        entry(&ic.floppy, "Save As…", ""),
                        "",
                        "open a disk or start a new archive to save it",
                    ) {
                        acts.push(if is_archive {
                            Act::SaveArchiveAs
                        } else {
                            Act::SaveAs
                        });
                    }
                    // Convert To ▸ (a disk or archive of another format)
                    ui.add_enabled_ui(!self.pane.nodes.is_empty(), |ui| {
                        egui::menu::menu_custom_button(
                            ui,
                            icon_button(&ic.floppy, "Convert To ▸"),
                            |ui| {
                                ui.set_min_width(180.0);
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                for to in sector64::convert::Target::ALL {
                                    let kind = match to {
                                        sector64::convert::Target::T64
                                        | sector64::convert::Target::Tap => "tape",
                                        t if t.is_disk() => "disk",
                                        _ => "archive",
                                    };
                                    let label = format!("{} {kind}…", to.ext().to_uppercase());
                                    if menu_entry(
                                        ui,
                                        true,
                                        entry(&ic.blank, &label, ""),
                                        "write this pane's files to a new file of this \
                                         format; the pane stays as it is",
                                        "",
                                    ) {
                                        acts.push(Act::ConvertTo(to));
                                    }
                                }
                            },
                        );
                    })
                    .response
                    .on_disabled_hover_text("open a disk or archive to convert it");
                    if menu_entry(
                        ui,
                        can_cart,
                        entry(&ic.blank, "Make Cartridge…", ""),
                        "turn the selected program into a cartridge (a CRT) that \
                         starts it when the C64 is switched on",
                        "select a program to make a cartridge of it",
                    ) {
                        acts.push(Act::MakeCartridge);
                    }
                    if menu_entry(
                        ui,
                        self.pane.nodes.iter().any(Node::is_program),
                        entry(&ic.blank, "Make EasyFlash…", ""),
                        "put all the programs here, or the marked ones, in one \
                         EasyFlash cartridge (a CRT) with a menu to start them from",
                        "open a disk or archive with programs in it",
                    ) {
                        acts.push(Act::MakeEasyFlash);
                    }
                    if menu_entry(
                        ui,
                        true,
                        entry(&ic.blank, "Export for a Device…", ""),
                        "copy a folder of disk images for an SD2IEC, Pi1541 or \
                         Kung Fu Flash, with names it can use",
                        "",
                    ) {
                        acts.push(Act::Export);
                    }
                    ui.separator();
                    // Add Files ▸ (pick several; the type for files whose
                    // name doesn't give one) — only with a disk/archive open.
                    ui.add_enabled_ui(editable, |ui| {
                        egui::menu::menu_custom_button(
                            ui,
                            icon_button(&ic.plus, "Add Files ▸"),
                            |ui| {
                                ui.set_min_width(200.0);
                                ui.label(
                                    egui::RichText::new("other files as").color(c64::text_dim()),
                                )
                                .on_hover_text(
                                    "a file named .prg, .seq, .usr or .del, or a PC64 \
                                         .P00/.S00/.U00 file, gets the type it names; a \
                                         .txt becomes a SEQ, converted to PETSCII; any \
                                         other file gets this one",
                                );
                                ui.horizontal(|ui| {
                                    for (i, t) in ["prg", "seq", "usr"].iter().enumerate() {
                                        if ui.selectable_label(self.add_type == i, *t).clicked() {
                                            self.add_type = i;
                                        }
                                    }
                                });
                                if ui.add(icon_button(&ic.plus, "Add Files…")).clicked() {
                                    acts.push(Act::AddFile);
                                    ui.close_menu();
                                }
                            },
                        );
                    });
                    if menu_entry(
                        ui,
                        sel_extractable,
                        entry(&ic.down, "Extract Selected", "Enter"),
                        "save the selected file(s) into the Output folder",
                        "select a file to extract it",
                    ) {
                        acts.push(Act::ExtractSelected);
                    }
                    if menu_entry(
                        ui,
                        sel_extractable,
                        entry(&ic.down, "Extract as Text", ""),
                        "save the selected file(s) into the Output folder as readable \
                         text (NAME.txt), converted from PETSCII",
                        "select a text file (a SEQ, say) to extract it as text",
                    ) {
                        acts.push(Act::ExtractText);
                    }
                    if menu_entry(
                        ui,
                        any_extractable,
                        entry(&ic.down, "Extract All", ""),
                        "save every file into the Output folder",
                        "open a disk or archive first",
                    ) {
                        acts.push(Act::ExtractAll);
                    }
                    // Export Directory ▸ (the listing as a C64 shows it)
                    let has_disk = self.pane.disk.is_some();
                    ui.add_enabled_ui(has_disk, |ui| {
                        egui::menu::menu_custom_button(
                            ui,
                            icon_button(&ic.down, "Export Directory ▸"),
                            |ui| {
                                ui.set_min_width(200.0);
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                for (label, kind, tip) in [
                                    (
                                        "Picture (PNG)…",
                                        DirExport::Png,
                                        "the listing as a C64 screen shows it, in the C64 font",
                                    ),
                                    (
                                        "PETSCII File…",
                                        DirExport::Petscii,
                                        "the bytes a C64 prints the listing with, for a PETSCII editor",
                                    ),
                                    (
                                        "Text…",
                                        DirExport::Text,
                                        "the listing as plain text",
                                    ),
                                ] {
                                    if menu_entry(ui, true, entry(&ic.blank, label, ""), tip, "") {
                                        acts.push(Act::ExportDirectory(kind));
                                    }
                                }
                            },
                        );
                    });
                    // A Mac has Quit in its application menu already.
                    if !cfg!(target_os = "macos") {
                        ui.separator();
                        if menu_entry(ui, true, entry(&ic.blank, "Quit", "Ctrl+Q"), "", "") {
                            quit = true;
                        }
                    }
                    if (acts.len(), self.show_new_disk) != before {
                        ui.close_menu();
                    }
                });

                ui.separator();
                ui.menu_button("Edit", |ui| {
                    ui.set_min_width(180.0);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    // Undo / Redo, with what they would undo or redo on hover.
                    let undo_next = self.pane.undo.last().map(|s| s.label.clone());
                    let redo_next = self.pane.redo.last().map(|s| s.label.clone());
                    if menu_entry(
                        ui,
                        undo_next.is_some(),
                        entry(&ic.blank, "Undo", "Ctrl+Z"),
                        undo_next.as_deref().unwrap_or(""),
                        "nothing to undo",
                    ) {
                        acts.push(Act::Undo);
                    }
                    if menu_entry(
                        ui,
                        redo_next.is_some(),
                        entry(&ic.blank, "Redo", "Ctrl+Y"),
                        redo_next.as_deref().unwrap_or(""),
                        "nothing to redo",
                    ) {
                        acts.push(Act::Redo);
                    }
                    ui.separator();
                    let pick_tip = "select a file on a disk or new archive";
                    if menu_entry(
                        ui,
                        editable && has_sel,
                        entry(&ic.pencil, "Rename", "F2"),
                        "",
                        pick_tip,
                    ) {
                        if let Some(s) = sel_now {
                            renaming = Some(s);
                            rename_to = self.pane.nodes[s].name.clone();
                            rename_focus = true;
                        }
                    }
                    let del = if is_archive { "Remove" } else { "Delete" };
                    if menu_entry(
                        ui,
                        editable && has_sel,
                        entry(&ic.trash, del, "Del"),
                        "",
                        pick_tip,
                    ) {
                        acts.push(Act::Delete);
                    }
                    if menu_entry(
                        ui,
                        !self.pane.nodes.is_empty(),
                        entry(&ic.blank, "Select All", "Ctrl+A"),
                        "select every file listed (the filter decides which)",
                        "open a disk or archive first",
                    ) {
                        acts.push(Act::SelectAll);
                    }
                    ui.separator();
                    let order_tip = if in_dir_order {
                        "select a file on a disk or new archive"
                    } else {
                        "click the sorted column until the list is in directory order"
                    };
                    if menu_entry(
                        ui,
                        editable && has_sel && in_dir_order,
                        entry(&ic.blank, "Move Up", "Alt+Up"),
                        "move the selected file one place up the directory",
                        order_tip,
                    ) {
                        acts.push(Act::MoveEntry(false));
                    }
                    if menu_entry(
                        ui,
                        editable && has_sel && in_dir_order,
                        entry(&ic.blank, "Move Down", "Alt+Down"),
                        "move the selected file one place down the directory",
                        order_tip,
                    ) {
                        acts.push(Act::MoveEntry(true));
                    }
                    let disk_tip = "open a D64, D71, D81 or D2M disk";
                    if menu_entry(
                        ui,
                        is_disk && in_dir_order,
                        entry(&ic.blank, "Add Separator", ""),
                        "add a ---------------- line (a 0-block DEL entry) after the \
                         selected file",
                        if is_disk { order_tip } else { disk_tip },
                    ) {
                        acts.push(Act::AddSeparator);
                    }
                    if menu_entry(
                        ui,
                        is_disk,
                        entry(&ic.blank, "Add Boot Menu", ""),
                        "add MENU, first on the disk: a BASIC program that lists the disk's \
                         programs and loads the one you pick",
                        disk_tip,
                    ) {
                        acts.push(Act::AddBootMenu);
                    }
                    if menu_entry(
                        ui,
                        editable && has_sel,
                        entry(&ic.blank, "Type and Address…", ""),
                        "change the selected file's type (PRG, SEQ, USR, DEL) and where \
                         it loads",
                        pick_tip,
                    ) {
                        acts.push(Act::OpenFileProps);
                    }
                    if menu_entry(
                        ui,
                        is_disk && has_sel,
                        entry(&ic.blank, "Name Characters…", ""),
                        "edit the selected name a character at a time, PETSCII graphics \
                         included, for directory art",
                        if is_disk {
                            "select a file on the disk"
                        } else {
                            disk_tip
                        },
                    ) {
                        acts.push(Act::OpenNameChars);
                    }
                    if menu_entry(
                        ui,
                        is_disk && has_sel,
                        entry(&ic.blank, "Lock / Unlock", "Ctrl+Shift+L"),
                        "lock the selected files (shown <), or unlock them if they're \
                         all locked",
                        if is_disk {
                            "select a file on the disk"
                        } else {
                            disk_tip
                        },
                    ) {
                        acts.push(Act::ToggleLock);
                    }
                    if menu_entry(
                        ui,
                        is_disk,
                        entry(&ic.blank, "Disk Name and ID…", ""),
                        "change the name and ID in the directory's header line",
                        disk_tip,
                    ) {
                        acts.push(Act::OpenDiskName);
                    }
                    ui.separator();
                    if menu_entry(
                        ui,
                        self.dual && has_sel && back_editable,
                        entry(&ic.blank, "Copy to Other Pane", "F5"),
                        "copy the selected files into the other pane",
                        if self.dual {
                            "select files, with a disk or new archive open in the other pane"
                        } else {
                            "turn on View > Dual Panes first"
                        },
                    ) {
                        acts.push(Act::CopyToPane);
                    }
                    ui.separator();
                    if menu_entry(
                        ui,
                        true,
                        entry(&ic.blank, "Settings…", "Ctrl+,"),
                        "folders, update checks and the look, in one place",
                        "",
                    ) {
                        self.windows.set(Win::Settings, true);
                    }
                });

                ui.separator();
                ui.menu_button("View", |ui| {
                    ui.set_min_width(180.0);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    if menu_entry(
                        ui,
                        true,
                        entry(&ic.blank, "Toolbar", "").selected(!self.hide_toolbar),
                        "show or hide the row of buttons under the menus",
                        "",
                    ) {
                        self.hide_toolbar = !self.hide_toolbar;
                    }
                    if menu_entry(
                        ui,
                        true,
                        entry(&ic.blank, "Preview", "Ctrl+P").selected(self.show_preview),
                        "show or hide the preview pane",
                        "",
                    ) {
                        self.toggle_preview();
                    }
                    if menu_entry(
                        ui,
                        true,
                        entry(&ic.blank, "Dual Panes", "Ctrl+K").selected(self.dual),
                        "show two disks side by side; Tab switches between them \
                         (hides the preview pane)",
                        "",
                    ) {
                        self.toggle_dual();
                    }
                    if menu_entry(
                        ui,
                        !self.pane.nodes.is_empty(),
                        entry(&ic.blank, "Picture Gallery", "Ctrl+G").selected(self.windows.is_open(Win::Gallery)),
                        "thumbnails of every picture here (Koala Painter, Art Studio, \
                         Doodle!, Drazpaint, Amica Paint, FLI and more)",
                        "open a disk or archive to see its pictures",
                    ) {
                        acts.push(Act::ToggleGallery);
                    }
                    if menu_entry(
                        ui,
                        in_subdir,
                        entry(&ic.blank, "Up a Directory", up_key()),
                        "back to the directory this CMD subdirectory is in",
                        "open a CMD subdirectory first (Enter on a DIR row)",
                    ) {
                        acts.push(Act::UpDirectory);
                    }
                    ui.separator();
                    if menu_entry(
                        ui,
                        has_map,
                        entry(&ic.blank, "Disk Map", "Ctrl+M").selected(self.windows.is_open(Win::Map)),
                        "show which file owns each block",
                        "open a disk image to see its map",
                    ) {
                        self.windows.set(Win::Map, !self.windows.is_open(Win::Map));
                    }
                    ui.separator();
                    if menu_entry(
                        ui,
                        true,
                        entry(&ic.blank, "Full Screen", full_screen_key()).selected(self.full_screen.on),
                        "fill the whole screen, or go back to a window",
                        "",
                    ) {
                        self.toggle_full_screen(ctx);
                    }
                });

                ui.separator();
                ui.menu_button("Tools", |ui| {
                    ui.set_min_width(180.0);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    if menu_entry(
                        ui,
                        is_disk,
                        entry(&ic.blank, "Validate / Repair", "Ctrl+L"),
                        "check every file's blocks against the BAM, and repair them",
                        "open a D64, D71, D81 or CMD-native D2M to validate it",
                    ) {
                        acts.push(Act::Validate);
                    }
                    if menu_entry(
                        ui,
                        has_map,
                        entry(&ic.blank, "Disk Health…", ""),
                        "read errors, tracks 36-40, lost blocks, interleave and other \
                         signs of copy protection",
                        "open a disk image to check its health",
                    ) {
                        acts.push(Act::Health);
                    }
                    if menu_entry(
                        ui,
                        self.pane.opened_path.is_some(),
                        entry(&ic.blank, "Identify…", ""),
                        "the file's checksums, and its name in a DAT file you choose \
                         (a list of known dumps, such as TOSEC's)",
                        "open a file to identify it",
                    ) {
                        acts.push(Act::Identify);
                    }
                    if menu_entry(
                        ui,
                        true,
                        entry(&ic.blank, "Collection…", ""),
                        "search the names of every file in a whole folder of disk \
                         images, and find duplicates",
                        "",
                    ) {
                        acts.push(Act::Collection);
                    }
                    if menu_entry(
                        ui,
                        is_disk,
                        entry(&ic.blank, "Re-lay Disk", ""),
                        "write every file again, laid out as the drive lays out a new \
                         one: each file's blocks together, with the drive's spacing",
                        "open a disk image to re-lay it",
                    ) {
                        acts.push(Act::Relay);
                    }
                    if menu_entry(
                        ui,
                        is_disk,
                        entry(&ic.blank, "Undelete…", ""),
                        "list scratched files the directory still remembers, and bring \
                         back the ones whose blocks are still free",
                        "open a D64, D71, D81 or CMD-native D2M to undelete files on it",
                    ) {
                        self.windows.set(Win::Undelete, true);
                    }
                    if menu_entry(
                        ui,
                        has_map,
                        entry(&ic.blank, "Sector Editor", "Ctrl+E").selected(self.windows.is_open(Win::Sector)),
                        "view and edit any track and sector in hex",
                        "open a disk image to edit its sectors",
                    ) {
                        self.windows.set(Win::Sector, !self.windows.is_open(Win::Sector));
                    }
                    if menu_entry(
                        ui,
                        can_hex,
                        entry(&ic.blank, "Hex Editor", "Ctrl+H").selected(self.windows.is_open(Win::Hex)),
                        "edit the selected file's bytes in hex or text, then write them back",
                        "select a file to edit its bytes",
                    ) {
                        acts.push(Act::HexEdit);
                    }
                    ui.separator();
                    if menu_entry(
                        ui,
                        can_compare,
                        entry(&ic.blank, "Compare Panes", "Ctrl+D").selected(self.windows.is_open(Win::Compare)),
                        "list which files match, differ, or are on only one side",
                        "open a disk or archive in each pane (Dual Panes) to compare them",
                    ) {
                        self.windows.set(Win::Compare, !self.windows.is_open(Win::Compare));
                    }
                    if menu_entry(
                        ui,
                        true,
                        entry(&ic.blank, "Find in Files…", "Ctrl+F").selected(self.windows.is_open(Win::Find)),
                        "look for text or hex bytes inside every file listed",
                        "",
                    ) {
                        self.windows.set(Win::Find, !self.windows.is_open(Win::Find));
                    }
                    ui.separator();
                    if menu_entry(
                        ui,
                        true,
                        entry(&ic.blank, "BASIC Editor…", "Ctrl+B").selected(self.windows.is_open(Win::Basic)),
                        "write a BASIC program, or edit the selected one",
                        "",
                    ) {
                        self.windows.set(Win::Basic, !self.windows.is_open(Win::Basic));
                    }
                    if menu_entry(
                        ui,
                        can_run,
                        entry(&ic.blank, "Run in VICE", "Ctrl+R"),
                        "start this disk in the VICE emulator, loading the selected \
                         program or else the first one; a selected SID tune plays in \
                         VICE's SID player",
                        "open a disk, or select a program or SID tune, to run it in VICE",
                    ) {
                        acts.push(Act::RunVice);
                    }
                    if menu_entry(
                        ui,
                        true,
                        entry(&ic.blank, "Send to Ultimate…", "").selected(self.ultimate.show),
                        "run the selected program, or mount the open disk, on a 1541 \
                         Ultimate, Ultimate 64 or C64 Ultimate over your network",
                        "",
                    ) {
                        acts.push(Act::Ultimate);
                    }
                    if menu_entry(
                        ui,
                        true,
                        entry(&ic.blank, "Real Drive…", "").selected(self.drive.show),
                        "write the open disk to a real 1541, 1571 or 1581, read a disk in, \
                         or send the drive commands, through OpenCBM and a ZoomFloppy",
                        "",
                    ) {
                        self.drive.show = !self.drive.show;
                    }
                });

                ui.separator();
                let help = ui.menu_button("Help", |ui| {
                    ui.set_min_width(180.0);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    for (page, label, keys) in [
                        (HelpPage::Manual, "Manual", "F1"),
                        (HelpPage::Shortcuts, "Keyboard Shortcuts", ""),
                        (HelpPage::About, "About Sector64", ""),
                    ] {
                        if menu_entry(ui, true, entry(&ic.blank, label, keys), "", "") {
                            self.help_page = page;
                            self.windows.set(Win::Help, true);
                        }
                    }
                    ui.separator();
                    if menu_entry(ui, true, entry(&ic.blank, "Check for Updates…", ""), "", "") {
                        acts.push(Act::CheckForUpdates);
                    }
                });
                let menus_w = help.response.rect.max.x - menus_x;
                ui.ctx().data_mut(|d| d.insert_temp(menus_id, menus_w));
            });
            ui.add_space(2.0);
            if !self.hide_toolbar {
                let tools = toolbar::Enabled {
                    save: is_disk,
                    extract: sel_extractable,
                };
                self.toolbar_ui(ui, &ic, tools, &mut acts);
            }
        });
        if quit {
            // Goes through the same unsaved-changes check as the window's
            // close button.
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        egui::TopBottomPanel::bottom("bottom").show(ctx, |ui| {
            ui.add_space(2.0);
            // "Open:" and "Output:" are equal-width buttons ("Open:  " padded to
            // match "Output:"), so the two path fields line up on the left.
            ui.horizontal(|ui| {
                if ui
                    .button("Open:  ")
                    .on_hover_text("open a disk or archive")
                    .clicked()
                {
                    acts.push(Act::OpenDialog);
                }
                let mut opened = self.pane.opened_path.clone().unwrap_or_default();
                let r = ui.add(
                    egui::TextEdit::singleline(&mut opened)
                        .interactive(false)
                        .hint_text("no file open")
                        .desired_width(f32::INFINITY),
                );
                if !opened.is_empty() {
                    let r = r
                        .on_hover_text("click to copy path")
                        .interact(egui::Sense::click());
                    if r.clicked() {
                        ui.ctx().copy_text(opened.clone());
                        acts.push(Act::CopiedPath);
                    }
                }
            });
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if ui
                    .button("Output:")
                    .on_hover_text("choose output folder")
                    .clicked()
                {
                    acts.push(Act::PickOutDir);
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.out_dir)
                        .hint_text("folder to extract into")
                        .desired_width(f32::INFINITY),
                );
            });
            ui.add_space(2.0);
            egui::Frame::none()
                .fill(c64::well())
                .inner_margin(egui::Margin::symmetric(8.0, 3.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("►").color(c64::accent()));
                        let msg = if self.status.is_empty() {
                            "ready"
                        } else {
                            &self.status
                        };
                        ui.add(
                            egui::Label::new(egui::RichText::new(msg).color(c64::text()))
                                .truncate(),
                        );
                    });
                });
        });

        // Preview pane — shown only when toggled on from the menu bar. All of
        // its functionality (HEX/TEXT toggle, scrolling) is unchanged.
        // Column widths for the listing, shared by the preview sizing below and
        // the list itself.
        let cols = Cols::of(&self.pane.nodes);

        if self.show_preview {
            let pane_w = preview_width(
                ctx,
                self.preview_mode,
                &preview,
                preview_name.as_deref(),
                cols,
            );
            egui::SidePanel::right("preview")
                .resizable(false)
                .exact_width(pane_w)
                .show(ctx, |ui| {
                    let header = match &preview_name {
                        Some(n) => format!("PREVIEW — {n}"),
                        None => "PREVIEW".to_string(),
                    };
                    let title = |ui: &mut egui::Ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&header).color(c64::accent()).strong(),
                            )
                            .truncate(),
                        );
                    };
                    // The mode toggles sit right of the title when there's
                    // room for them and a few letters of it; otherwise the
                    // title gets its own line and the toggles wrap, so the
                    // pane is never wider than the space it was given (that
                    // left a strip of the window unpainted).
                    let toggles = preview_toggles_width(ui);
                    let title_room = 10.0
                        * ui.fonts(|f| {
                            f.glyph_width(&egui::TextStyle::Body.resolve(ui.style()), '0')
                        });
                    if ui.available_width() >= toggles + title_room {
                        ui.horizontal(|ui| {
                            // Laid out first, right-aligned, so the title is
                            // shortened to the space left beside them.
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    for (mode, label, tip) in PREVIEW_MODES.iter().rev() {
                                        ui.selectable_value(&mut self.preview_mode, *mode, *label)
                                            .on_hover_text(*tip);
                                    }
                                    ui.with_layout(
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        title,
                                    );
                                },
                            );
                        });
                    } else {
                        title(ui);
                        ui.horizontal_wrapped(|ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                            for (mode, label, tip) in PREVIEW_MODES {
                                ui.selectable_value(&mut self.preview_mode, mode, label)
                                    .on_hover_text(tip);
                            }
                        });
                    }
                    if self.preview_mode == PreviewMode::Basic {
                        ui.horizontal_wrapped(|ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                            ui.selectable_value(&mut self.basic_dialect, None, "AUTO")
                                .on_hover_text(
                                    "guess: BASIC 7.0 for C128 programs, 3.5 for the C16 and \
                                     Plus/4, 4.0 for the PET, Simons' BASIC when its keywords \
                                     are used, otherwise V2",
                                );
                            for (d, label, tip) in BASIC_DIALECTS {
                                ui.selectable_value(&mut self.basic_dialect, Some(d), label)
                                    .on_hover_text(tip);
                            }
                        });
                    }
                    if self.preview_mode == PreviewMode::Pic {
                        ui.horizontal_wrapped(|ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                            ui.label("format");
                            let name = self.pic_format.map_or("AUTO", |f| f.name());
                            egui::ComboBox::from_id_salt("self.pic_format")
                                .selected_text(name)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.pic_format, None, "AUTO")
                                        .on_hover_text("go by the file's load address and size");
                                    for f in PicFormat::ALL {
                                        ui.selectable_value(
                                            &mut self.pic_format,
                                            Some(f),
                                            f.name(),
                                        );
                                    }
                                });
                        });
                    }
                    if self.preview_mode == PreviewMode::Gfx {
                        ui.horizontal_wrapped(|ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                            ui.selectable_value(&mut self.gfx_kind, GfxKind::Sprites, "SPRITES")
                                .on_hover_text("24×21 sprites, 64 bytes each");
                            ui.selectable_value(&mut self.gfx_kind, GfxKind::Chars, "CHARS")
                                .on_hover_text("8×8 characters, 8 bytes each");
                            ui.separator();
                            ui.selectable_value(&mut self.gfx_multi, false, "HIRES")
                                .on_hover_text("one bit per pixel");
                            ui.selectable_value(&mut self.gfx_multi, true, "MULTI")
                                .on_hover_text("multicolour: two bits per double-wide pixel");
                        });
                    }
                    // Hex lines never wrap (the pane is sized to fit them, with
                    // a horizontal scrollbar if the window is too narrow);
                    // PETSCII text and BASIC listings wrap at the pane's 40
                    // columns, like a C64 screen.
                    let hex = self.preview_mode == PreviewMode::Hex;
                    // A Find match to highlight in this file, and scroll to.
                    let mark = self
                        .find
                        .mark
                        .filter(|&(n, ..)| {
                            hex && find_live
                                && Some(n) == self.pane.selected
                                // Still the same file (the list can change).
                                && self.find.hits.iter().any(|h| {
                                    h.node == n
                                        && self.pane.nodes.get(n).is_some_and(|x| x.name == h.name)
                                })
                        })
                        .map(|(_, from, len)| (from, len));
                    // Hex dumps and disassembly don't wrap: they scroll sideways
                    // in a narrow pane rather than run past its edge.
                    let unwrapped = hex || self.preview_mode == PreviewMode::Dis;
                    let mut area =
                        egui::ScrollArea::new([unwrapped, true]).id_salt("preview_scroll");
                    if let Some((from, _)) = mark.filter(|_| self.find.scroll) {
                        let font = egui::TextStyle::Monospace.resolve(ui.style());
                        let row = ui.fonts(|f| f.row_height(&font));
                        let line = (from.min(PREVIEW_CAP) / 16) as f32;
                        area = area.vertical_scroll_offset(((line - 3.0) * row).max(0.0));
                        self.find.scroll = false;
                    }
                    area.show(ui, |ui| {
                        if preview.is_empty() {
                            ui.label(
                                egui::RichText::new("Select a file to preview its bytes.")
                                    .color(c64::text_dim()),
                            );
                        } else if let (PreviewMode::Gfx, Some((i, Ok(data), badge))) = (
                            self.preview_mode,
                            self.pane.selected.and_then(|i| {
                                self.pane
                                    .nodes
                                    .get(i)
                                    .map(|n| (i, n.data.as_ref(), &n.badge))
                            }),
                        ) {
                            gfx_ui(
                                ui,
                                &mut self.pane.gfx_cache,
                                i,
                                data,
                                badge,
                                self.gfx_kind,
                                self.gfx_multi,
                            );
                        } else if let (PreviewMode::Pic, Some((i, Ok(data)))) = (
                            self.preview_mode,
                            self.pane
                                .selected
                                .and_then(|i| self.pane.nodes.get(i).map(|n| (i, n.data.as_ref()))),
                        ) {
                            pic_ui(
                                ui,
                                &mut self.pane.pic_cache,
                                i,
                                data,
                                self.pic_format,
                                &mut self.screen_lower,
                                self.font_builtin,
                                &mut acts,
                            );
                        } else if self.preview_mode == PreviewMode::Dis {
                            let prg = self
                                .pane
                                .selected
                                .and_then(|i| self.pane.nodes.get(i))
                                .is_some_and(|n| {
                                    n.badge == "prg"
                                        && n.data
                                            .as_ref()
                                            .is_ok_and(|d| sector64::sid::parse_sid(d).is_err())
                                });
                            if prg {
                                ui.menu_button("Save as Source", |ui| {
                                    for asm in sector64::asm::Assembler::ALL {
                                        if ui.button(format!("for {}…", asm.name())).clicked() {
                                            acts.push(Act::SaveSource(asm));
                                            ui.close_menu();
                                        }
                                    }
                                })
                                .response
                                .on_hover_text(
                                    "this program as assembler source that builds back to \
                                     the same bytes",
                                );
                            }
                            let job = dis_layout(
                                &preview,
                                egui::TextStyle::Monospace.resolve(ui.style()),
                                ui.visuals().text_color(),
                            );
                            ui.add(egui::Label::new(job).extend());
                        } else if self.preview_mode == PreviewMode::Basic {
                            let job = basic_layout(
                                &preview,
                                egui::TextStyle::Monospace.resolve(ui.style()),
                                ui.visuals().text_color(),
                                ui.available_width(),
                            );
                            ui.add(egui::Label::new(job));
                        } else if let Some((from, len)) = mark {
                            let job = hex_marked_layout(
                                &preview,
                                from,
                                len,
                                egui::TextStyle::Monospace.resolve(ui.style()),
                                ui.visuals().text_color(),
                            );
                            ui.add(egui::Label::new(job).extend());
                        } else {
                            let label = egui::Label::new(egui::RichText::new(&preview).monospace());
                            ui.add(if hex { label.extend() } else { label.wrap() });
                        }
                    });
                });
        }

        let mut back_filter = std::mem::take(&mut self.back.filter);
        let mut back_rect = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            let mut focused = |ui: &mut egui::Ui, acts: &mut Vec<Act>| {
                self.tab_strip(ui, if self.focus_right { "right" } else { "left" }, acts);
                pane_ui(
                    ui,
                    &ic,
                    &self.pane,
                    &mut filter,
                    Some((&mut renaming, &mut rename_to, &mut rename_focus)),
                    if self.focus_right { "right" } else { "left" },
                    &self.recent,
                    self.dual && back_editable,
                    acts,
                )
            };
            if !self.dual {
                focused(ui, &mut acts);
                return;
            }
            // Two panes side by side, each framed; the focused one's
            // frame is bright.
            let mut focused = Some(focused);
            ui.columns(2, |cols| {
                for (k, col) in cols.iter_mut().enumerate() {
                    let is_focused = (k == 1) == self.focus_right;
                    let stroke = if is_focused {
                        c64::accent()
                    } else {
                        c64::well()
                    };
                    let r = egui::Frame::none()
                        .stroke(egui::Stroke::new(2.0, stroke))
                        .inner_margin(egui::Margin::same(4.0))
                        .show(col, |ui| {
                            ui.set_min_size(ui.available_size());
                            if is_focused {
                                if let Some(mut f) = focused.take() {
                                    f(ui, &mut acts);
                                }
                            } else {
                                let side = if k == 1 { "right" } else { "left" };
                                self.back_tab_strip(ui, side, &mut acts);
                                pane_ui(
                                    ui,
                                    &ic,
                                    &self.back,
                                    &mut back_filter,
                                    None,
                                    side,
                                    &self.recent,
                                    false,
                                    &mut acts,
                                );
                            }
                        });
                    if !is_focused {
                        back_rect = Some((r.response.rect, r.response.layer_id));
                    }
                }
            });
        });
        // A press anywhere in the other pane focuses it first, so the click,
        // menu or typing that follows acts on it.
        if let Some((rect, layer)) = back_rect {
            let pressed_in = ctx.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer.interact_pos().is_some_and(|p| rect.contains(p))
            }) && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| ctx.layer_id_at(p) == Some(layer));
            if pressed_in {
                acts.insert(0, Act::FocusOther);
            }
        }

        self.new_disk_window(ctx, &mut acts);
        self.disk_name_window(ctx, &mut acts, is_disk);
        self.drop_stale_dialogs();
        self.file_props_window(ctx, &mut acts, editable);
        self.name_chars_window(ctx, &mut acts, is_disk);
        // Esc closes the window in front, one per press. The New Disk and
        // Disk Name dialogs above have already taken Esc if open.
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if esc && !self.esc_closes_front_window() {
            self.esc_leaves_full_screen(ctx);
        }

        self.undelete_window(ctx, &mut acts);
        self.validation_window(ctx, &mut acts);
        self.health_window(ctx);
        self.identify_window(ctx);
        self.export_window(ctx);
        self.ultimate_window(ctx);
        self.collection_window(ctx, &mut acts);
        self.poll_vice(ctx);
        self.gallery_window(ctx, &mut acts);
        self.help_window(ctx);
        self.map_window(ctx, &mut acts, sel_now);
        self.sector_window(ctx, &mut acts, sel_now);
        self.hex_window(ctx, &mut acts, &mut hex);
        self.find_window(ctx, &mut acts);
        self.compare_window(ctx, &mut acts);
        self.basic_window(ctx, &mut acts, editable, is_archive, sel_now);
        if self.asking.is_none() {
            self.drive_poll(Some(ctx));
        }
        self.drive_window_ui(ctx);
        self.settings_window(ctx, &mut acts);
        self.update_windows(ctx);
        self.unsaved_window(ctx, &mut hex);

        // Drag-and-drop. With an editable disk or a new archive open, dropped
        // host files are added to it; otherwise each is opened as a disk image
        // or archive, in a tab.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        // In self.dual-pane view they go to the pane they were dropped on.
        let mut drop_editable = editable;
        if let (false, Some((rect, _))) = (dropped.is_empty(), back_rect) {
            if ctx
                .input(|i| i.pointer.hover_pos())
                .is_some_and(|p| rect.contains(p))
            {
                acts.push(Act::FocusOther);
                drop_editable = back_editable;
            }
        }
        if drop_editable && !dropped.is_empty() {
            acts.push(Act::AddPaths(dropped));
        } else if !dropped.is_empty() {
            acts.push(Act::OpenFiles(dropped));
        }

        // Keyboard shortcuts. Single-key actions are suppressed while a text
        // field has focus; Ctrl combos always apply.
        // Single keys wait while the Name Characters dialog has the
        // keyboard, or while a file is opening.
        let mut quit_key = false;
        let typing =
            ctx.wants_keyboard_input() || self.name_edit.is_some() || self.loading.is_some();
        let n = self.pane.nodes.len();
        let sel_name = sel_now
            .and_then(|s| self.pane.nodes.get(s))
            .map(|x| x.name.clone());
        let order = self.pane.sorted_order(&filter);
        // Ctrl+Tab goes through this pane's tabs (Ctrl on a Mac too, as its
        // Cmd+Tab changes programs), and so do Ctrl+PageDown and PageUp.
        let step = ctx.input(|i| {
            let tab = i.modifiers.ctrl && i.key_pressed(egui::Key::Tab);
            let next = tab && !i.modifiers.shift
                || i.modifiers.command && i.key_pressed(egui::Key::PageDown);
            let last =
                tab && i.modifiers.shift || i.modifiers.command && i.key_pressed(egui::Key::PageUp);
            (next || last).then_some(next)
        });
        // Not while a question or a dialog is about the tab that's showing.
        let tabs_held = self.confirm.is_some()
            || self.loading.is_some()
            || self.show_new_disk
            || self.show_disk_name
            || self.name_edit.is_some()
            || self.file_props.is_some();
        if let Some(right) = step.filter(|_| !tabs_held) {
            acts.push(Act::StepTab(right));
        }
        if tab_switch {
            acts.push(Act::FocusOther);
        }
        if tab_switch || step.is_some() {
            // Tab also moves egui's keyboard focus to the next widget; undo
            // that so the keys keep working on the list.
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        ctx.input(|i| {
            if i.modifiers.command && i.key_pressed(egui::Key::O) {
                acts.push(Act::OpenDialog);
            }
            if i.modifiers.command && i.key_pressed(egui::Key::T) && !tabs_held {
                acts.push(Act::NewTab);
            }
            // (In a text field Ctrl+W deletes the word before the cursor.)
            if i.modifiers.command
                && i.key_pressed(egui::Key::W)
                && can_close
                && !tabs_held
                && !typing
            {
                acts.push(Act::CloseThisTab);
            }
            if i.modifiers.command && i.key_pressed(egui::Key::N) {
                self.show_new_disk = true;
            }
            if i.modifiers.command && i.key_pressed(egui::Key::Comma) {
                self.windows.set(Win::Settings, true);
            }
            if i.modifiers.command && i.key_pressed(egui::Key::S) && is_disk {
                acts.push(Act::Save);
            }
            if i.modifiers.command && i.key_pressed(egui::Key::G) {
                acts.push(Act::ToggleGallery);
            }
            if i.modifiers.command && i.key_pressed(egui::Key::M) && has_map {
                self.windows.set(Win::Map, !self.windows.is_open(Win::Map));
            }
            if i.modifiers.command && i.key_pressed(egui::Key::E) && has_map {
                self.windows
                    .set(Win::Sector, !self.windows.is_open(Win::Sector));
            }
            // In the BASIC editor, Ctrl+F is its own Find, and F3 the next
            // match.
            let in_basic = self.windows.is_open(Win::Basic) && self.basic.typing;
            if i.modifiers.command && i.key_pressed(egui::Key::F) {
                if in_basic {
                    self.basic.focus_find = true;
                } else {
                    self.windows
                        .set(Win::Find, !self.windows.is_open(Win::Find));
                }
            }
            if in_basic && i.key_pressed(egui::Key::F3) {
                self.basic.find_next();
            }
            if i.modifiers.command && i.key_pressed(egui::Key::H) {
                if self.windows.is_open(Win::Hex) {
                    self.windows.set(Win::Hex, false);
                } else if can_hex {
                    acts.push(Act::HexEdit);
                }
            }
            if i.modifiers.command && i.key_pressed(egui::Key::D) && can_compare {
                self.windows
                    .set(Win::Compare, !self.windows.is_open(Win::Compare));
            }
            if i.modifiers.command && i.key_pressed(egui::Key::B) {
                self.windows
                    .set(Win::Basic, !self.windows.is_open(Win::Basic));
            }
            // Ctrl+K opened the Copy window, which Dual Panes replaced.
            if i.modifiers.command && i.key_pressed(egui::Key::K) {
                self.toggle_dual();
            }
            if i.modifiers.command && i.key_pressed(egui::Key::L) && is_disk {
                acts.push(if i.modifiers.shift {
                    Act::ToggleLock
                } else {
                    Act::Validate
                });
            }
            if i.modifiers.command && i.key_pressed(egui::Key::R) && can_run {
                acts.push(Act::RunVice);
            }
            if self.dual && i.key_pressed(egui::Key::F5) {
                acts.push(Act::CopyToPane);
            }
            if i.modifiers.command && i.key_pressed(egui::Key::P) {
                self.toggle_preview();
            }
            // A Mac's application menu handles Cmd+Q itself. The window
            // closes after this closure: `ctx.input` holds the context's
            // lock, and sending a command from inside it never returns.
            if !cfg!(target_os = "macos") && i.modifiers.command && i.key_pressed(egui::Key::Q) {
                quit_key = true;
            }
            if i.key_pressed(egui::Key::F1) {
                if self.windows.is_open(Win::Help) && self.help_page == HelpPage::Manual {
                    self.windows.set(Win::Help, false);
                } else {
                    self.help_page = HelpPage::Manual;
                    self.windows.set(Win::Help, true);
                }
            }
            if !typing {
                // Undo / redo (text fields keep Ctrl+Z for their own text).
                if i.modifiers.command && i.key_pressed(egui::Key::Z) {
                    acts.push(if i.modifiers.shift {
                        Act::Redo
                    } else {
                        Act::Undo
                    });
                }
                if i.modifiers.command && i.key_pressed(egui::Key::Y) {
                    acts.push(Act::Redo);
                }
                // Text fields keep Ctrl+A for selecting their own text.
                if i.modifiers.command && i.key_pressed(egui::Key::A) && n > 0 {
                    acts.push(Act::SelectAll);
                }
                if i.key_pressed(egui::Key::Enter)
                    && !enter_in_field
                    && (sel_extractable || sel_dir)
                {
                    acts.push(Act::Activate);
                }
                // Up out of a CMD subdirectory: Backspace (on a Mac, whose
                // Backspace deletes, Cmd+Up).
                let up = if cfg!(target_os = "macos") {
                    i.modifiers.command && i.key_pressed(egui::Key::ArrowUp)
                } else {
                    !i.modifiers.any() && i.key_pressed(egui::Key::Backspace)
                };
                if up && in_subdir {
                    acts.push(Act::UpDirectory);
                }
                // A Mac's "delete" key is Backspace.
                let delete = i.key_pressed(egui::Key::Delete)
                    || cfg!(target_os = "macos") && i.key_pressed(egui::Key::Backspace);
                if delete && editable && has_sel {
                    acts.push(Act::Delete);
                }
                // F2: rename the selected row in place.
                if i.key_pressed(egui::Key::F2) && editable && has_sel {
                    renaming = sel_now;
                    rename_to = sel_name.clone().unwrap_or_default();
                    rename_focus = true;
                }
                // Arrow keys move through the current display order.
                // The filter can hide rows, so clamp to what's shown.
                // With Alt they move the selected file through the directory.
                // With Ctrl (Cmd on a Mac) they're something else: Cmd+Up
                // goes up out of a CMD subdirectory.
                let arrow =
                    i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp);
                if arrow && !i.modifiers.command {
                    let down = i.key_pressed(egui::Key::ArrowDown);
                    if i.modifiers.alt {
                        if editable && has_sel && in_dir_order {
                            acts.push(Act::MoveEntry(down));
                        }
                    } else if let Some(p) = step_in_order(&order, sel_now, down) {
                        acts.push(Act::Select(order[p]));
                    }
                }
            }
        });
        if quit_key {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // A file opening in the background: after a moment (so quick opens
        // don't flash), cover the window with its progress and a Cancel, so
        // nothing is changed under it.
        if let Some(l) = &self.loading {
            let shown = l.started.elapsed() >= std::time::Duration::from_millis(150);
            if shown && loading_ui(ctx, l) {
                acts.push(Act::CancelLoading);
            }
        }

        // Write edited strings back, then apply actions.
        self.back.filter = back_filter;
        // Unless a window's button has closed that tab.
        if self.pane.id == shown {
            self.pane.filter = filter;
            self.pane.rename_to = rename_to;
            self.pane.renaming = renaming;
            self.pane.rename_focus = rename_focus;
        }
        // Closed, the editor keeps unwritten edits for next time; with none,
        // it lets the file go.
        self.hex = hex.filter(|h| self.windows.is_open(Win::Hex) || h.modified());
        if self.windows.is_open(Win::Find) && !find_was_open {
            self.find.focus = true;
        }
        if !self.windows.is_open(Win::Compare) {
            self.compare_bytes = None;
        }
        for act in acts {
            self.apply(act);
        }

        // Surface any new status line as a transient toast, then draw the stack.
        let now = ctx.input(|i| i.time);
        self.pump_toasts(now);
        self.show_toasts(ctx);
        if self.asking.is_some() {
            self.asking_ui(ctx);
        }
        self.note_esc_taken(ctx);
        self.fit_window(ctx);
    }
}

/// The key that goes up out of a CMD subdirectory, as the View menu shows it.
fn up_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd+Up"
    } else {
        "Backspace"
    }
}
