//! Tools > Collection…: a catalog of a folder of images
//! (`sector64::catalog`), searched by name, with its duplicates. Reading the
//! saved catalog, bringing it up to date, and searching it all happen on
//! threads of their own: a collection can hold half a million files.

use crate::*;
use sector64::catalog::{Catalog, Changes, Progress};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

/// What the window lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum View {
    /// What the name typed finds.
    #[default]
    Search,
    SameImages,
    SameFiles,
    /// The images that can't be read.
    Unread,
}

/// A line of the list: a heading, or something that can be opened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) text: String,
    /// The image to open, and what to select in it.
    pub(crate) open: Option<(PathBuf, String)>,
}

/// More lines than this are no use to anyone.
const MOST_ROWS: usize = 50_000;

enum Msg {
    Going(Progress),
    /// The catalog, and what an update changed (nothing for one just loaded).
    Ready(Result<(Catalog, Changes), String>),
}

struct Job {
    rx: Receiver<Msg>,
    stop: Arc<AtomicBool>,
    going: Option<Progress>,
    /// It's an update, not only reading the saved catalog.
    updating: bool,
}

/// The window's state, kept while it's closed.
#[derive(Default)]
pub(crate) struct Collection {
    pub(crate) show: bool,
    /// Where the catalog is saved; empty (in tests, or with nowhere to
    /// keep settings) when it isn't.
    pub(crate) file: PathBuf,
    /// The collection's folder.
    pub(crate) folder: String,
    pub(crate) view: View,
    pub(crate) query: String,
    cat: Option<Arc<Catalog>>,
    job: Option<Job>,
    /// How the last update went, or why it couldn't be done.
    pub(crate) said: Option<Result<String, String>>,
    pub(crate) rows: Vec<Row>,
    /// What the rows are of, and the search on its way, if any.
    listed: Option<(View, String)>,
    asked: Option<Receiver<Vec<Row>>>,
    selected: Option<usize>,
    /// The file to select once its image has opened.
    pub(crate) pick: Option<(PathBuf, String)>,
}

impl Collection {
    pub(crate) fn busy(&self) -> bool {
        self.job.is_some() || self.asked.is_some()
    }

    /// Read the saved catalog, the first time the window opens.
    fn load(&mut self) {
        if self.cat.is_some() || self.job.is_some() || !self.file.is_file() {
            return;
        }
        let file = self.file.clone();
        self.start(false, move |_, _| {
            Catalog::load(&file).map(|c| (c, Changes::default()))
        });
    }

    /// Bring the catalog up to date with the folder, or make it.
    pub(crate) fn update(&mut self) {
        let folder = PathBuf::from(&self.folder);
        // A catalog of another folder is only given up for a whole one.
        let other = self
            .cat
            .as_ref()
            .is_some_and(|c| c.roots != [folder.clone()]);
        let unloaded = self.cat.is_none();
        let old = match &self.cat {
            Some(c) if !other => c.clone(),
            _ => Arc::new(Catalog {
                roots: vec![folder.clone()],
                images: Vec::new(),
            }),
        };
        let file = self.file.clone();
        self.said = None;
        self.start(true, move |tx, stop| {
            let (cat, changes) = old.update(|p| {
                let _ = tx.send(Msg::Going(p));
                !stop.load(Ordering::SeqCst)
            })?;
            if cat.images.is_empty() && !changes.stopped {
                return Err(format!("{} has no disk images in it", folder.display()));
            }
            if other && changes.stopped {
                return Err("stopped, so the catalog is still the last folder's".into());
            }
            if !file.as_os_str().is_empty() {
                // One that couldn't be read (a newer Sector64's, say) is
                // put by, not written over.
                if unloaded && file.exists() {
                    let aside = file.with_extension("old");
                    std::fs::rename(&file, &aside)
                        .map_err(|e| format!("cannot rename {}: {e}", file.display()))?;
                }
                if let Some(dir) = file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                cat.save(&file)?;
            }
            Ok((cat, changes))
        });
    }

