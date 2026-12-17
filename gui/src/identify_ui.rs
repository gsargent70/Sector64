//! Tools > Identify…: the open file's checksums, and what a DAT file the
//! user chose knows it as (`sector64::dat`). Reading the file and the DATs
//! happens on its own thread: a folder of DATs can be a hundred megabytes.

use crate::*;
use sector64::dat::{self, Identified};

/// What the background work found.
pub(crate) struct Answer {
    /// What each file is, or why the open one can't be read.
    pub(crate) found: Result<Vec<Identified>, String>,
    /// How many files the DATs list, or why they can't be used; `None` when
    /// none is chosen.
    pub(crate) listed: Option<Result<usize, String>>,
}

/// The Identify window, while it's open.
pub(crate) struct Identify {
    path: PathBuf,
    /// The open disk has edits the file doesn't.
    unsaved: bool,
    rx: std::sync::mpsc::Receiver<Answer>,
    pub(crate) answer: Option<Answer>,
}

impl Identify {
    fn start(path: PathBuf, dat: &str, unsaved: bool) -> Identify {
        let (tx, rx) = std::sync::mpsc::channel();
        let (file, dat) = (path.clone(), dat.to_string());
        std::thread::spawn(move || {
            let dats = (!dat.is_empty()).then(|| dat::load(Path::new(&dat)));
            let listed = dats.as_ref().map(|d| match d {
                Ok(d) => Ok(d.iter().map(dat::Dat::len).sum()),
                Err(e) => Err(e.clone()),
            });
            let dats = dats.and_then(Result::ok).unwrap_or_default();
            let found = std::fs::read(&file)
                .map(|bytes| dat::identify(&bytes, &dats))
                .map_err(|e| format!("Cannot read {}: {e}", file.display()));
            // The window may have been closed; then nobody's waiting.
            let _ = tx.send(Answer { found, listed });
        });
        Identify {
            path,
            unsaved,
            rx,
            answer: None,
        }
    }
}

impl App {
    /// Open the Identify window on the open file, or look it up again (a
    /// DAT has just been chosen).
    pub(crate) fn identify(&mut self) {
        let unsaved = self.pane.is_dirty();
        match &self.pane.opened_path {
            Some(p) => {
                self.identify = Some(Identify::start(PathBuf::from(p), &self.dat_path, unsaved));
            }
            None if self.pane.nothing_open() => {
                self.status = "Open a file to identify it".into();
            }
            None => self.status = "Save it first: Identify looks at the file on disk".into(),
        }
    }

    pub(crate) fn identify_window(&mut self, ctx: &egui::Context) {
        let Some(id) = &mut self.identify else {
            return;
        };
        if id.answer.is_none() {
            id.answer = id.rx.try_recv().ok();
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let screen = ctx.screen_rect();
        let (mut close, mut file, mut folder, mut forget) = (false, false, false, false);
        egui::Window::new(egui::RichText::new("IDENTIFY").color(c64::ACCENT).strong())
            .collapsible(false)
            .resizable(false)
            .max_height(screen.height() - 60.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_max_width(720.0_f32.min(screen.width() - 60.0));
                ui.label(id.path.file_name().unwrap_or_default().to_string_lossy());
                if id.unsaved {
                    ui.colored_label(
                        c64::TEXT_DIM,
                        "This is the file as it was saved, without the changes made since.",
                    );
                }
                ui.separator();
                match &id.answer {
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Looking it up…");
                        });
                    }
                    Some(a) => answer_ui(ui, a),
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.label("DAT:");
                    if self.dat_path.is_empty() {
                        ui.colored_label(c64::TEXT_DIM, "none chosen");
                    } else {
                        ui.label(&self.dat_path);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    file = ui
                        .button("Choose File…")
                        .on_hover_text("a DAT file, such as TOSEC's: a list of known dumps")
                        .clicked();
                    folder = ui
                        .button("Choose Folder…")
                        .on_hover_text("look in every DAT file in a folder")
                        .clicked();
                    forget = !self.dat_path.is_empty() && ui.button("Forget").clicked();
                    if let Some(Ok(found)) = id.answer.as_ref().map(|a| &a.found) {
                        if ui.button("Copy Checksums").clicked() {
                            ui.ctx().copy_text(checksums(&id.path, found));
                        }
                    }
                    close = ui.button("Close").clicked();
                });
            });
        if close {
            self.identify = None;
        } else if forget {
            self.dat_path.clear();
            self.identify();
        } else if file {
            let dlg = open_dialog("DAT files", &["dat", "xml"]);
            self.ask(Pick::File, dlg, |app, p| app.use_dat(&p));
        } else if folder {
            let dlg = rfd::FileDialog::new().set_title("Choose a folder of DAT files");
            self.ask(Pick::Folder, dlg, |app, p| app.use_dat(&p));
        }
    }

    /// Look files up in this DAT, or folder of them, from now on.
    pub(crate) fn use_dat(&mut self, path: &Path) {
        self.dat_path = path.display().to_string();
        self.identify();
    }
}

