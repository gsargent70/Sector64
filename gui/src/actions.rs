//! `App::apply` and the operations it runs (open, save, add, rename, undo, extract…).

use crate::*;

impl App {
    /// `initial` is the files from the command line: two open side by side
    /// in dual-pane view, more each in a tab.
    pub(crate) fn new(initial: &[String], storage: Option<&dyn eframe::Storage>) -> Self {
        let mut app = App {
            new_name: "blank".into(),
            new_id: "01".into(),
            #[cfg(debug_assertions)]
            debug: debug_hooks::DebugHooks::from_env(),
            ..Default::default()
        };
        // Restore the remembered output folder (window geometry is restored by
        // eframe itself).
        if let Some(s) = storage {
            app.restore_window_size(s);
            if let Some(dir) = eframe::get_value::<String>(s, "out_dir") {
                app.out_dir = dir;
            }
            if let Some(dual) = eframe::get_value::<bool>(s, "dual_pane") {
                app.dual = dual;
            }
            if let Some(on) = eframe::get_value::<bool>(s, one_copy::SETTING) {
                app.separate_windows = on;
            }
            // The editor's program is kept, so quitting never loses it.
            if let Some((text, name, dialect, load, modified)) =
                eframe::get_value::<(String, String, u8, Option<u16>, bool)>(s, "basic_editor")
            {
                app.basic = BasicEditor {
                    text,
                    name,
                    dialect: restored_dialect(dialect),
                    load,
                    modified,
                    tail: restored_tail(eframe::get_value(s, "basic_tail").flatten()),
                    ..Default::default()
                };
            }
            if let Some(dir) = eframe::get_value::<String>(s, "vice_dir") {
                app.vice_dir = dir;
            }
            if let Some(on) = eframe::get_value::<bool>(s, "vice_each_new") {
                app.vice_each_new = on;
            }
            if let Some(p) = eframe::get_value::<String>(s, "dat_path") {
                app.dat_path = p;
            }
            if let Some(x) = eframe::get_value(s, "export") {
                app.export.restore(x);
            }
            if let Some(x) = eframe::get_value(s, "ultimate") {
                app.ultimate.restore(x);
            }
            if let Some(u) = eframe::get_value::<u8>(s, "drive_unit") {
                if drive::UNITS.contains(&u) {
                    app.drive.unit = u;
                }
            }
            if let Some(dir) = eframe::get_value::<String>(s, "drive_dir") {
                app.drive.dir = dir;
            }
            if let Some(keep) = eframe::get_value(s, "drive_keep_nib") {
                app.drive.keep_nib = keep;
            }
            if let Some(show) = eframe::get_value(s, "drive_output") {
                app.drive.show_output = show;
            }
            // The look (APP-33); without them, a new install's.
            if let Some(z) = eframe::get_value::<f32>(s, "text_size") {
                app.text_size = settings_ui::TextSize::from_saved(z);
            }
            if let Some(p) = eframe::get_value::<bool>(s, "preview_pane") {
                app.show_preview = p;
            }
            if let Some(h) = eframe::get_value::<bool>(s, "hide_toolbar") {
                app.hide_toolbar = h;
            }
            if let Some(b) = eframe::get_value::<bool>(s, "builtin_font") {
                app.builtin_font = b;
            }
            if let Some(r) = eframe::get_value::<bool>(s, "regular_font") {
                app.regular_font = r;
            }
            if let Some(t) = eframe::get_value::<String>(s, "theme")
                .as_deref()
                .and_then(Theme::from_name)
            {
                app.theme = t;
            }
            app.restore_grown(eframe::get_value(s, "window_grown").flatten());
            if let Some(Some((name, colors))) =
                eframe::get_value::<Option<(String, palette::Rgb16)>>(s, "palette")
            {
                app.palette = Some(palette::Palette { name, colors });
            }
            if let Some(m) = eframe::get_value::<String>(s, "preview_mode")
                .as_deref()
                .and_then(PreviewMode::from_name)
            {
                app.preview_mode = m;
            }
            if let Some(list) = eframe::get_value::<Vec<String>>(s, "recent_files") {
                app.recent = list;
                app.recent.truncate(RECENT_MAX);
            }
        }
        app.init_updates(storage);
        outside::clear_old_folders();
        match initial {
            [] => {}
            [p] => app.open(Path::new(p)),
            [left, right] => {
                app.open(Path::new(left));
                app.dual = true;
                app.apply(Act::FocusOther);
                app.open(Path::new(right));
                app.apply(Act::FocusOther);
            }
            many => app.open_files(many.iter().map(PathBuf::from).collect()),
        }
        app
    }

    /// Open `path` in this pane now, on this thread.
    pub(crate) fn open(&mut self, path: &Path) {
        let opened = open_path(path);
        self.finish_open(path, opened);
    }

    /// Open `path` in this pane in the background: read and decode it on
    /// another thread while the window shows its progress, and put it in
    /// a tab of the pane when it's done (`poll_loading`). Opening another
    /// file first drops this one.
    pub(crate) fn start_open(&mut self, path: PathBuf, note: Option<String>) {
        // A folder (dropped, or picked for File > New > Disk from Folder)
        // becomes a new disk of its files.
        if path.is_dir() {
            self.disk_from_folder(&path);
            return;
        }
        let read = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let (tx, rx) = std::sync::mpsc::channel();
        let (p, counter) = (path.clone(), read.clone());
        std::thread::spawn(move || {
            // The receiver may be gone (cancelled); then nobody's waiting.
            let _ = tx.send(open_path_counted(&p, &counter));
        });
        let shown = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy();
        self.status = format!("Loading {shown}…");
        self.loading = Some(Loading {
            path,
            rx,
            read,
            size,
            started: std::time::Instant::now(),
            right: self.focus_right,
            note,
        });
    }