    fn start(
        &mut self,
        updating: bool,
        work: impl FnOnce(&std::sync::mpsc::Sender<Msg>, &AtomicBool) -> Result<(Catalog, Changes), String>
            + Send
            + 'static,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::spawn(move || {
            let done = work(&tx, &stopped);
            let _ = tx.send(Msg::Ready(done));
        });
        self.job = Some(Job {
            rx,
            stop,
            going: None,
            updating,
        });
    }

    fn poll(&mut self) {
        while let Some(job) = &mut self.job {
            let done = match job.rx.try_recv() {
                Ok(Msg::Going(p)) => {
                    job.going = Some(p);
                    continue;
                }
                Ok(Msg::Ready(done)) => done,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => Err("it stopped unexpectedly".into()),
            };
            let updating = job.updating;
            self.job = None;
            match done {
                Ok((cat, changes)) => {
                    if updating {
                        self.said = Some(Ok(told(&changes)));
                    } else if let Some(root) = cat.roots.first() {
                        self.folder = root.display().to_string();
                    }
                    self.cat = Some(Arc::new(cat));
                    self.listed = None;
                }
                Err(e) => {
                    self.said = Some(Err(e));
                    // Back to the folder the catalog is of.
                    if let Some(root) = self.cat.as_ref().and_then(|c| c.roots.first()) {
                        self.folder = root.display().to_string();
                    }
                }
            }
        }
        if let Some(rx) = &self.asked {
            match rx.try_recv() {
                Ok(rows) => {
                    self.rows = rows;
                    self.selected = None;
                    self.asked = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.asked = None,
            }
        }
        // One search at a time: the next starts when the last is in, so
        // typing doesn't pile them up.
        let want = match self.view {
            View::Search => (self.view, self.query.trim().to_string()),
            v => (v, String::new()),
        };
        if self.asked.is_none() && self.listed.as_ref() != Some(&want) {
            if let Some(cat) = self.cat.clone() {
                let (view, query) = want.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(rows(&cat, view, &query));
                });
                self.asked = Some(rx);
                self.listed = Some(want);
            }
        }
    }
}

fn told(c: &Changes) -> String {
    let stopped = if c.stopped { "Stopped: " } else { "" };
    let mut s = format!("{stopped}{} read, {} gone", c.read, c.gone);
    if let Some(why) = c.skipped.first() {
        s += &format!("; {why}");
    }
    s
}

/// The list for a view.
fn rows(cat: &Catalog, view: View, query: &str) -> Vec<Row> {
    let root = cat.roots.first().map_or(Path::new(""), PathBuf::as_path);
    // Shown from the collection's folder down.
    let place = |n: usize| {
        let p = &cat.images[n].path;
        p.strip_prefix(root).unwrap_or(p).display().to_string()
    };
    let image = |n: usize, text: String| Row {
        text,
        open: Some((cat.images[n].path.clone(), String::new())),
    };
    let file = |n: usize, k: usize| {
        let f = &cat.images[n].files[k];
        let size = if f.unread() {
            "damaged".to_string()
        } else {
            f.size.to_string()
        };
        let (place, pick) = if f.within.is_empty() {
            (place(n), &f.name)
        } else {
            (format!("{} ({})", place(n), f.within), &f.within)
        };
        Row {
            text: format!("{:<16} {:<3} {size:>6}  {place}", f.name, f.kind),
            open: Some((cat.images[n].path.clone(), pick.clone())),
        }
    };
    let heading = |text: String| Row { text, open: None };
    let mut out = Vec::new();
    match view {
        View::Search if query.is_empty() => {}
        View::Search => {
            let found = cat.find(query);
            out.extend(found.iter().take(MOST_ROWS).map(|f| match f.file {
                Some(k) => file(f.image, k),
                None => {
                    let i = &cat.images[f.image];
                    let what = if i.title.is_empty() {
                        i.label.clone()
                    } else {
                        format!("disk \"{}\"", i.title)
                    };
                    image(f.image, format!("{what}  {}", place(f.image)))
                }
            }));
        }
        View::SameImages => {
            for g in cat.same_images() {
                let files = cat.images[g[0]].files.len();
                let s = if files == 1 { "" } else { "s" };
                out.push(heading(format!(
                    "{} with the same {files} file{s}:",
                    g.len()
                )));
                out.extend(g.iter().map(|&n| {
                    let same = n != g[0] && cat.images[n].sha1 == cat.images[g[0]].sha1;
                    let note = if same {
                        " (identical to the first)"
                    } else {
                        ""
                    };
                    image(n, format!("  {}{note}", place(n)))
                }));
                if out.len() > MOST_ROWS {
                    break;
                }
            }
        }
        View::SameFiles => {
            for g in cat.same_files() {
                let size = g[0]
                    .file
                    .map_or(0, |k| cat.images[g[0].image].files[k].size);
                out.push(heading(format!("{} copies of {size} bytes:", g.len())));
                out.extend(g.iter().filter_map(|f| {
                    let mut row = file(f.image, f.file?);
                    row.text.insert_str(0, "  ");
                    Some(row)
                }));
                if out.len() > MOST_ROWS {
                    break;
                }
            }
        }
        View::Unread => {
            for (n, i) in cat.images.iter().enumerate() {
                if let Some(e) = &i.error {
                    out.push(heading(format!("{}: {e}", place(n))));
                }
            }
        }
    }
    if out.len() >= MOST_ROWS {
        out.truncate(MOST_ROWS);
        out.push(heading("…and more".into()));
    }
    out
}