fn answer_ui(ui: &mut egui::Ui, a: &Answer) {
    let found = match &a.found {
        Ok(f) => f,
        Err(e) => {
            ui.colored_label(c64::WARN, e);
            return;
        }
    };
    egui::ScrollArea::vertical()
        .id_salt("identify_scroll")
        .max_height(340.0)
        .show(ui, |ui| {
            for f in found {
                if let Some(m) = &f.member {
                    ui.label(egui::RichText::new(format!("In the ZIP: {m}")).strong());
                }
                for (dat, k) in &f.known {
                    let (mark, col) = if k.bad {
                        ("⚠", c64::WARN)
                    } else {
                        ("✓", c64::OK)
                    };
                    ui.colored_label(col, format!("{mark} {}", k.name));
                    let bad = if k.bad { ", as a bad dump" } else { "" };
                    ui.colored_label(c64::TEXT_DIM, format!("  listed in {dat}{bad}"));
                }
                match &f.sums {
                    Err(e) => {
                        ui.colored_label(c64::WARN, format!("Can't be read: {e}"));
                    }
                    Ok(s) => {
                        if f.known.is_empty() && matches!(a.listed, Some(Ok(_))) {
                            ui.colored_label(c64::WARN, "Not in the DAT");
                        }
                        for (title, sum) in [
                            ("CRC-32", s.crc32_hex()),
                            ("MD5", s.md5_hex()),
                            ("SHA-1", s.sha1_hex()),
                        ] {
                            ui.label(
                                egui::RichText::new(format!("{title:<7}{sum}"))
                                    .text_style(fixed_text()),
                            );
                        }
                    }
                }
                ui.add_space(6.0);
            }
        });
    match &a.listed {
        None => {
            ui.colored_label(
                c64::TEXT_DIM,
                "Choose a DAT file, a list of known dumps, to see what this is.",
            );
        }
        Some(Ok(n)) => {
            let s = if *n == 1 { "" } else { "s" };
            ui.colored_label(c64::TEXT_DIM, format!("Looked through {n} known file{s}."));
        }
        Some(Err(e)) => {
            ui.colored_label(c64::WARN, format!("The DAT can't be used: {e}"));
        }
    }
}

/// Every checksum as text, for the clipboard.
fn checksums(path: &Path, found: &[Identified]) -> String {
    let own = path.file_name().unwrap_or_default().to_string_lossy();
    let mut out = String::new();
    for f in found {
        if let Ok(s) = &f.sums {
            out += &format!(
                "{}\n  size {}\n  crc32 {}\n  md5 {}\n  sha1 {}\n",
                f.member.as_deref().unwrap_or(&own),
                s.size,
                s.crc32_hex(),
                s.md5_hex(),
                s.sha1_hex()
            );
        }
    }
    out
}