    /// Put a finished background load in the pane it was meant for. Returns
    /// whether a load is still running.
    pub(crate) fn poll_loading(&mut self) -> bool {
        let Some(l) = &self.loading else {
            return false;
        };
        let opened = match l.rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("the loader stopped before it finished".to_string())
            }
        };
        let l = self.loading.take().expect("checked above");
        // In dual view the focus may have moved to the other pane meanwhile.
        let swap = self.dual && self.focus_right != l.right;
        let right = self.focus_right;
        if swap {
            self.swap_sides();
        }
        self.finish_open(&l.path, opened);
        self.pick_from_collection(&l.path);
        if let Some(note) = l.note.filter(|_| !self.status.starts_with("Error")) {
            self.status = format!("{} {note}", self.status);
        }
        if swap && self.focus_right == right {
            self.swap_sides();
        } else if swap {
            // It was open in the focused pane already, which is back.
            self.focus_right = right;
        }
        self.count_opened();
        self.open_next();
        self.loading.is_some()
    }

    /// Enter or a double-click: a CMD subdirectory opens in the pane; in a
    /// ZIP's listing, a disk image or archive member opens in a tab;
    /// anything else is extracted.
    pub(crate) fn activate(&mut self) {
        if let (Some(i), Some(ed)) = (self.pane.selected, &mut self.pane.disk) {
            let entry = ed.disk.directory().ok().and_then(|d| d.into_iter().nth(i));
            if let Some(e) = entry.filter(|e| ed.disk.is_subdirectory(e)) {
                match ed.disk.enter_subdirectory(&e) {
                    Ok(()) => {
                        let path = ed.disk.current_path().join("/");
                        self.show_directory_change();
                        self.status = format!("In /{path}");
                    }
                    Err(err) => self.status = format!("Cannot open \"{}\": {err}", e.name),
                }
                return;
            }
        }
        let member = self
            .pane
            .selected
            .filter(|_| self.pane.zip_listing && self.pane.marked.len() <= 1)
            .and_then(|i| self.pane.nodes.get(i))
            .filter(|n| sector64::listing::opens(&n.name));
        let (Some(node), Some(zip)) = (member, self.pane.opened_path.clone()) else {
            self.extract_selected();
            return;
        };
        let data = match &node.data {
            Ok(d) => d.clone(),
            Err(e) => {
                self.status = format!("Cannot open \"{}\": {e}", node.name);
                return;
            }
        };
        let zip = PathBuf::from(zip);
        let zip_name = zip
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let member = node.name.clone();
        let opened = open_member(&member, data, &zip_name);
        self.finish_open_as(&zip, Some(&member), opened);
    }

    /// Up out of the CMD subdirectory the pane shows, selecting the one it
    /// came out of.
    pub(crate) fn up_directory(&mut self) {
        let Some(ed) = &mut self.pane.disk else {
            return;
        };
        let left = ed.disk.current_path().pop();
        if !ed.disk.leave_subdirectory() {
            return;
        }
        let path = ed.disk.current_path().join("/");
        self.show_directory_change();
        self.pane.selected = left.and_then(|name| {
            self.pane
                .nodes
                .iter()
                .position(|n| n.badge == "dir" && n.name == name)
        });
        self.status = format!("In /{path}");
    }

    /// The pane's disk shows another directory: list it afresh.
    fn show_directory_change(&mut self) {
        self.pane.selected = None;
        self.pane.marked.clear();
        self.pane.renaming = None;
        self.pane.refresh();
    }

    /// Put a new disk in a tab, made of `dir`'s files, in name order,
    /// typed by their names as Add Files types them: a D64, or a D81 when
    /// they don't fit on one. Unsaved, named after the folder.
    pub(crate) fn disk_from_folder(&mut self, dir: &Path) {
        use sector64::build::{build, folder_manifest};
        use sector64::convert::Target;
        let (paths, skipped) = folder_files(dir);
        let names: Vec<String> = paths
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        let folder = dir
            .file_name()
            .map_or_else(|| "DISK".into(), |n| n.to_string_lossy().into_owned());
        let m = folder_manifest(&folder, &names);
        let made = build(&m, Target::D64, &folder, |p| std::fs::read(dir.join(p)))
            .map(|b| (b, "D64"))
            .or_else(|_| {
                build(&m, Target::D81, &folder, |p| std::fs::read(dir.join(p))).map(|b| (b, "D81"))
            });
        match made {
            Ok((built, kind)) => {
                self.empty_tab();
                self.pane.open_error = None;
                self.sector_reload();
                self.pane.clear_history();
                self.pane.read_only_disk = false;
                self.pane.ro_disk = None;
                self.pane.archive = None;
                self.pane.disk = Some(EditDisk {
                    disk: built.disk,
                    path: None,
                    dirty: true,
                });
                self.pane.selected = None;
                self.pane.refresh();
                self.pane.opened_path = None;
                let left = if skipped > 0 {
                    format!("; {skipped} folder(s) inside left out")
                } else {
                    String::new()
                };
                self.status = format!(
                    "Made a {kind} of \"{folder}\": {} file(s) (unsaved; Save As… to keep it){left}",
                    built.files.len()
                );
            }
            Err(e) => self.status = format!("Cannot make a disk of \"{folder}\": {e}"),
        }
    }

    /// Save the open disk's directory, as a C64 lists it, to `path`: a
    /// picture in the C64 font, the PETSCII bytes, or text.
    pub(crate) fn export_directory(&mut self, kind: DirExport, path: &Path) {
        let Some(ed) = &self.pane.disk else {
            self.status = "Open a disk image to export its directory".into();
            return;
        };
        let lines = match sector64::dirlisting::c64_listing(&ed.disk) {
            Ok(l) => l,
            Err(e) => {
                self.status = format!("Can't list the directory: {e}");
                return;
            }
        };
        let bytes = match kind {
            DirExport::Petscii => sector64::dirlisting::to_petscii(&lines),
            DirExport::Text => {
                // As the screen shows it, in capitals; reverse video has no
                // text form, and anything else comes out as petscii_to_text
                // gives it ({$xx} for graphics).
                let mut text = String::new();
                for l in &lines {
                    for &b in &l.chars {
                        match b {
                            0x20..=0x5B | 0x5D => text.push(char::from(b)),
                            _ => text.push_str(&sector64::petscii::petscii_to_text(&[b])),
                        }
                    }
                    text.push('\n');
                }
                text.into_bytes()
            }
            DirExport::Png => {
                match crate::dirpng::directory_png(&c64_font_bytes(self.font_builtin), &lines, 2) {
                    Ok(b) => b,
                    Err(e) => {
                        self.status = format!("Can't draw the directory: {e}");
                        return;
                    }
                }
            }
        };
        match savefile::save(path, bytes) {
            Ok(()) => self.status = format!("Exported the directory to {}", path.display()),
            Err(e) => self.status = format!("Export failed: {e}"),
        }
    }

    /// Stop waiting for a background load; the pane stays as it was.
    pub(crate) fn cancel_loading(&mut self) {
        self.opening = OpenQueue::default();
        if let Some(l) = self.loading.take() {
            let shown = l
                .path
                .file_name()
                .unwrap_or(l.path.as_os_str())
                .to_string_lossy();
            self.status = format!("Stopped opening {shown}");
        }
    }

    /// Put an opened (or failed) file in this pane, in a tab of its own. A
    /// file that fails leaves the tabs as they were; in an empty pane, the
    /// reason also shows in the middle.
    pub(crate) fn finish_open(&mut self, path: &Path, opened: Result<Opened, String>) {
        self.finish_open_as(path, None, opened);
    }

    /// [`App::finish_open`], for `member` of the ZIP at `path`.
    fn finish_open_as(
        &mut self,
        path: &Path,
        member: Option<&str>,
        opened: Result<Opened, String>,
    ) {
        let opened = match opened {
            Ok(o) => o,
            Err(e) => {
                self.status = format!("Error: {e}");
                self.pane.open_error = Some(e);
                return;
            }
        };
        if !self.tab_for(path, member, &opened) {
            return;
        }
        self.pane.member = member.map(str::to_string);
        self.pane.clear_history();
        self.sector_reload();
        self.pane.nodes.clear();
        self.pane.selected = None;
        self.pane.filter.clear();
        self.pane.disk = None;
        self.pane.archive = None;
        self.pane.read_only_disk = false;
        self.pane.ro_disk = None;
        self.pane.title.clear();
        self.pane.forget_derived();
        self.validation.clear();
        self.pane.zip_listing = false;
        self.pane.open_error = None;
        match opened {
            Opened::Disk(disk) => {
                self.pane.disk = Some(EditDisk {
                    disk,
                    path: Some(path.to_path_buf()),
                    dirty: false,
                });
                self.pane.refresh();
                self.after_open(path);
            }
            Opened::ZipList(title, nodes) => {
                self.pane.title = title;
                self.pane.nodes = nodes;
                self.pane.zip_listing = true;
                self.after_open(path);
            }
            Opened::List(title, nodes) => {
                self.pane.title = title;
                self.pane.nodes = nodes;
                self.after_open(path);
            }
            Opened::ReadOnlyDisk(title, nodes, disk) => {
                self.pane.title = title;
                self.pane.nodes = nodes;
                self.pane.read_only_disk = true;
                self.pane.ro_disk = Some(disk);
                self.after_open(path);
            }
        }
    }

    pub(crate) fn after_open(&mut self, path: &Path) {
        if self.out_dir.is_empty() {
            if let Some(parent) = path.parent() {
                self.out_dir = parent.display().to_string();
            }
        }
        self.pane.opened_path = Some(path.display().to_string());
        remember_recent(&mut self.recent, path);
        // Select the first entry so the preview pane shows something at once.
        self.pane.selected = (!self.pane.nodes.is_empty()).then_some(0);
        let n = self.pane.nodes.len();
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        // The count first: a long name runs off the end of the line.
        let files = if n == 1 { "file" } else { "files" };
        self.status = format!("{n} {files} in {name}");
    }

    /// Show or hide the preview pane. It takes the other pane's place, so
    /// showing it ends Dual Panes.
    pub(crate) fn toggle_preview(&mut self) {
        self.show_preview = !self.show_preview;
        if self.show_preview {
            self.dual = false;
        }
    }

    /// Turn Dual Panes on or off; on hides the preview pane.
    pub(crate) fn toggle_dual(&mut self) {
        self.dual = !self.dual;
        if self.dual {
            self.show_preview = false;
        }
    }

    pub(crate) fn apply(&mut self, act: Act) {
        // These show another disk, and unwritten block edits would go.
        let leaves = match &act {
            Act::ShowTab(i) => *i != self.tabs.at,
            Act::CloseTab(i) => *i == self.tabs.at,
            Act::StepTab(_) => self.tabs.count() > 1,
            Act::NewTab
            | Act::CloseThisTab
            | Act::Create
            | Act::NewArchive
            | Act::DiskFromFolder
            | Act::OpenRecent(_) => true,
            _ => false,
        };
        if leaves && self.block_edits_wait() {
            return;
        }
        match act {
            Act::NewDiskDialog => self.show_new_disk = true,
            Act::OpenDialog => {
                let dlg = open_dialog(
                    "Commodore disks & archives",
                    &[
                        "d64", "d71", "d81", "d80", "d82", "x64", "g64", "nib", "nbz", "d2m",
                        "d1m", "d4m", "dhd", "arc", "sda", "lha", "lzh", "sfx", "lbr", "t64",
                        "lnx", "wr3", "p00", "sid", "zip", "tap", "crt",
                    ],
                );
                self.ask_many(Pick::Files, dlg, |app, paths| app.open_files(paths));
            }
            Act::Select(i) => {
                self.pane.selected = Some(i);
                self.pane.marked.clear();
            }
            Act::SelectAll => {
                let order = self.pane.sorted_order(&self.pane.filter);
                self.pane.marked = order.iter().copied().collect();
                if !self
                    .pane
                    .selected
                    .is_some_and(|s| self.pane.marked.contains(&s))
                {
                    self.pane.selected = order.first().copied();
                }
                self.status = format!("Selected {} file(s)", order.len());
            }
            Act::ToggleMark(i) => {
                if !self.pane.marked.insert(i) {
                    self.pane.marked.remove(&i);
                }
                self.pane.selected = Some(i);
            }
            Act::MarkRange(i) => {
                // Range in display order, so Shift-click follows what's shown.
                let order = self.pane.sorted_order(&self.pane.filter.clone());
                let anchor = self.pane.selected.unwrap_or(i);
                let pa = order.iter().position(|&x| x == anchor);
                let pi = order.iter().position(|&x| x == i);
                if let (Some(pa), Some(pi)) = (pa, pi) {
                    for &node in &order[pa.min(pi)..=pa.max(pi)] {
                        self.pane.marked.insert(node);
                    }
                }
                self.pane.selected = Some(i);
            }
            Act::PickOutDir => {
                self.ask(Pick::Folder, rfd::FileDialog::new(), |app, d| {
                    app.out_dir = d.display().to_string();
                });
            }
            Act::CopiedPath => self.status = "Copied path to clipboard".into(),
            Act::DiskFromFolder => {
                self.ask(Pick::Folder, rfd::FileDialog::new(), |app, d| {
                    app.disk_from_folder(&d);
                });
            }
            Act::OpenFiles(paths) => self.open_files(paths),
            Act::NewTab => self.empty_tab(),
            Act::ShowTab(i) => self.show_tab(i),
            Act::CloseTab(i) => self.close_tab(i),
            Act::CloseThisTab => self.close_tab(self.tabs.at),
            Act::StepTab(right) => self.step_tab(right),
            Act::OpenRecent(p) => {
                if !p.exists() {
                    // Just the name: a full path would push the message
                    // off the end of the status line.
                    let shown = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
                    self.status =
                        format!("Error: {shown} no longer exists (removed from recent files)");
                    self.recent.retain(|r| Path::new(r) != p);
                } else {
                    self.start_open(p, None);
                }
            }
            Act::FocusOther => {
                if self.dual {
                    self.focus_other();
                }
            }
            Act::StartRename(i) => {
                if let Some(node) = self.pane.nodes.get(i) {
                    self.pane.rename_to = node.name.clone();
                    self.pane.renaming = Some(i);
                    self.pane.rename_focus = true;
                }
            }
            Act::CopyToPane => self.copy_to_pane(),
            Act::CopyMissing(to_right) => self.copy_missing(to_right),
            Act::SectorOpen(t, s) => {
                let src = self.sector_source();
                if let Some(disk) = self.pane.map_disk() {
                    if self.sector.modified() {
                        self.status = "Write or revert the Sector Editor's changes first".into();
                    } else {
                        self.sector.jump(disk, t, s);
                        self.sector.source = src;
                        self.windows.set(Win::Sector, true);
                    }
                }
            }
            Act::SectorWrite => self.sector_write(),
            Act::HexEdit => self.hex_edit(),
            Act::HexWrite => self.hex_write(),
            Act::BamSet(t, s, used) => self.bam_set(t, s, used),
            Act::Find => self.run_find(),
            Act::FindShow(node, offset) => self.find_show(node, offset),
            Act::CompareSelect(l, r) => {
                let (left, right) = if self.focus_right {
                    (&mut self.back, &mut self.pane)
                } else {
                    (&mut self.pane, &mut self.back)
                };
                for (pane, i) in [(left, l), (right, r)] {
                    pane.marked.clear();
                    if i.is_some() {
                        pane.selected = i;
                    }
                }
            }
            Act::Undo => self.undo(),
            Act::Redo => self.redo(),
            Act::ClearRecent => {
                self.recent.clear();
                self.status = "Cleared the recent-files list".into();
            }
            Act::Sort(key) => self.pane.cycle_sort(key),
            Act::Partition(n) => self.show_partition(n),
            Act::ExtractSelected => self.extract_selected(),
            Act::ExtractAll => self.extract_all(),
            Act::Create => self.create_disk(),
            Act::AddFile => {
                self.ask_many(Pick::Files, rfd::FileDialog::new(), |app, paths| {
                    app.add_paths(&paths);
                });
            }
            Act::AddPaths(paths) => self.add_paths(&paths),
            Act::MoveEntry(down) => self.move_entry(down),
            Act::ToggleLock => self.toggle_lock(),
            Act::AddSeparator => self.add_separator(),
            Act::AddBootMenu => self.add_boot_menu(),
            Act::CancelLoading => self.cancel_loading(),
            Act::ExtractText => self.extract_text(),
            Act::ExportDirectory(kind) => {
                let ext = match kind {
                    DirExport::Png => "png",
                    DirExport::Petscii => "seq",
                    DirExport::Text => "txt",
                };
                let name = self
                    .pane
                    .disk
                    .as_ref()
                    .and_then(|ed| ed.disk.header().ok())
                    .map_or_else(|| "disk".to_string(), |h| sanitize(&h.name.to_lowercase()));
                let dlg = rfd::FileDialog::new()
                    .add_filter(ext, &[ext])
                    .set_file_name(format!("{name}-directory.{ext}"));
                self.ask(Pick::Save, dlg, move |app, path| {
                    app.export_directory(kind, &path);
                });
            }
            Act::SaveSource(asm) => {
                let name = self
                    .pane
                    .selected
                    .and_then(|i| self.pane.nodes.get(i))
                    .map_or_else(
                        || "program".to_string(),
                        |n| sanitize(&n.name.to_lowercase()),
                    );
                let dlg = rfd::FileDialog::new()
                    .add_filter("assembler source", &["asm", "s"])
                    .set_file_name(format!("{name}.asm"));
                self.ask(Pick::Save, dlg, move |app, path| {
                    app.save_source(&path, asm)
                });
            }
            Act::SaveScreenPetscii => {
                let name = self
                    .pane
                    .selected
                    .and_then(|i| self.pane.nodes.get(i))
                    .map_or_else(
                        || "screen".to_string(),
                        |n| sanitize(&n.name.to_lowercase()),
                    );
                let dlg = rfd::FileDialog::new()
                    .add_filter("seq", &["seq"])
                    .set_file_name(format!("{name}.seq"));
                self.ask(Pick::Save, dlg, |app, path| app.save_screen_petscii(&path));
            }
            Act::Undelete(n) => {
                let ft = match self.undelete_type {
                    1 => FileType::Seq,
                    2 => FileType::Usr,
                    _ => FileType::Prg,
                };
                let name = self
                    .pane
                    .disk
                    .as_ref()
                    .and_then(|e| e.disk.scratched().ok()?.get(n).map(|s| s.name.clone()))
                    .unwrap_or_default();
                let done = format!("Undeleted \"{name}\" as {}", ft.mnemonic().to_uppercase());
                self.edit_disk(|d| d.undelete(n, ft).map(|()| ((), done)));
            }
            Act::Activate => self.activate(),
            Act::UpDirectory => self.up_directory(),
            Act::OpenDiskName => {
                if let Some(h) = self.pane.disk.as_ref().and_then(|e| e.disk.header().ok()) {
                    self.disk_name = h.name;
                    self.disk_id = h.id;
                    self.show_disk_name = true;
                }
            }
            Act::SetHeader => self.set_header(),
            Act::OpenFileProps => {
                let props = self.pane.selected.and_then(|i| {
                    let node = self.pane.nodes.get(i)?;
                    let data = node.data.as_ref().ok()?;
                    let ft = match (&self.pane.disk, &self.pane.archive) {
                        (Some(ed), _) => ed.disk.directory().ok()?.get(i)?.file_type,
                        (None, Some(stage)) => stage.get(i)?.file_type,
                        _ => return None,
                    };
                    Some(FileProps::new(i, &node.name, ft, data))
                });
                match props {
                    Some(p) => {
                        self.dialog_list = (self.pane.id, self.pane.list);
                        self.file_props = Some(p);
                    }
                    None => self.status = "Select a file on a disk or new archive first".into(),
                }
            }
            Act::SetFileProps => self.set_file_props(),
            Act::OpenNameChars => {
                let entry = self.pane.selected.and_then(|i| {
                    let d = &self.pane.disk.as_ref()?.disk;
                    Some((i, d.directory().ok()?.get(i)?.name_raw))
                });
                match entry {
                    Some((i, raw)) => {
                        self.dialog_list = (self.pane.id, self.pane.list);
                        self.name_edit = Some(NameEdit::new(i, raw));
                    }
                    None => self.status = "Select a file on a disk first".into(),
                }
            }
            Act::SetNameRaw => {
                self.drop_stale_dialogs();
                if let Some(ed) = self.name_edit.take() {
                    let (i, raw) = (ed.index, ed.raw());
                    let done = format!("Changed the name of entry #{}", i + 1);
                    if self
                        .edit_disk(|d| d.set_name_raw(i, &raw).map(|()| ((), done)))
                        .is_some()
                    {
                        self.pane.selected = Some(i);
                    }
                }
            }
            Act::Rename => self.rename(),
            Act::Delete => self.delete(),
            Act::Save => self.save(false),
            Act::SaveAs => self.save(true),
            Act::BasicOpen => self.basic_open(),
            Act::BasicFromSelected => self.basic_from_selected(),
            Act::BasicSaveText => self.basic_save_text(),
            Act::BasicAdd => self.basic_add(),
            Act::Validate => self.validate(),
            Act::Health => self.check_health(),
            Act::Identify => self.identify(),
            Act::Relay => self.relay_disk(),
            Act::ToggleGallery => {
                self.windows
                    .set(Win::Gallery, !self.windows.is_open(Win::Gallery));
                self.gallery = None;
            }
            Act::ShowPicture(i) => {
                self.pane.selected = Some(i);
                self.pane.marked.clear();
                self.preview_mode = PreviewMode::Pic;
                self.pic_format = None;
                self.show_preview = true;
                self.dual = false;
            }
            Act::Repair => self.repair_disk(),
            Act::NewArchive => self.new_archive(),
            Act::SaveArchiveAs => self.save_archive(),
            Act::ConvertTo(to) => self.convert_to(to),
            Act::MakeCartridge => self.make_cartridge(),
            Act::MakeEasyFlash => self.make_easyflash(),
            Act::Export => self.show_export(),
            Act::Ultimate => self.ultimate.show = true,
            Act::Collection => self.show_collection(),
            Act::RunVice => self.run_vice(),
            Act::CheckForUpdates => {
                self.updates.show = true;
                self.start_update_check(false);
            }
        }
    }

    /// Put a blank disk in a tab, set up in the New
    /// Disk dialog (`new_name`, `new_id`, `new_fmt`).
    pub(crate) fn create_disk(&mut self) {
        self.empty_tab();
        self.pane.open_error = None;
        self.sector_reload();
        let (disk, kind) = match self.new_fmt {
            1..=3 => {
                let dos = [DosFormat::Speed, DosFormat::Dolphin, DosFormat::Cbm][self.new_fmt - 1];
                let disk = Disk::format_40(&self.new_name, &self.new_id, dos);
                (disk, "40-track D64")
            }
            4 => (Disk::format_d71(&self.new_name, &self.new_id), "D71"),
            5 => (Disk::format_d81(&self.new_name, &self.new_id), "D81"),
            6 => (Disk::format_d80(&self.new_name, &self.new_id), "D80"),
            7 => (Disk::format_d82(&self.new_name, &self.new_id), "D82"),
            _ => (Disk::format(&self.new_name, &self.new_id), "D64"),
        };
        self.pane.clear_history();
        self.pane.read_only_disk = false;
        self.pane.ro_disk = None;
        self.pane.archive = None;
        self.pane.disk = Some(EditDisk {
            disk,
            path: None,
            dirty: true,
        });
        self.pane.selected = None;
        self.pane.refresh();
        self.pane.opened_path = None;
        self.status = format!("Created a blank {kind} image (unsaved); Save As… to keep it");
    }

    /// Put a new, empty archive in a tab.
    pub(crate) fn new_archive(&mut self) {
        self.empty_tab();
        self.pane.open_error = None;
        self.pane.clear_history();
        self.pane.disk = None;
        self.pane.read_only_disk = false;
        self.pane.ro_disk = None;
        self.pane.archive = Some(Vec::new());
        self.pane.archive_saved = None;
        self.pane.selected = None;
        self.pane.refresh();
        self.pane.opened_path = None;
        self.status = "New archive — add files, then Save As…".into();
    }

    /// What Run in VICE would start, or why there's nothing to run.
    pub(crate) fn vice_plan(&self) -> Result<VicePlan, String> {
        let stem = self
            .pane
            .opened_path
            .as_deref()
            .and_then(|p| Path::new(p).file_stem())
            .and_then(|s| s.to_str())
            .map(safe_file_name)
            .unwrap_or_else(|| "disk".into());
        // A SID tune, wherever it's listed, plays in VICE's SID player.
        let selected = self.pane.selected.and_then(|i| self.pane.nodes.get(i));
        if let Some(node) = selected {
            if let Ok(data) = &node.data {
                if sector64::sid::is_sid(data) {
                    sector64::sid::parse_sid(data)
                        .map_err(|_| "that SID file's header is damaged".to_string())?;
                    return Ok(VicePlan {
                        file_name: format!("{}.sid", safe_file_name(&node.name)),
                        program: None,
                        c128: false,
                        sid: true,
                        what: format!("\"{}\"", node.name),
                    });
                }
            }
        }
        if let Some(disk) = self.pane.map_disk() {
            let entries = disk.directory().unwrap_or_default();
            let is_prg = |e: &sector64::Entry| e.file_type == sector64::FileType::Prg;
            // The selected program, else the first one on the disk.
            let i = self
                .pane
                .selected
                .filter(|&i| entries.get(i).is_some_and(is_prg))
                .or_else(|| entries.iter().position(is_prg))
                .ok_or("there's no program on this disk to run")?;
            let entry = &entries[i];
            let load = self.pane.nodes.get(i).and_then(|n| n.data.as_ref().ok());
            use sector64::geometry::Geometry;
            let ext = match disk.geometry() {
                Geometry::Cbm1541 { .. } => "d64",
                Geometry::Cbm1571 => "d71",
                Geometry::Cbm1581 => "d81",
                // VICE starts from an image's first partition, and a
                // native partition is no disk on its own.
                Geometry::CmdNative { .. } if disk.partition().is_some() => {
                    return Err("VICE can't start from a native partition of a CMD image; \
                                convert it to a D81 first (File > Convert To)"
                        .into())
                }
                Geometry::CmdNative { .. } => "d2m",
                Geometry::Cbm8050 | Geometry::Cbm8250 => {
                    return Err("an 8050 or 8250 disk is for a PET or CBM-II drive; \
                                a C64 can't load from it"
                        .into())
                }
            };
            return Ok(VicePlan {
                file_name: format!("{stem}.{ext}"),
                program: Some(vice_load_name(&entry.name_raw)),
                c128: load.is_some_and(|d| is_c128_load(d)),
                sid: false,
                what: format!("\"{}\"", entry.name),
            });
        }
        let node = self
            .pane
            .selected
            .and_then(|i| self.pane.nodes.get(i))
            .filter(|n| n.badge == "prg")
            .ok_or("select a program to run")?;
        let data = node
            .data
            .as_ref()
            .map_err(|e| format!("can't run it: {e}"))?;
        if data.len() < 3 {
            return Err("that program is empty".into());
        }
        Ok(VicePlan {
            file_name: format!("{}.prg", safe_file_name(&node.name)),
            program: None,
            c128: is_c128_load(data),
            sid: false,
            what: format!("\"{}\"", node.name),
        })
    }

    /// Run in VICE: write the disk (with any unsaved edits) or the program to
    /// a temporary folder and autostart it, so VICE never touches the
    /// user's own file.
    pub(crate) fn run_vice(&mut self) {
        // Reap emulators that have closed.
        self.vice_runs.retain_mut(|run| {
            let alive = run.alive();
            if !alive {
                run.remove_dirs();
            }
            alive
        });
        let plan = match self.vice_plan() {
            Ok(p) => p,
            Err(e) => {
                self.status = format!("Run in VICE: {e}");
                return;
            }
        };
        let names = vice_names(&plan);
        let Some(exe) = find_vice(names, &self.vice_dir) else {
            // Not on the PATH: ask where VICE is, once.
            self.status = format!(
                "Run in VICE needs VICE's {}: install VICE, or choose its folder",
                names[0]
            );
            let dlg = rfd::FileDialog::new()
                .set_title(format!("Choose the folder that holds VICE's {}", names[0]));
            self.ask(Pick::Folder, dlg, move |app, d| {
                let d = d.display().to_string();
                if find_vice(names, &d).is_some() {
                    app.vice_dir = d;
                    app.run_vice();
                } else {
                    app.status = format!("Run in VICE failed: VICE's {} isn't in {d}", names[0]);
                }
            });
            return;
        };
        let dir = match outside::temp_folder(&outside::temp_dir(), "vice") {
            Ok(d) => d,
            Err(e) => {
                self.status = format!("Run in VICE failed: can't make a temporary folder: {e}");
                return;
            }
        };
        let file = dir.join(&plan.file_name);
        let selected = self.pane.selected.and_then(|i| self.pane.nodes.get(i));
        let bytes = match (self.pane.map_disk(), selected) {
            // A tune is written on its own, even from a disk.
            (_, Some(Node { data: Ok(d), .. })) if plan.sid => d.as_slice(),
            // VICE no longer reads X64 files: give it the disk inside.
            (Some(disk), _) => disk.image_bytes(),
            (None, Some(Node { data: Ok(d), .. })) => d.as_slice(),
            _ => return,
        };
        if let Err(e) = std::fs::write(&file, bytes) {
            self.status = format!("Run in VICE failed: can't write {}: {e}", file.display());
            return;
        }
        let mut target = file.into_os_string();
        if let Some(p) = &plan.program {
            target.push(":");
            target.push(p);
        }
        self.send_vice(Box::new(ViceStart {
            plan,
            exe,
            dir,
            target,
        }));
    }

    /// Run this in the VICE that's open, or in a new one.
    pub(crate) fn send_vice(&mut self, mut start: Box<ViceStart>) {
        // A VICE that's open already takes it, if it's the same machine.
        // (vsid's player has no such command.)
        if !self.vice_each_new && !start.plan.sid {
            for run in self.vice_runs.iter_mut().rev() {
                let Some(line) = run.line.as_ref().filter(|_| run.exe == start.exe) else {
                    continue;
                };
                match line.ask(run.child.id(), start) {
                    Ok(ask) => {
                        self.status = format!("Running {} in VICE…", ask.start.plan.what);
                        self.vice_asks.push(ask);
                        return;
                    }
                    Err(s) => {
                        run.line = None;
                        start = s;
                    }
                }
            }
        }
        self.start_vice(*start);
    }

    /// Start a VICE of its own for this.
    fn start_vice(&mut self, start: ViceStart) {
        let ViceStart {
            plan,
            exe,
            dir,
            target,
        } = start;
        let mut command = outside::command(&exe, false);
        let mut line = None;
        if plan.sid {
            // vsid takes the tune itself, and plays its start song.
            command.arg(target);
        } else {
            if !self.vice_each_new {
                if let Some((options, l)) = ViceLine::open() {
                    command.args(options);
                    line = Some(l);
                }
            }
            command.arg("-autostart").arg(target);
        }
        match command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            Ok(child) => {
                self.vice_runs.push(ViceRun {
                    child,
                    exe,
                    dirs: vec![dir],
                    line,
                });
                self.status = plan.running("in VICE");
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                self.status = format!("Run in VICE failed: can't start {}: {e}", exe.display());
            }
        }
    }

    /// See whether an open VICE has taken what it was sent. One that hasn't
    /// (it's closing, or stopped in its own monitor) is left alone, and
    /// another one that's open tried, or a new one started.
    pub(crate) fn poll_vice(&mut self, ctx: &egui::Context) {
        let mut i = 0;
        while i < self.vice_asks.len() {
            let Some(took) = self.vice_asks[i].poll() else {
                ctx.request_repaint_after(std::time::Duration::from_millis(30));
                i += 1;
                continue;
            };
            let ViceAsk { to, start, .. } = self.vice_asks.remove(i);
            let run = self.vice_runs.iter_mut().find(|r| r.child.id() == to);
            match run {
                Some(run) if took => {
                    run.dirs.push(start.dir);
                    self.status = start.plan.running("in the VICE that's open");
                }
                run => {
                    if let Some(run) = run {
                        run.line = None;
                    }
                    self.send_vice(start);
                }
            }
        }
    }

    /// The main listing's chosen rows: the multi-select set if any, else the
    /// active row.
    pub(crate) fn chosen_rows(&self) -> Vec<usize> {
        let mut rows: Vec<usize> = if self.pane.marked.is_empty() {
            self.pane.selected.into_iter().collect()
        } else {
            self.pane.marked.iter().copied().collect()
        };
        rows.retain(|&i| i < self.pane.nodes.len());
        rows
    }

    /// Dual-pane view: copy the focused pane's chosen files into the other
    /// pane's disk or new archive, as one step of that pane's Undo.
    pub(crate) fn copy_to_pane(&mut self) {
        if !self.dual {
            return;
        }
        let rows = self.chosen_rows();
        if rows.is_empty() {
            self.status = "Select files to copy to the other pane".into();
            return;
        }
        if !self.back.editable() {
            self.status =
                "Open a disk or start a new archive in the other pane to copy into".into();
            return;
        }
        self.status = copy_rows(&self.pane, &mut self.back, &rows, "the other pane");
    }

    /// Compare window: copy every file that's only in the other pane into the
    /// right pane (`to_right`) or the left one, as one step of its Undo.
    pub(crate) fn copy_missing(&mut self, to_right: bool) {
        let (dest, src, side) = match (self.focus_right == to_right, to_right) {
            (true, true) => (&mut self.pane, &self.back, "the right pane"),
            (true, false) => (&mut self.pane, &self.back, "the left pane"),
            (false, true) => (&mut self.back, &self.pane, "the right pane"),
            (false, false) => (&mut self.back, &self.pane, "the left pane"),
        };
        if !dest.editable() {
            self.status = format!("Open a disk or start a new archive in {side} to copy into");
            return;
        }
        let rows = sector64::compare::compare(&compare_items(src), &compare_items(dest));
        let missing: Vec<usize> = rows
            .iter()
            .filter(|r| r.status == CompareStatus::OnlyLeft)
            .filter_map(|r| r.left)
            .collect();
        self.status = copy_rows(src, dest, &missing, side);
    }

    /// Save this pane: the disk where it came from (or Save As if it's
    /// new), or the new archive through Save As.
    pub(crate) fn save_pane(&mut self) {
        if self.pane.archive.is_some() {
            self.save_archive();
        } else {
            self.save(false);
        }
    }

    pub(crate) fn save_archive(&mut self) {
        let Some(stage) = &self.pane.archive else {
            return;
        };
        if stage.is_empty() {
            self.status = "Add at least one file first".into();
            return;
        }
        let dlg = rfd::FileDialog::new()
            .add_filter("archive", &["t64", "lnx", "lbr", "p00", "r00"])
            .set_file_name("archive.t64");
        self.ask(Pick::Save, dlg, |app, path| app.save_archive_to(&path));
    }

    /// Write the new archive to `path`, in the format its extension names.
    pub(crate) fn save_archive_to(&mut self, path: &Path) {
        if self.open_elsewhere(path) {
            return;
        }
        let Some(stage) = &self.pane.archive else {
            return;
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        // Only an LNX (or a P00/R00 of one file) keeps a REL file's record
        // length.
        let rel = stage.iter().find(|f| f.file_type == FileType::Rel);
        if let (Some(f), "t64" | "lbr") = (rel, ext.as_str()) {
            self.status = format!(
                "\"{}\" is a REL file: save as .lnx, which keeps its record length",
                f.name
            );
            return;
        }
        if ext == "t64" {
            let refused = |f: &ImportFile| Some((f.name.clone(), t64_refusal(f)?));
            if let Some((name, why)) = stage.iter().find_map(refused) {
                self.status = format!("\"{name}\" can't go in a T64: {why}");
                return;
            }
        }
        let bytes = match ext.as_str() {
            "t64" => write_t64(stage),
            "lnx" => write_lnx(stage),
            "lbr" => write_lbr(stage),
            "p00" | "r00" => {
                if stage.len() != 1 {
                    self.status = "A .p00 holds exactly one file".into();
                    return;
                }
                write_p00(&stage[0])
            }
            other => {
                self.status = format!("unknown archive type .{other} (use t64/lnx/lbr/p00)");
                return;
            }
        };
        match savefile::save(path, &bytes) {
            Ok(()) => {
                self.pane.archive_saved = self.pane.archive.clone();
                self.pane.refresh();
                self.status = format!("Saved {} ({} bytes)", path.display(), bytes.len());
            }
            Err(e) => self.status = format!("Save failed: {e}"),
        }
    }

    pub(crate) fn validate(&mut self) {
        let Some(ed) = &self.pane.disk else {
            self.validation = "Open a D64/D71/D81 to validate".into();
            return;
        };
        let map = ed.disk.block_map();
        let shared = map.tracks.iter().flatten().filter(|b| b.shared).count();
        let (_, used, system, lost, conflict) = map.counts();
        let plan = ed.disk.repair_plan();
        // Lost blocks, files never closed and off-by-default fixes may all be
        // deliberate; the rest is damage.
        self.validation_bad = conflict > 0
            || !map.problems.is_empty()
            || plan
                .choices
                .iter()
                .any(|c| c.apply && !matches!(c.fix, Fix::FreeLost { .. }));
        let free = ed.disk.blocks_free().unwrap_or(0);
        self.validation = format!(
            "blocks: {used} in files, {system} DOS, {free} free\n\
             shared by two files: {shared}\n\
             in use but listed as free: {}\n\
             lost (nothing uses them): {lost}\n\
             broken chains: {}\n{}",
            conflict - shared,
            map.problems.len(),
            if self.validation_bad {
                "⚠ problems found"
            } else {
                "✓ consistent with the BAM"
            },
        );
        self.repair = plan;
        self.windows.set(Win::Validation, true);
    }

    /// Tools > Disk Health: the open disk's health report, in its window.
    pub(crate) fn check_health(&mut self) {
        match self.pane.map_disk() {
            Some(d) => self.health = Some(d.health()),
            None => self.status = "Open a disk image to check its health".into(),
        }
    }

    /// Tools > Re-lay Disk: every file written again, laid out as the drive
    /// lays out a new file, as one step of Undo.
    pub(crate) fn relay_disk(&mut self) {
        let before = self.pane.snapshot();
        let Some(ed) = &mut self.pane.disk else {
            self.status = "Open a disk image to re-lay it".into();
            return;
        };
        match ed.disk.relaid() {
            Ok(r) if r.moved.is_empty() => {
                self.status = "Every file is already laid out as the drive lays it out".into();
            }
            Ok(r) => {
                let n = r.moved.len();
                ed.disk = r.disk;
                ed.dirty = true;
                let kept = match r.kept.len() {
                    0 => String::new(),
                    k => format!(
                        ", {k} left on the directory track, where the drive doesn't put files"
                    ),
                };
                let done = format!(
                    "Re-laid the disk ({n} file{} moved{kept})",
                    if n == 1 { "" } else { "s" }
                );
                self.pane.record(before, &done);
                self.pane.refresh();
                self.status = done;
            }
            Err(sector64::Error::CannotRelay(why)) => {
                self.status = format!("Can't re-lay this disk: {why}");
            }
            Err(e) => self.status = format!("Can't re-lay this disk: {e}"),
        }
    }

    /// Apply the ticked fixes to the open disk, as one step of its Undo, and
    /// check it again.
    pub(crate) fn repair_disk(&mut self) {
        let before = self.pane.snapshot();
        let Some(ed) = &mut self.pane.disk else {
            return;
        };
        // The window stays open while the disk can be edited, so make sure
        // the fixes are still the ones it shows.
        if !ed.disk.repair_plan().same_fixes(&self.repair) {
            self.validate();
            self.status = "The disk has changed, so it was checked again".into();
            return;
        }
        match ed.disk.repair(&self.repair) {
            Ok(n) => {
                ed.dirty = true;
                let done = format!(
                    "Repaired the disk ({n} fix{})",
                    if n == 1 { "" } else { "es" }
                );
                self.pane.record(before, &done);
                self.pane.refresh();
                self.validate();
                self.status = done;
            }
            Err(e) => self.status = format!("Repair failed, nothing changed: {e}"),
        }
    }

    /// Which disk the Sector Editor should show: the focused pane's file.
    pub(crate) fn sector_source(&self) -> String {
        source_of(&self.pane, self.focus_right)
    }

    /// Which listing the Hex Editor's file is in.
    pub(crate) fn hex_source(&self) -> String {
        hex_source_of(&self.pane, self.focus_right)
    }

    /// The pane is getting another disk: the Sector Editor reads its block
    /// afresh. Unwritten changes are some other tab's, and stay that one's.
    fn sector_reload(&mut self) {
        if !self.sector.modified() {
            self.sector.source.clear();
        }
    }

    /// The focused pane's disk is now the file at `path`, and what the
    /// editors have open in it stays open.
    fn now_saved_as(&mut self, path: &Path) {
        let sources = |pane: &Pane| {
            [false, true].map(|right| (source_of(pane, right), hex_source_of(pane, right)))
        };
        let before = sources(&self.pane);
        self.pane.opened_path = Some(path.display().to_string());
        for ((was, hex_was), (now, hex_now)) in before.into_iter().zip(sources(&self.pane)) {
            if self.sector.source == was {
                self.sector.source = now;
            }
            if let Some(h) = self.hex.as_mut().filter(|h| h.source == hex_was) {
                h.source = hex_now;
            }
        }
    }

    /// Keep the Sector Editor on the focused pane's disk: when that changes,
    /// show the same block of the new disk (or its header) and drop any
    /// unwritten edits; otherwise re-read the block unless edits are staged.
    pub(crate) fn sector_sync(&mut self) {
        let src = self.sector_source();
        let Some(disk) = self.pane.map_disk() else {
            return;
        };
        if self.sector.source == src {
            self.sector.sync(disk);
            return;
        }
        if self.sector.modified() {
            self.status = "Another disk is showing, so the Sector Editor's unwritten \
                           changes were dropped"
                .into();
        }
        let (t, s) = (self.sector.track, self.sector.sector);
        let (t, s) = if sector::SectorEditor::exists(disk, t, s) {
            (t, s)
        } else {
            let g = disk.geometry();
            (g.directory_track(), g.header_sector())
        };
        self.sector.forget();
        self.sector.load(disk, t, s);
        self.sector.source = src;
    }

    /// Search every file in the focused listing for the Find window's query.
    pub(crate) fn run_find(&mut self) {
        let source = self.sector_source();
        let f = &mut self.find;
        f.hits.clear();
        f.mark = None;
        f.source = source;
        let pattern = if f.hex {
            sector64::search::Pattern::hex(&f.query)
        } else {
            sector64::search::Pattern::text(&f.query)
        };
        let pattern = match pattern {
            Ok(p) => p,
            Err(e) => {
                f.summary = format!("⚠ {e}");
                return;
            }
        };
        f.len = pattern.len();
        let map = self.pane.map_disk().map(Disk::block_map);
        let (mut matches, mut unreadable) = (0, 0);
        for (i, n) in self.pane.nodes.iter().enumerate() {
            let in_name = !f.hex && pattern.in_name(&n.name);
            let (offsets, total, on_disk) = match &n.data {
                Ok(d) => {
                    let offsets = pattern.find(d, FIND_OFFSETS);
                    let chain = map.as_ref().and_then(|m| m.chains.get(i));
                    let on_disk = chain.is_some_and(|c| {
                        sector64::search::block_of_offset(c, d.len(), 0).is_some()
                    });
                    let total = if offsets.len() < FIND_OFFSETS {
                        offsets.len()
                    } else {
                        pattern.count(d)
                    };
                    (offsets, total, on_disk)
                }
                Err(_) => {
                    unreadable += 1;
                    (Vec::new(), 0, false)
                }
            };
            matches += total;
            if in_name || total > 0 {
                f.hits.push(FindHit {
                    node: i,
                    name: n.name.clone(),
                    badge: n.badge.clone(),
                    in_name,
                    offsets,
                    total,
                    on_disk,
                });
            }
        }
        let files = self.pane.nodes.len();
        let plural =
            |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        f.summary = if f.hits.is_empty() {
            format!("Nothing found in {}", plural(files, "file", "files"))
        } else {
            let in_files = f.hits.iter().filter(|h| h.total > 0).count();
            let names = f.hits.iter().filter(|h| h.in_name).count();
            let mut s = format!(
                "{} in {} of {files}",
                plural(matches, "match", "matches"),
                plural(in_files, "file", "files")
            );
            if names > 0 {
                s += &format!(" · {} by name", plural(names, "file", "files"));
            }
            s
        };
        if unreadable > 0 {
            f.summary += &format!(
                " ({} couldn't be read)",
                plural(unreadable, "file", "files")
            );
        }
    }

    /// Show a Find match: select its file, then either highlight it in the
    /// hex preview or open its block in the Sector Editor.
    pub(crate) fn find_show(&mut self, node: usize, offset: usize) {
        let Some(hit) = self.find.hits.iter().find(|h| h.node == node) else {
            return;
        };
        if self.pane.nodes.get(node).map(|n| &n.name) != Some(&hit.name) {
            self.status = "The listing has changed since the search; search again".into();
            return;
        }
        let name = hit.name.clone();
        self.pane.selected = Some(node);
        self.pane.marked.clear();
        if self.find.in_sector && hit.on_disk {
            let len = self.pane.nodes[node].data.as_ref().map_or(0, Vec::len);
            let block = self
                .pane
                .map_disk()
                .map(Disk::block_map)
                .and_then(|m| m.chains.get(node).cloned())
                .and_then(|c| sector64::search::block_of_offset(&c, len, offset));
            if let Some((t, s, byte)) = block {
                self.apply(Act::SectorOpen(t, s));
                if self.windows.is_open(Win::Sector)
                    && (self.sector.track, self.sector.sector) == (t, s)
                {
                    self.sector.place(byte);
                    self.status = format!(
                        "\"{name}\" offset ${offset:04X}: track {t}, sector {s}, byte ${byte:02X}"
                    );
                }
                return;
            }
        }
        self.preview_mode = PreviewMode::Hex;
        self.show_preview = true;
        self.dual = false;
        self.find.mark = Some((node, offset, self.find.len));
        self.find.scroll = true;
        self.status = if offset < PREVIEW_CAP {
            format!("\"{name}\": match at offset ${offset:04X}")
        } else {
            format!(
                "\"{name}\": match at offset ${offset:04X}, past the {} KB the preview shows",
                PREVIEW_CAP / 1024
            )
        };
    }

    /// Write the Sector Editor's staged edits to the open disk, as one undo
    /// step.
    pub(crate) fn sector_write(&mut self) {
        let before = self.pane.snapshot();
        let (t, s) = (self.sector.track, self.sector.sector);
        let Some(ed) = &mut self.pane.disk else {
            self.status = "This disk is read-only, so its blocks can't be changed".into();
            return;
        };
        if self.sector.stale(&ed.disk) {
            self.status = format!(
                "Not written: track {t}, sector {s} has changed since you began \
                 (revert, then make the change again)"
            );
            return;
        }
        match self.sector.write(&mut ed.disk) {
            Ok(()) => {
                ed.dirty = true;
                let done = format!("Wrote track {t}, sector {s}");
                self.pane.record(before, &done);
                self.pane.refresh();
                self.status = done;
            }
            Err(e) => self.status = format!("Couldn't write track {t}, sector {s}: {e}"),
        }
    }

    /// The PIC preview's Save as PETSCII: the previewed screen dump as the
    /// PETSCII that draws it, in the character set it's shown in.
    pub(crate) fn save_screen_petscii(&mut self, path: &Path) {
        let dump = self
            .pane
            .pic_cache
            .as_ref()
            .and_then(|v| v.pic.as_ref().ok())
            .and_then(|(s, _)| s.screen.as_ref());
        let Some(dump) = dump else {
            self.status = "Preview a text-screen dump (PIC) to save it as PETSCII".into();
            return;
        };
        let bytes = dump.to_petscii(self.screen_lower);
        self.status = match savefile::save(path, bytes) {
            Ok(()) => format!("Saved the screen as PETSCII to {}", path.display()),
            Err(e) => format!("Couldn't save {}: {e}", path.display()),
        };
    }

    /// DIS's Save as Source: the selected PRG as source for `asm` that builds
    /// back to the same bytes.
    pub(crate) fn save_source(&mut self, path: &Path, asm: sector64::asm::Assembler) {
        let Some(node) = self.pane.selected.and_then(|i| self.pane.nodes.get(i)) else {
            self.status = "Select a program to save it as source".into();
            return;
        };
        let data = match &node.data {
            Ok(d) => d,
            Err(e) => {
                self.status = format!("Couldn't read \"{}\": {e}", node.name);
                return;
            }
        };
        let src = match sector64::asm::source(data, &node.name, asm) {
            Ok(s) => s,
            Err(why) => {
                self.status = format!("Can't save \"{}\" as source: {why}", node.name);
                return;
            }
        };
        self.status = match savefile::save(path, src) {
            Ok(()) => format!(
                "Saved \"{}\" as {} source to {}",
                node.name,
                asm.name(),
                path.display()
            ),
            Err(e) => format!("Couldn't save {}: {e}", path.display()),
        };
    }

    /// Tools > Hex Editor: open the selected file's bytes. While edits to
    /// another file are unwritten, that one stays open instead.
    pub(crate) fn hex_edit(&mut self) {
        let Some(i) = self.pane.selected else {
            self.status = "Select a file to edit its bytes".into();
            return;
        };
        let node = &self.pane.nodes[i];
        let source = self.hex_source();
        if let Some(h) = &self.hex {
            let other = h.source != source || h.index != i || h.name != node.name;
            if h.modified() && other {
                self.windows.set(Win::Hex, true);
                self.status = format!("Write or revert the changes to \"{}\" first", h.name);
                return;
            }
        }
        if node.badge == "dir" {
            self.status = format!("\"{}\" is a subdirectory, not a file", node.name);
            return;
        }
        let data = match &node.data {
            Ok(d) => d.clone(),
            Err(e) => {
                self.status = format!("Can't read \"{}\": {e}", node.name);
                return;
            }
        };
        let is_prg = node.badge.eq_ignore_ascii_case("prg");
        let same = self
            .hex
            .as_ref()
            .is_some_and(|h| h.source == source && h.index == i && h.name == node.name);
        if !same {
            self.hex = Some(HexEditor::open(source, i, node.name.clone(), is_prg, data));
        }
        self.windows.set(Win::Hex, true);
    }

    /// Keep the hex editor on its file: mark it lost when the pane no
    /// longer has it, and show it afresh when it changed underneath with
    /// nothing edited here (the main Undo, say).
    pub(crate) fn hex_sync(&mut self) {
        let source = self.hex_source();
        let Some(h) = &mut self.hex else {
            return;
        };
        let node = self
            .pane
            .nodes
            .get(h.index)
            .filter(|n| h.source == source && n.name == h.name);
        h.lost = node.is_none();
        if let Some(Ok(data)) = node.map(|n| &n.data) {
            if !h.modified() && *data != h.original {
                h.reload(data.clone());
            }
        }
    }

    /// The hex editor's Write: the file gets the edited bytes, in its own
    /// directory entry or archive slot, as one Undo step.
    pub(crate) fn hex_write(&mut self) {
        let Some(h) = &self.hex else {
            return;
        };
        if h.lost {
            self.status = format!("\"{}\" isn't in this pane any more", h.name);
            return;
        }
        let (i, name, bytes) = (h.index, h.name.clone(), h.buf.clone());
        let before = self.pane.snapshot();
        let result = if let Some(ed) = &mut self.pane.disk {
            ed.disk
                .rewrite_entry(i, &bytes)
                .map(|()| ed.dirty = true)
                .map_err(|e| e.to_string())
        } else if let Some(stage) = &mut self.pane.archive {
            match stage.get_mut(i) {
                Some(f) if f.file_type == FileType::Rel => {
                    Err("can't edit REL files byte by byte".to_string())
                }
                Some(f) => {
                    f.data = bytes.clone();
                    Ok(())
                }
                None => Err("file not found".to_string()),
            }
        } else {
            Err("this pane is read-only".to_string())
        };
        match result {
            Ok(()) => {
                let done = format!("Wrote {} bytes to \"{name}\"", bytes.len());
                self.pane.record(before, &done);
                self.pane.refresh();
                if let Some(h) = &mut self.hex {
                    h.written();
                }
                self.status = done;
            }
            Err(e) => self.status = format!("Couldn't write \"{name}\": {e}"),
        }
    }

    /// Disk Map > Edit BAM: mark one block used or free, as one Undo step.
    /// The DOS's own blocks stay used.
    pub(crate) fn bam_set(&mut self, t: u8, s: u8, used: bool) {
        let before = self.pane.snapshot();
        let Some(ed) = &mut self.pane.disk else {
            self.status = "This disk is read-only, so its BAM can't be changed".into();
            return;
        };
        let map = ed.disk.block_map();
        let Some(b) = map.get(t, s) else {
            self.status = format!("There's no track {t}, sector {s} on this disk");
            return;
        };
        if !bam_editable(b) {
            self.status = if b.owner == sector64::Owner::System {
                format!("Track {t}, sector {s} is the DOS's own (header, BAM or directory); it stays used")
            } else {
                format!("The BAM doesn't cover track {t}")
            };
            return;
        }
        let user = match b.owner {
            sector64::Owner::File(i) => Some(map.files[i].name.clone()),
            _ => None,
        };
        if let Err(e) = ed.disk.set_allocated(t, s, used) {
            self.status = format!("Couldn't change track {t}, sector {s}: {e}");
            return;
        }
        ed.dirty = true;
        let done = format!(
            "Marked track {t}, sector {s} {} in the BAM",
            if used { "used" } else { "free" }
        );
        self.pane.record(before, &done);
        self.pane.refresh();
        self.status = match user {
            Some(name) if !used => {
                format!("{done}; \"{name}\" still uses it, so a new file could overwrite it")
            }
            _ => done,
        };
    }

    /// The type File > Add Files gives a file whose extension doesn't say.
    pub(crate) fn fallback_type(&self) -> FileType {
        match self.add_type {
            1 => FileType::Seq,
            2 => FileType::Usr,
            _ => FileType::Prg,
        }
    }

    /// Add one file of the fallback type (the tests' shortcut).
    #[cfg(test)]
    pub(crate) fn add(&mut self, name: String, bytes: &[u8]) {
        let file = ImportFile {
            name,
            file_type: self.fallback_type(),
            data: bytes.to_vec(),
            record_len: 0,
        };
        self.add_imports(vec![Ok(Incoming {
            file,
            kind: sector64::build::HostKind::Plain,
        })]);
    }

    /// Add host files: each one's name and type come from its file name
    /// (`game.prg`, `notes.seq`) or its PC64 header (`.P00`, `.S00`).
    pub(crate) fn add_paths(&mut self, paths: &[PathBuf]) {
        let fallback = self.fallback_type();
        // A folder's files go in, in name order.
        let mut expanded = Vec::new();
        for p in paths {
            if p.is_dir() {
                let (files, _) = folder_files(p);
                expanded.extend(files);
            } else {
                expanded.push(p.clone());
            }
        }
        let files = expanded
            .iter()
            .map(|p| {
                let shown = p.file_name().map_or_else(
                    || p.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                std::fs::read(p)
                    .map_err(|e| e.to_string())
                    .and_then(|bytes| host_import(p, bytes, fallback))
                    .map_err(|e| format!("{shown} ({e})"))
            })
            .collect();
        self.add_imports(files);
    }

    /// Put files on the open disk or new archive as one undo step, and say
    /// what was added and what couldn't be.
    pub(crate) fn add_imports(&mut self, files: Vec<std::result::Result<Incoming, String>>) {
        let before = self.pane.snapshot();
        let mut added: Vec<(String, usize)> = Vec::new();
        let mut failed: Vec<String> = Vec::new();
        for file in files {
            let incoming = match file {
                Ok(f) => f,
                Err(e) => {
                    failed.push(e);
                    continue;
                }
            };
            let file = &incoming.file;
            let put = if let Some(ed) = &mut self.pane.disk {
                incoming
                    .write(&mut ed.disk)
                    .map(|()| ed.dirty = true)
                    .map_err(|e| e.to_string())
            } else if let Some(stage) = &mut self.pane.archive {
                // A REL file keeps its record length, a GEOS file is its CVT.
                stage.push(file.clone());
                Ok(())
            } else {
                Err("open a disk or start a new archive first".into())
            };
            match put {
                Ok(()) => added.push((file.name.clone(), file.data.len())),
                Err(e) => failed.push(format!("\"{}\" ({e})", file.name)),
            }
        }
        let done = match added.as_slice() {
            [] => String::new(),
            [(name, len)] => format!("Added \"{name}\" ({len} bytes)"),
            many => format!("Added {} files", many.len()),
        };
        if !added.is_empty() {
            self.pane.record(before, &done);
            self.pane.refresh();
        }
        self.status = match (done.is_empty(), failed.as_slice()) {
            (_, []) => done,
            (true, [one]) => format!("Cannot add {one}"),
            (true, many) => format!("Cannot add {} files: {}", many.len(), many.join(", ")),
            (false, some) => format!("{done}; cannot add {}", some.join(", ")),
        };
    }

    /// BASIC editor: load text from a file.
    pub(crate) fn basic_open(&mut self) {
        let dlg = open_dialog("BASIC text", &["txt", "bas"]);
        self.ask(Pick::File, dlg, |app, path| match std::fs::read(&path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
                app.basic.set_text(text, None);
                app.basic.name = cbm_name_from(&path);
                app.status = format!("Loaded {}", path.display());
            }
            Err(e) => app.status = format!("Open failed: {e}"),
        });
    }

    /// BASIC editor: list the selected program.
    pub(crate) fn basic_from_selected(&mut self) {
        let node = self.pane.selected.and_then(|i| self.pane.nodes.get(i));
        let Some(node) = node else {
            self.status = "Select a BASIC program first".into();
            return;
        };
        let listing = node
            .data
            .as_deref()
            .ok()
            .and_then(|data| match self.basic_dialect {
                Some(d) => sector64::detokenize_basic_as(data, d),
                None => sector64::detokenize_basic(data),
            });
        let Some(l) = listing else {
            self.status = format!(
                "\"{}\" isn't a BASIC program, so it can't be listed",
                node.name
            );
            return;
        };
        let name = node.name.clone();
        let tail = node.data.as_deref().ok().and_then(sector64::basic::tail);
        let tail = tail.map(|(address, code)| (address, code.to_vec()));
        self.status = match &tail {
            None => format!("Listed \"{name}\" in the BASIC editor"),
            Some((address, code)) => format!(
                "Listed \"{name}\" in the BASIC editor; the {} bytes after its BASIC are kept, to go back at ${address:04X}",
                code.len()
            ),
        };
        self.basic.name = name;
        self.basic.dialect = l.dialect;
        let load = (l.load_address != l.dialect.load_address()).then_some(l.load_address);
        self.basic.set_text(l.text, load);
        self.basic.tail = tail;
    }

    /// BASIC editor: save the text to a file.
    pub(crate) fn basic_save_text(&mut self) {
        let name = self.basic.disk_name().to_lowercase();
        let name = if name.is_empty() { "program" } else { &name };
        let dlg = rfd::FileDialog::new()
            .add_filter("BASIC text", &["txt", "bas"])
            .set_file_name(format!("{}.txt", sanitize(name)));
        self.ask(Pick::Save, dlg, |app, path| {
            match savefile::save(&path, &app.basic.text) {
                Ok(()) => {
                    app.basic.modified = false;
                    app.status = format!("Saved {}", path.display());
                }
                Err(e) => app.status = format!("Save failed: {e}"),
            }
        });
    }

    /// BASIC editor: put the program on the open disk or new archive.
    pub(crate) fn basic_add(&mut self) {
        let name = self.basic.disk_name();
        if name.is_empty() {
            self.status = "Enter a name for the program".into();
            return;
        }
        let prg = match self.basic.program() {
            Ok(prg) => prg,
            Err(why) => {
                self.status = why;
                return;
            }
        };
        let keeps_code = self.basic.tail.is_some();
        let before = self.pane.snapshot();
        let replaced = if let Some(ed) = &mut self.pane.disk {
            match put_basic(&mut ed.disk, &name, &prg, keeps_code) {
                Ok(replaced) => {
                    ed.dirty = true;
                    replaced
                }
                Err(e) => {
                    self.status = format!("Add failed: {e}");
                    return;
                }
            }
        } else if let Some(stage) = &mut self.pane.archive {
            let file = ImportFile {
                name: name.clone(),
                file_type: FileType::Prg,
                data: prg,
                record_len: 0,
            };
            match stage.iter_mut().find(|f| f.name == name) {
                Some(f) => {
                    *f = file;
                    true
                }
                None => {
                    stage.push(file);
                    false
                }
            }
        } else {
            self.status = "Open a disk or start a new archive to put the program on".into();
            return;
        };
        let did = if replaced { "Replaced" } else { "Added" };
        let done = format!("{did} \"{name}\" from the BASIC editor");
        self.pane.record(before, &done);
        self.pane.refresh();
        // Selected, it's ready to preview or run.
        self.pane.selected = self.pane.nodes.iter().position(|n| n.name == name);
        self.basic.modified = false;
        self.status = done;
    }

    /// File > Convert To: write this pane's files (unsaved edits included)
    /// to a new disk or archive of another format, chosen in a Save dialog.
    /// The pane stays as it is.
    pub(crate) fn convert_to(&mut self, to: sector64::convert::Target) {
        let stem = self
            .pane
            .opened_path
            .as_deref()
            .and_then(|p| Path::new(p).file_stem()?.to_str().map(str::to_string))
            .unwrap_or_else(|| "converted".into());
        let converted = match self.pane.map_disk() {
            Some(disk) => match sector64::convert::convert_disk(disk, to) {
                Ok(c) => c,
                Err(e) => {
                    self.status = format!("Cannot convert this disk: {e}");
                    return;
                }
            },
            None if !self.pane.nodes.is_empty() => {
                let (files, unreadable) = listed_files(&self.pane.nodes);
                let mut c = sector64::convert::convert_files(&stem.to_uppercase(), &files, to);
                c.skipped.splice(0..0, unreadable);
                c
            }
            None => {
                self.status = "Open a disk or archive to convert it".into();
                return;
            }
        };
        let ext = to.ext();
        let dlg = rfd::FileDialog::new()
            .add_filter(ext.to_uppercase(), &[ext])
            .set_file_name(format!("{stem}.{ext}"));
        self.ask(Pick::Save, dlg, move |app, path| {
            let Some(path) = app.with_ending(path, ext) else {
                return;
            };
            match savefile::save(&path, &converted.bytes) {
                Ok(()) => {
                    let shown = path.file_name().map_or_else(
                        || path.display().to_string(),
                        |n| n.to_string_lossy().into_owned(),
                    );
                    app.status = convert_report(&shown, &converted);
                }
                Err(e) => app.status = format!("Save failed: {e}"),
            }
        });
    }

    /// The path a save window gave, with the ending `ext`. `None` (said on
    /// the status line) when that makes it another file that's there: the
    /// save window asked only about the name as it was typed.
    fn with_ending(&mut self, chosen: PathBuf, ext: &str) -> Option<PathBuf> {
        let path = chosen.with_extension(ext);
        if path != chosen && path.exists() {
            self.status = format!(
                "Not saved: {} is there already. Choose it by its full name to replace it",
                path.file_name().unwrap_or_default().to_string_lossy()
            );
            return None;
        }
        Some(path)
    }

    /// File > Make Cartridge: the selected program as a CRT that starts it,
    /// saved where a Save dialog says.
    pub(crate) fn make_cartridge(&mut self) {
        let node = self.pane.selected.and_then(|i| self.pane.nodes.get(i));
        let Some(Node {
            name,
            data: Ok(prg),
            ..
        }) = node.filter(|n| n.is_program())
        else {
            self.status = "Select a program to make a cartridge of it".into();
            return;
        };
        let name = name.clone();
        let made = match sector64::cartridge::make(&name, prg, None) {
            Ok(c) => c,
            Err(e) => {
                self.status = format!("Can't make a cartridge of \"{name}\": {e}");
                return;
            }
        };
        let dlg = rfd::FileDialog::new()
            .add_filter("CRT", &["crt"])
            .set_file_name(format!("{}.crt", safe_file_name(&name)));
        self.ask(Pick::Save, dlg, move |app, path| {
            let Some(path) = app.with_ending(path, "crt") else {
                return;
            };
            app.status = match savefile::save(&path, &made.crt) {
                Ok(()) => format!(
                    "Wrote {}: \"{name}\" in {} {}K cartridge, {}",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    if made.kib == 8 { "an" } else { "a" },
                    made.kib,
                    made.start
                ),
                Err(e) => format!("Save failed: {e}"),
            };
        });
    }

    /// File > Make EasyFlash: the marked programs, or all of them when none
    /// are marked, in one cartridge with a start menu.
    pub(crate) fn make_easyflash(&mut self) {
        let marked = &self.pane.marked;
        let (mut programs, mut unread) = (Vec::new(), Vec::new());
        for (i, n) in self.pane.nodes.iter().enumerate() {
            let wanted = marked.is_empty() || marked.contains(&i);
            if !wanted || !matches!(n.badge.as_str(), "prg" | "") {
                continue;
            }
            match &n.data {
                Ok(d) => programs.push((n.name.clone(), d.clone())),
                Err(e) => unread.push((n.name.clone(), format!("can't be read: {e}"))),
            }
        }
        if programs.is_empty() {
            self.status = "None of the marked files is a program".into();
            return;
        }
        let stem = self
            .pane
            .opened_path
            .as_deref()
            .and_then(|p| Path::new(p).file_stem()?.to_str().map(str::to_string))
            .unwrap_or_else(|| "easyflash".into());
        let made = match sector64::easyflash::make(&stem.to_uppercase(), &programs) {
            Ok(mut c) => {
                c.skipped.splice(0..0, unread);
                c
            }
            Err(e) => {
                self.status = format!("Can't make an EasyFlash cartridge: {e}");
                return;
            }
        };
        let dlg = rfd::FileDialog::new()
            .add_filter("CRT", &["crt"])
            .set_file_name(format!("{stem}.crt"));
        self.ask(Pick::Save, dlg, move |app, path| {
            let Some(path) = app.with_ending(path, "crt") else {
                return;
            };
            app.status = match savefile::save(&path, &made.crt) {
                Ok(()) => {
                    let n = made.programs.len();
                    let mut s = format!(
                        "Wrote {}: {n} program{} in an EasyFlash cartridge",
                        path.file_name().unwrap_or_default().to_string_lossy(),
                        if n == 1 { "" } else { "s" },
                    );
                    if !made.skipped.is_empty() {
                        let left: Vec<String> = made
                            .skipped
                            .iter()
                            .map(|(name, why)| format!("\"{name}\" ({why})"))
                            .collect();
                        s += &format!("; {} left out: {}", left.len(), left.join(", "));
                    }
                    s
                }
                Err(e) => format!("Save failed: {e}"),
            };
        });
    }

    /// Change the open disk as one undo step: `f` makes the change and says
    /// what it did. Returns what `f` returned, or `None` (with the reason
    /// on the status line) if it failed.
    pub(crate) fn edit_disk<T>(
        &mut self,
        f: impl FnOnce(&mut Disk) -> sector64::Result<(T, String)>,
    ) -> Option<T> {
        let before = self.pane.snapshot();
        let ed = self.pane.disk.as_mut()?;
        match f(&mut ed.disk) {
            Ok((out, done)) => {
                ed.dirty = true;
                self.pane.record(before, &done);
                self.pane.refresh();
                self.status = done;
                Some(out)
            }
            Err(e) => {
                // `f` can be several changes, the first of them made.
                if let Some(Snapshot::Disk(disk, _)) = before {
                    ed.disk = disk;
                }
                self.status = format!("Couldn't change the directory: {e}");
                None
            }
        }
    }

    /// Move the selected entry one place up or down the directory (or the
    /// new archive's list), keeping it selected.
    pub(crate) fn move_entry(&mut self, down: bool) {
        let Some(i) = self.pane.selected else {
            self.status = "Select a file to move".into();
            return;
        };
        if self.pane.sort.is_some() {
            self.status = "Click the sorted column until the list is back in directory order, \
                           then move files"
                .into();
            return;
        }
        let to = if down {
            i.checked_add(1)
        } else {
            i.checked_sub(1)
        };
        let Some(to) = to.filter(|&t| t < self.pane.nodes.len()) else {
            return; // already at the top or bottom
        };
        let name = self.pane.nodes[i].name.clone();
        let done = format!("Moved \"{name}\" {}", if down { "down" } else { "up" });
        if self.pane.disk.is_some() {
            if self
                .edit_disk(|d| d.move_entry(i, to).map(|()| ((), done)))
                .is_none()
            {
                return;
            }
        } else if let Some(stage) = &mut self.pane.archive {
            let before = Some(Snapshot::Archive(stage.clone()));
            stage.swap(i, to);
            self.pane.record(before, &done);
            self.pane.refresh();
            self.status = done;
        }
        self.pane.selected = Some(to);
    }

    /// Lock the selected files (the marked ones, or else the selected row),
    /// or unlock them if they're all locked already.
    pub(crate) fn toggle_lock(&mut self) {
        let mut rows: Vec<usize> = if self.pane.marked.is_empty() {
            self.pane.selected.into_iter().collect()
        } else {
            self.pane.marked.iter().copied().collect()
        };
        rows.sort_unstable();
        let Some(dir) = self
            .pane
            .disk
            .as_ref()
            .and_then(|e| e.disk.directory().ok())
        else {
            return;
        };
        rows.retain(|&r| r < dir.len());
        if rows.is_empty() {
            self.status = "Select a file to lock or unlock".into();
            return;
        }
        let lock = rows.iter().any(|&r| !dir[r].locked);
        let what = match rows.as_slice() {
            [r] => format!("\"{}\"", dir[*r].name),
            many => format!("{} files", many.len()),
        };
        let done = format!("{} {what}", if lock { "Locked" } else { "Unlocked" });
        let (sel, marked) = (self.pane.selected, self.pane.marked.clone());
        let ok = self.edit_disk(|d| {
            for &r in &rows {
                d.set_locked(r, lock)?;
            }
            Ok(((), done))
        });
        if ok.is_some() {
            // The rows didn't move, so the selection still holds.
            self.pane.selected = sel;
            self.pane.marked = marked;
        }
    }

    /// Add a separator line after the selected entry (or first).
    pub(crate) fn add_separator(&mut self) {
        let after = self.pane.selected;
        if self.pane.sort.is_some() {
            self.status = "Click the sorted column until the list is back in directory order, \
                           then add a separator"
                .into();
            return;
        }
        let at = self.edit_disk(|d| {
            d.add_separator(sector64::SEPARATOR, after)
                .map(|at| (at, "Added a separator line".to_string()))
        });
        if at.is_some() {
            self.pane.selected = at;
        }
    }

    /// Type and Address and Name Characters are about one row of the list as
    /// it was: close them once it has changed, as another file can be there.
    pub(crate) fn drop_stale_dialogs(&mut self) {
        let open = self.file_props.is_some() || self.name_edit.is_some();
        if open && self.dialog_list != (self.pane.id, self.pane.list) {
            self.file_props = None;
            self.name_edit = None;
            self.status += if self.status.is_empty() { "" } else { ". " };
            self.status += "The list has changed, so the open dialog was closed";
        }
    }

    /// Apply the Type and Address dialog, as one undo step.
    pub(crate) fn set_file_props(&mut self) {
        self.drop_stale_dialogs();
        let Some(p) = self.file_props.take() else {
            return;
        };
        let addr = match p.new_address() {
            Ok(a) => a,
            Err(e) => {
                self.status = e;
                self.file_props = Some(p);
                return;
            }
        };
        let (i, ft) = (p.index, p.file_type());
        let rel_now = match (&self.pane.disk, &self.pane.archive) {
            (Some(ed), _) => ed
                .disk
                .directory()
                .ok()
                .and_then(|d| d.get(i).map(|e| e.file_type == FileType::Rel)),
            (None, Some(stage)) => stage.get(i).map(|f| f.file_type == FileType::Rel),
            _ => None,
        };
        if rel_now == Some(true) {
            self.status = "REL files can't change type (their side sectors would be lost)".into();
            return;
        }
        let mut done = format!("\"{}\" is now {}", p.name, ft.mnemonic().to_uppercase());
        if let Some(a) = addr {
            done += &format!(", loading at ${a:04X}");
        }
        if self.pane.disk.is_some() {
            let ok = self.edit_disk(|d| {
                d.set_type(i, ft)?;
                if let Some(a) = addr {
                    d.set_load_address(i, a)?;
                }
                Ok(((), done))
            });
            if ok.is_some() {
                self.pane.selected = Some(i);
            }
        } else if let Some(stage) = &mut self.pane.archive {
            let before = Some(Snapshot::Archive(stage.clone()));
            let Some(f) = stage.get_mut(i) else { return };
            f.file_type = ft;
            if let Some(a) = addr {
                f.data[..2].copy_from_slice(&a.to_le_bytes());
            }
            self.pane.record(before, &done);
            self.pane.refresh();
            self.pane.selected = Some(i);
            self.status = done;
        }
    }

    /// Save the selected (or marked) files into the Output folder as
    /// readable text, `NAME.txt`, converted from PETSCII.
    pub(crate) fn extract_text(&mut self) {
        let rows = self.chosen_rows();
        if rows.is_empty() {
            self.status = "Select a file first".into();
            return;
        }
        let dir = if self.out_dir.is_empty() {
            PathBuf::from(".")
        } else {
            PathBuf::from(&self.out_dir)
        };
        let (mut wrote, mut failed) = (Vec::new(), 0);
        for i in rows {
            let Some(node) = self.pane.nodes.get(i) else {
                continue;
            };
            let Ok(data) = &node.data else {
                failed += 1;
                continue;
            };
            let name = format!("{}.txt", sanitize(&node.name));
            let text = sector64::petscii::petscii_to_text(data);
            if savefile::save_new(&dir, &name, text, &mut wrote).is_err() {
                failed += 1;
            }
        }
        self.status = match (wrote.as_slice(), failed) {
            ([one], 0) => format!("Wrote {} as text", one.display()),
            (many, 0) => format!("Wrote {} text file(s) to {}", many.len(), dir.display()),
            (many, n) => format!(
                "Wrote {} text file(s) to {}; cannot write {n}",
                many.len(),
                dir.display()
            ),
        };
    }

    /// Add a boot menu, called MENU, first on the disk.
    pub(crate) fn add_boot_menu(&mut self) {
        let Some(ed) = &self.pane.disk else { return };
        // A drive loads the first file of the top directory.
        if !ed.disk.current_path().is_empty() {
            self.status = "Cannot add a boot menu in a subdirectory: go up to the top \
                           directory first"
                .into();
            return;
        }
        let has_programs = ed.disk.directory().is_ok_and(|d| {
            d.iter()
                .any(|e| e.file_type == FileType::Prg && e.blocks > 0)
        });
        if !has_programs {
            self.status = "Cannot add a boot menu: there are no programs on this disk".into();
            return;
        }
        if ed.disk.find_entry("MENU").ok().flatten().is_some() {
            self.status = "Cannot add a boot menu: there's already a file named \"MENU\" \
                           (rename it first)"
                .into();
            return;
        }
        let listed = self.edit_disk(|d| {
            let n = d.add_boot_menu("MENU")?;
            let more = d
                .directory()?
                .iter()
                .filter(|e| e.file_type == FileType::Prg)
                .count()
                .saturating_sub(1 + n);
            let note = if more > 0 {
                format!(" (the first {n}; {more} more aren't listed)")
            } else {
                String::new()
            };
            Ok((n, format!("Added a boot menu listing {n} program(s){note}")))
        });
        if listed.is_some() {
            self.pane.selected = Some(0);
        }
    }

    /// Give the disk the name and ID typed in the Disk Name dialog.
    pub(crate) fn set_header(&mut self) {
        let (name, id) = (
            self.disk_name.trim().to_string(),
            self.disk_id.trim().to_string(),
        );
        let done = format!("Named the disk \"{name}\", ID {id}");
        self.edit_disk(|d| d.set_header(&name, &id).map(|()| ((), done)));
    }

    pub(crate) fn rename(&mut self) {
        let Some(i) = self.pane.selected else {
            self.status = "Select a file to rename".into();
            return;
        };
        let old = self.pane.nodes[i].name.clone();
        let new = self.pane.rename_to.trim().to_string();
        if new.is_empty() {
            self.status = "Enter a new name".into();
            return;
        }
        let before = self.pane.snapshot();
        let done = format!("Renamed \"{old}\" → \"{new}\"");
        if let Some(ed) = &mut self.pane.disk {
            match ed.disk.rename_entry(i, &new) {
                Ok(()) => {
                    ed.dirty = true;
                    self.pane.record(before, &done);
                    self.pane.refresh();
                    self.status = done;
                }
                Err(e) => self.status = format!("Rename failed: {e}"),
            }
        } else if let Some(stage) = &mut self.pane.archive {
            stage[i].name = new.clone();
            self.pane.record(before, &done);
            self.pane.refresh();
            self.status = done;
        }
    }

    pub(crate) fn delete(&mut self) {
        let Some(i) = self.pane.selected else {
            self.status = "Select a file to delete".into();
            return;
        };
        let name = self.pane.nodes[i].name.clone();
        let before = self.pane.snapshot();
        if let Some(ed) = &mut self.pane.disk {
            match ed.disk.scratch_entry(i) {
                Ok(n) => {
                    ed.dirty = true;
                    let done = format!("Deleted \"{name}\" ({n} blocks freed)");
                    self.pane.record(before, &done);
                    self.pane.selected = None;
                    self.pane.refresh();
                    self.status = done;
                }
                Err(e) => self.status = format!("Delete failed: {e}"),
            }
        } else if let Some(stage) = &mut self.pane.archive {
            stage.remove(i);
            let done = format!("Removed \"{name}\"");
            self.pane.record(before, &done);
            self.pane.selected = None;
            self.pane.refresh();
            self.status = done;
        }
    }

    pub(crate) fn undo(&mut self) {
        let (Some(step), Some(now)) = (self.pane.undo.pop(), self.pane.snapshot()) else {
            self.status = "Nothing to undo".into();
            return;
        };
        self.pane.restore(step.snapshot);
        self.status = format!("Undone: {}", step.label);
        self.pane.redo.push(UndoStep {
            snapshot: now,
            label: step.label,
        });
    }

    pub(crate) fn redo(&mut self) {
        let (Some(step), Some(now)) = (self.pane.redo.pop(), self.pane.snapshot()) else {
            self.status = "Nothing to redo".into();
            return;
        };
        self.pane.restore(step.snapshot);
        self.status = format!("Redone: {}", step.label);
        self.pane.undo.push(UndoStep {
            snapshot: now,
            label: step.label,
        });
    }

    pub(crate) fn save(&mut self, save_as: bool) {
        let Some(ed) = &self.pane.disk else {
            self.status = "Nothing to save".into();
            return;
        };
        if save_as || ed.path.is_none() {
            let dlg = rfd::FileDialog::new().add_filter(
                "disk image",
                &[
                    "d64", "d71", "d81", "d80", "d82", "d1m", "d2m", "d4m", "dhd",
                ],
            );
            let dlg = if let Some(p) = &ed.path {
                dlg.set_directory(p.parent().unwrap_or(Path::new(".")))
                    .set_file_name(p.file_name().and_then(|n| n.to_str()).unwrap_or("disk.d64"))
            } else {
                dlg.set_file_name(default_disk_name(&ed.disk))
            };
            self.ask(Pick::Save, dlg, |app, path| app.save_to(path));
        } else if let Some(path) = ed.path.clone() {
            self.save_to(path);
        }
    }

    /// Show partition `n` of the open CMD image. Changes made to the one
    /// shown before stay in the image.
    pub(crate) fn show_partition(&mut self, n: u8) {
        let Some(disk) = self.pane.map_disk() else {
            return;
        };
        if disk.partition() == Some(n) {
            return;
        }
        let opened = match disk.open_partition(n) {
            Ok(d) => d,
            Err(e) => {
                self.status = format!("Can't show partition {n}: {e}");
                return;
            }
        };
        let name = opened
            .partitions()
            .and_then(|t| t.get(n).map(|p| p.name.clone()))
            .unwrap_or_default();
        if let Some(ed) = &mut self.pane.disk {
            ed.disk = opened;
            self.pane.refresh();
        } else {
            let (title, nodes) = disk_nodes(&opened);
            let note = self
                .pane
                .title
                .rfind("   (")
                .map_or(String::new(), |i| self.pane.title[i..].to_string());
            self.pane.title = format!("{title}{note}");
            self.pane.nodes = nodes;
            self.pane.ro_disk = Some(opened);
            self.pane.forget_derived();
        }
        self.pane.marked.clear();
        self.pane.filter.clear();
        self.pane.selected = (!self.pane.nodes.is_empty()).then_some(0);
        self.validation.clear();
        self.status = format!("Partition {n}, \"{name}\"");
    }

    /// Write the open disk to `path`, which becomes its file.
    pub(crate) fn save_to(&mut self, path: PathBuf) {
        if self.open_elsewhere(&path) {
            return;
        }
        let shown = self.pane.is_of(&path);
        let Some(ed) = &mut self.pane.disk else {
            return;
        };
        // `is_of` goes by the path as it's shown, which isn't exact when it
        // has bytes that aren't text.
        let own = shown || ed.path.as_ref() == Some(&path);
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        // Under a plain disk's name (a .d81, say), a partition is written
        // alone, as a disk of its own; the image it's in stays the open
        // file, with its other partitions and what isn't saved. Saving the
        // image itself, whatever it's called, writes all of it.
        let plain = matches!(ext.as_str(), "d64" | "d71" | "d81" | "dnp" | "x64");
        if let (Some(n), true, false) = (ed.disk.partition(), plain, own) {
            self.status = match savefile::save(&path, ed.disk.image_bytes()) {
                Ok(()) => {
                    let image = ed.path.as_deref().and_then(Path::file_name);
                    let image = image.map_or("the image".into(), |f| f.to_string_lossy());
                    let left = if ed.dirty {
                        format!("; {image} still has unsaved changes")
                    } else {
                        String::new()
                    };
                    format!("Saved partition {n} as {}{left}", path.display())
                }
                Err(e) => format!("Save failed: {e}"),
            };
            return;
        }
        // An X64 keeps its header only when it's saved as an X64.
        let bytes = if ed.disk.partition().is_some() || ext == "x64" {
            ed.disk.as_bytes()
        } else {
            ed.disk.image_bytes()
        };
        match savefile::save(&path, bytes) {
            Ok(()) => {
                ed.path = Some(path.clone());
                ed.dirty = false;
                // Every other point in the history now differs from the file.
                for step in self.pane.undo.iter_mut().chain(self.pane.redo.iter_mut()) {
                    if let Snapshot::Disk(_, dirty) = &mut step.snapshot {
                        *dirty = true;
                    }
                }
                self.now_saved_as(&path);
                remember_recent(&mut self.recent, &path);
                self.status = format!("Saved {}", path.display());
                // No row changes, so a dialog about one stays open.
                let current = self.dialog_list == (self.pane.id, self.pane.list);
                self.pane.refresh();
                if current {
                    self.dialog_list.1 = self.pane.list;
                }
            }
            Err(e) => self.status = format!("Save failed: {e}"),
        }
    }

    pub(crate) fn extract_selected(&mut self) {
        // The target rows: the multi-select set if any, else the active row.
        let mut targets: Vec<usize> = if self.pane.marked.is_empty() {
            self.pane.selected.into_iter().collect()
        } else {
            self.pane.marked.iter().copied().collect()
        };
        targets.retain(|&i| i < self.pane.nodes.len());
        if targets.is_empty() {
            self.status = "Select a file first".into();
            return;
        }
        if targets.len() == 1 {
            let i = targets[0];
            let (name, data) = (
                self.pane.nodes[i].name.clone(),
                self.pane.nodes[i].data.clone(),
            );
            let data = match data {
                Ok(d) => d,
                Err(e) => {
                    self.status = format!("Cannot extract \"{name}\": {e}");
                    return;
                }
            };
            let dir = if self.out_dir.is_empty() {
                ".".into()
            } else {
                self.out_dir.clone()
            };
            let host = extract_name(&name, &data);
            match savefile::save_new(Path::new(&dir), &host, &data, &mut Vec::new()) {
                Ok(dest) => {
                    self.status = format!("Wrote {} ({} bytes)", dest.display(), data.len())
                }
                Err(e) => self.status = format!("Write failed: {e}"),
            }
            return;
        }
        self.extract_rows(targets);
    }

    pub(crate) fn extract_all(&mut self) {
        self.extract_rows((0..self.pane.nodes.len()).collect());
    }

    /// Extract several files to the output folder, never replacing one.
    fn extract_rows(&mut self, rows: Vec<usize>) {
        let dir = if self.out_dir.is_empty() {
            ".".into()
        } else {
            self.out_dir.clone()
        };
        let (mut skipped, mut numbered, mut wrote) = (0, 0, Vec::new());
        for i in rows {
            let node = &self.pane.nodes[i];
            let Ok(data) = &node.data else {
                skipped += 1;
                continue;
            };
            let host = extract_name(&node.name, data);
            match savefile::save_new(Path::new(&dir), &host, data, &mut wrote) {
                Ok(to) if to.ends_with(&host) => {}
                Ok(_) => numbered += 1,
                Err(_) => skipped += 1,
            }
        }
        self.status = format!(
            "Extracted {} file(s) to {dir}, {skipped} skipped",
            wrote.len()
        );
        match numbered {
            0 => {}
            1 => self.status += "; 1 numbered, as its name was taken",
            n => self.status += &format!("; {n} numbered, as their names were taken"),
        }
    }

    /// Turn a new status line into a toast (once per change).
    pub(crate) fn pump_toasts(&mut self, now: f64) {
        if self.status.is_empty() || self.status == self.last_status {
            return;
        }
        self.last_status = self.status.clone();
        self.toasts.push(Toast {
            kind: ToastKind::of(&self.status),
            text: self.status.clone(),
            born: now,
        });
        // Keep only the few most recent so the stack can't grow unbounded.
        let n = self.toasts.len();
        if n > 4 {
            self.toasts.drain(0..n - 4);
        }
    }

    /// Draw the toast stack (bottom-right) and drop expired or clicked ones.
    pub(crate) fn show_toasts(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.toasts.retain(|t| now - t.born < TOAST_TTL);
        if self.toasts.is_empty() {
            return;
        }
        // Repaint while toasts live so they fade and expire even when idle.
        ctx.request_repaint_after(std::time::Duration::from_millis(80));

        let mut dismiss: Option<usize> = None;
        // At most 360 wide, and never wider than the window leaves room for
        // (APP-38: a long notice ran off the window's left edge).
        let max_w = 360.0f32.min(ctx.screen_rect().width() - 48.0).max(120.0);
        egui::Area::new(egui::Id::new("toasts"))
            // Upper-right, clear of the menu bar's left-aligned items.
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 52.0))
            // Foreground so the stack paints above the menu-bar panel.
            .order(egui::Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                // Top-down with the newest first, so it sits at the top of the
                // stack (nearest the corner) and older ones push down.
                ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                    for (idx, t) in self.toasts.iter().enumerate().rev() {
                        let remain = TOAST_TTL - (now - t.born);
                        let a = (remain / TOAST_FADE).clamp(0.0, 1.0) as f32;
                        let accent = t.kind.color().gamma_multiply(a);
                        let resp = egui::Frame::none()
                            .fill(c64::bg_panel().gamma_multiply(a))
                            .stroke(egui::Stroke::new(1.0, accent))
                            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                            .outer_margin(egui::Margin {
                                top: 6.0,
                                ..Default::default()
                            })
                            .show(ui, |ui| {
                                ui.set_max_width(max_w);
                                ui.horizontal_top(|ui| {
                                    ui.label(
                                        egui::RichText::new(t.kind.tag()).color(accent).strong(),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&t.text)
                                                .color(c64::text().gamma_multiply(a)),
                                        )
                                        .wrap(),
                                    );
                                });
                            })
                            .response;
                        if resp.interact(egui::Sense::click()).clicked() {
                            dismiss = Some(idx);
                        }
                    }
                });
            });
        if let Some(i) = dismiss {
            self.toasts.remove(i);
        }
    }
}

/// What [`App::sector_source`] is while `pane` has the focus, on the right
/// or the left. It begins with [`pane_mark`].
pub(crate) fn source_of(pane: &Pane, right: bool) -> String {
    // With the partition shown, so unwritten changes to a block of one
    // partition are never written to another's.
    let partition = pane.map_disk().and_then(Disk::partition);
    format!(
        "{}{}|{}",
        pane_mark(pane, right),
        partition.unwrap_or(0),
        pane.opened_path.as_deref().unwrap_or("")
    )
}

/// What [`App::hex_source`] is, likewise: the files listed are those of one
/// CMD subdirectory.
pub(crate) fn hex_source_of(pane: &Pane, right: bool) -> String {
    let dir = pane.map_disk().map(Disk::current_path).unwrap_or_default();
    format!("{}|{}", source_of(pane, right), dir.join("/"))
}

/// The pane and its side, which a source begins with.
pub(crate) fn pane_mark(pane: &Pane, right: bool) -> String {
    format!("{}|{right}|", pane.id)
}