impl App {
    pub(crate) fn show_collection(&mut self) {
        self.collection.show = true;
        self.collection.load();
    }

    pub(crate) fn collection_window(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        self.collection.poll();
        if self.collection.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        if !self.collection.show {
            return;
        }
        let screen = ctx.screen_rect();
        let (mut close, mut choose, mut update, mut open) = (false, false, false, None);
        let c = &mut self.collection;
        egui::Window::new(
            egui::RichText::new("COLLECTION")
                .color(c64::accent())
                .strong(),
        )
        .collapsible(false)
        .resizable(false)
        .max_height(screen.height() - 60.0)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_width(1000.0_f32.min(screen.width() - 60.0));
            let updating = c.job.as_ref().is_some_and(|j| j.updating);
            ui.horizontal_wrapped(|ui| {
                ui.label("Folder:");
                if c.folder.is_empty() {
                    ui.colored_label(c64::text_dim(), "none chosen");
                } else {
                    ui.label(&c.folder);
                }
                choose = ui
                    .add_enabled(c.job.is_none(), egui::Button::new("Choose…"))
                    .on_hover_text("the folder your disk images are in")
                    .clicked();
                if updating {
                    if ui.button("Stop").clicked() {
                        if let Some(j) = &c.job {
                            j.stop.store(true, Ordering::SeqCst);
                        }
                    }
                } else {
                    update = ui
                        .add_enabled(
                            !c.folder.is_empty() && c.job.is_none(),
                            egui::Button::new("Update"),
                        )
                        .on_hover_text("read the images that are new or changed")
                        .clicked();
                }
            });
            state_ui(ui, c);
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                for (v, name) in [
                    (View::Search, "Search"),
                    (View::SameImages, "Same disks"),
                    (View::SameFiles, "Same files"),
                    (View::Unread, "Can't be read"),
                ] {
                    ui.selectable_value(&mut c.view, v, name);
                }
            });
            if c.view == View::Search {
                let w = ui.available_width();
                ui.add(
                    egui::TextEdit::singleline(&mut c.query)
                        .hint_text("a file, disk or image name; * and ? work")
                        .desired_width(w),
                );
            }
            open = rows_ui(ui, c);
            ui.separator();
            ui.horizontal(|ui| {
                let chosen = c.selected.and_then(|n| c.rows.get(n)?.open.clone());
                if ui
                    .add_enabled(chosen.is_some(), egui::Button::new("Open"))
                    .on_disabled_hover_text("choose one in the list")
                    .clicked()
                {
                    open = chosen;
                }
                close = ui.button("Close").clicked();
            });
        });
        if let Some((path, name)) = open {
            self.collection.show = false;
            self.collection.pick = Some((path.clone(), name));
            acts.push(Act::OpenFiles(vec![path]));
        } else if close {
            self.collection.show = false;
        } else if update {
            self.collection.update();
        } else if choose {
            let mut dlg = rfd::FileDialog::new().set_title("Choose your collection's folder");
            if !self.collection.folder.is_empty() {
                dlg = dlg.set_directory(&self.collection.folder);
            }
            self.ask(Pick::Folder, dlg, |app, p| {
                app.collection.folder = p.display().to_string();
                app.collection.update();
            });
        }
    }

    /// An image opened from the Collection window has loaded: select the
    /// file that was chosen there.
    pub(crate) fn pick_from_collection(&mut self, opened: &Path) {
        let Some((path, name)) = self.collection.pick.take() else {
            return;
        };
        if path == opened && !name.is_empty() {
            let at = self.pane.nodes.iter().position(|n| n.name == name);
            if let Some(i) = at {
                self.apply(Act::Select(i));
            }
        }
    }
}

/// The line under the folder: what's going on, or what the catalog holds.
fn state_ui(ui: &mut egui::Ui, c: &Collection) {
    if let Some(job) = &c.job {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(match job.going {
                Some(p) if p.total > 0 => format!("Reading {} of {}…", p.done, p.total),
                _ if job.updating => "Looking for what's new…".into(),
                _ => "Opening the catalog…".to_string(),
            });
        });
        return;
    }
    if let Some(Err(e)) = &c.said {
        ui.colored_label(c64::warn(), format!("Error: {e}"));
    }
    match &c.cat {
        Some(cat) => {
            let bad = cat.images.iter().filter(|i| i.error.is_some()).count();
            let mut s = format!("{} images, {} files", cat.images.len(), cat.file_count());
            if bad > 0 {
                s += &format!(", {bad} can't be read");
            }
            if let Some(Ok(said)) = &c.said {
                s += &format!(". Updated: {said}");
            }
            ui.colored_label(c64::text_dim(), s);
        }
        None if c.said.is_none() => {
            ui.colored_label(
                c64::text_dim(),
                "Choose the folder your disk images are in, and Sector64 lists every \
                 file in them, to search at once. Nothing in it is changed.",
            );
        }
        None => {}
    }
}

/// The list. Returns what was double-clicked.
fn rows_ui(ui: &mut egui::Ui, c: &mut Collection) -> Option<(PathBuf, String)> {
    let mut open = None;
    let height = (ui.ctx().screen_rect().height() - 360.0).clamp(80.0, 420.0);
    if c.rows.is_empty() {
        ui.allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
            ui.set_min_height(height);
            let text = match c.view {
                _ if c.busy() || c.cat.is_none() => "",
                View::Search if c.query.trim().is_empty() => "",
                View::Search => "Nothing has that name.",
                View::SameImages => "No two disks hold the same files.",
                View::SameFiles => "No two files are the same.",
                View::Unread => "Every image can be read.",
            };
            ui.colored_label(c64::text_dim(), text);
        });
        return None;
    }
    let row_h = ui.text_style_height(&fixed_text());
    egui::ScrollArea::vertical()
        .id_salt("collection_scroll")
        .max_height(height)
        .min_scrolled_height(height)
        .auto_shrink([false, false])
        .show_rows(ui, row_h, c.rows.len(), |ui, shown| {
            for n in shown {
                let row = &c.rows[n];
                let text = egui::RichText::new(&row.text).text_style(fixed_text());
                if row.open.is_none() {
                    ui.add(egui::Label::new(text.color(c64::accent())).truncate())
                        .on_hover_text(&row.text);
                    continue;
                }
                let on = c.selected == Some(n);
                let text = if on { text.color(c64::accent()) } else { text };
                let label = egui::Label::new(text)
                    .truncate()
                    .selectable(false)
                    .sense(egui::Sense::click());
                let r = ui.add(label).on_hover_text(&row.text);
                if r.clicked() {
                    c.selected = Some(n);
                }
                if r.double_clicked() {
                    open = row.open.clone();
                }
            }
        });
    open
}
