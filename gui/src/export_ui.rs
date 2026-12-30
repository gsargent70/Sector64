//! File > Export for a Device…: a collection copied for an SD2IEC, a Pi1541
//! or a Kung Fu Flash (`sector64::device`), on its own thread. Closing the
//! window doesn't stop it; Stop does, after the file it's on.

use crate::*;
use sector64::device::{self, Device, Outcome};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

/// What the export's thread says as it goes.
enum Msg {
    /// How many files there are to do.
    Total(usize),
    File(String, Outcome),
    End(Result<(), String>),
}

/// How an export went, or is going.
#[derive(Default)]
pub(crate) struct Report {
    pub(crate) written: usize,
    pub(crate) same: usize,
    pub(crate) left: usize,
    /// What was left out or changed on the way: whether it was left out,
    /// and the line saying so.
    pub(crate) lines: Vec<(bool, String)>,
    /// Set when it's over.
    pub(crate) end: Option<Result<(), String>>,
    stopped: bool,
}

impl Report {
    fn counts(&self) -> String {
        format!(
            "{} written, {} there already, {} left out",
            self.written, self.same, self.left
        )
    }

    fn add(&mut self, from: String, outcome: Outcome) {
        let name = Path::new(&from)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(from);
        match outcome {
            Outcome::Written(to, note) => {
                self.written += 1;
                if !note.is_empty() {
                    let to = to.file_name().unwrap_or_default().to_string_lossy();
                    self.lines.push((false, format!("{name} -> {to}: {note}")));
                }
            }
            Outcome::Same(_) => self.same += 1,
            Outcome::LeftOut(why) => {
                self.left += 1;
                self.lines
                    .push((true, format!("{name} was left out: {why}")));
            }
        }
    }
}

struct Job {
    rx: Receiver<Msg>,
    stop: Arc<AtomicBool>,
    total: Option<usize>,
}

/// The window's state, kept while it's closed.
pub(crate) struct Export {
    pub(crate) show: bool,
    pub(crate) device: Device,
    /// The folder to export, and the one (or card) to copy it to.
    pub(crate) from: String,
    pub(crate) to: String,
    /// A file browser program of the user's, if any.
    pub(crate) browser: String,
    pub(crate) subfolders: bool,
    pub(crate) replace: bool,
    job: Option<Job>,
    pub(crate) report: Option<Report>,
}

impl Default for Export {
    fn default() -> Self {
        Export {
            show: false,
            device: Device::Sd2iec,
            from: String::new(),
            to: String::new(),
            browser: String::new(),
            subfolders: true,
            replace: false,
            job: None,
            report: None,
        }
    }
}

impl Export {
    /// What's kept between runs.
    pub(crate) fn saved(&self) -> [String; 4] {
        [
            self.device.key().to_string(),
            self.from.clone(),
            self.to.clone(),
            self.browser.clone(),
        ]
    }

    pub(crate) fn restore(&mut self, [device, from, to, browser]: [String; 4]) {
        self.device = Device::from_key(&device).unwrap_or(Device::Sd2iec);
        (self.from, self.to, self.browser) = (from, to, browser);
    }

    pub(crate) fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub(crate) fn start(&mut self) {
        let opts = device::Options {
            device: self.device,
            out: PathBuf::from(&self.to),
            browser: (!self.browser.is_empty() && self.device.takes_browser())
                .then(|| PathBuf::from(&self.browser)),
            replace: self.replace,
        };
        let (from, subfolders) = (PathBuf::from(&self.from), self.subfolders);
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::spawn(move || {
            let there = if from.is_dir() {
                Ok(())
            } else {
                Err(format!("there's no folder {}", from.display()))
            };
            let files = there.and_then(|_| device::inputs(&[from], subfolders, &opts.out));
            let end = files.and_then(|files| {
                if files.is_empty() {
                    return Err("there are no disk images, archives or programs in it".into());
                }
                let _ = tx.send(Msg::Total(files.len()));
                device::export(&opts, &files, |from, outcome| {
                    tx.send(Msg::File(from.to_string(), outcome)).is_ok()
                        && !stopped.load(Ordering::SeqCst)
                })
            });
            let _ = tx.send(Msg::End(end));
        });
        self.report = Some(Report::default());
        self.job = Some(Job {
            rx,
            stop,
            total: None,
        });
    }

    pub(crate) fn stop(&mut self) {
        if let Some(job) = &self.job {
            job.stop.store(true, Ordering::SeqCst);
            if let Some(r) = &mut self.report {
                r.stopped = true;
            }
        }
    }

    /// Take in what the thread has said. When it has finished, the status
    /// line's text for it.
    pub(crate) fn poll(&mut self) -> Option<String> {
        let (job, report) = (self.job.as_mut()?, self.report.as_mut()?);
        loop {
            match job.rx.try_recv() {
                Ok(Msg::Total(n)) => job.total = Some(n),
                Ok(Msg::File(from, outcome)) => report.add(from, outcome),
                Ok(Msg::End(end)) => {
                    report.end = Some(end);
                    break;
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    report.end = Some(Err("it stopped unexpectedly".into()));
                    break;
                }
            }
        }
        self.job = None;
        let device = self.device.name();
        Some(match &report.end {
            Some(Err(e)) => format!("Export failed: {e}"),
            _ if report.stopped => format!("Export stopped: {}", report.counts()),
            _ => format!("Exported for {device}: {}", report.counts()),
        })
    }
}

/// Which path a Choose button is for.
#[derive(Clone, Copy)]
enum Choose {
    From,
    To,
    Browser,
}

impl App {
    /// Open the window, on the open file's folder the first time.
    pub(crate) fn show_export(&mut self) {
        if self.export.from.is_empty() {
            let open = self.pane.opened_path.as_deref().map(Path::new);
            if let Some(dir) = open.and_then(Path::parent) {
                self.export.from = dir.display().to_string();
            }
        }
        self.export.show = true;
    }

    pub(crate) fn export_window(&mut self, ctx: &egui::Context) {
        if let Some(done) = self.export.poll() {
            self.status = done;
        }
        if self.export.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if !self.export.show {
            return;
        }
        let screen = ctx.screen_rect();
        let (mut close, mut start, mut stop, mut choose) = (false, false, false, None);
        let x = &mut self.export;
        egui::Window::new(
            egui::RichText::new("EXPORT FOR A DEVICE")
                .color(c64::accent())
                .strong(),
        )
        .collapsible(false)
        .resizable(false)
        .max_height(screen.height() - 60.0)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_width(760.0_f32.min(screen.width() - 60.0));
            ui.add_enabled_ui(!x.busy(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("For:");
                    for d in Device::ALL {
                        ui.radio_value(&mut x.device, d, d.name());
                    }
                });
                ui.add_space(4.0);
                let mut path = |ui: &mut egui::Ui, title: &str, shown: &str, what, tip: &str| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(title);
                        if shown.is_empty() {
                            ui.colored_label(c64::text_dim(), "none chosen");
                        } else {
                            ui.label(shown);
                        }
                        if ui.button("Choose…").on_hover_text(tip).clicked() {
                            choose = Some(what);
                        }
                    });
                };
                path(
                    ui,
                    "Copy from:",
                    &x.from,
                    Choose::From,
                    "the folder of disk images to export",
                );
                path(
                    ui,
                    "Copy to:",
                    &x.to,
                    Choose::To,
                    "the SD card, or a folder to copy to it later",
                );
                if x.device.takes_browser() {
                    path(
                        ui,
                        "File browser:",
                        &x.browser,
                        Choose::Browser,
                        "a program such as FB64 or CBM-Browser that you have: \
                         it's copied first, so LOAD\"*\",8 loads it",
                    );
                    if !x.browser.is_empty() && ui.button("No File Browser").clicked() {
                        x.browser.clear();
                    }
                } else {
                    ui.colored_label(c64::text_dim(), "Kung Fu Flash has its own file browser.");
                }
                ui.add_space(4.0);
                ui.checkbox(&mut x.subfolders, "Folders inside it too");
                ui.checkbox(&mut x.replace, "Replace files there that differ")
                    .on_hover_text("off, a game saved to on the card is left alone");
            });
            ui.separator();
            if let Some(r) = &x.report {
                report_ui(ui, r, x.job.as_ref().and_then(|j| j.total));
                ui.separator();
            }
            ui.horizontal(|ui| {
                if x.busy() {
                    stop = ui.button("Stop").clicked();
                } else {
                    let ready = !x.from.is_empty() && !x.to.is_empty();
                    start = ui
                        .add_enabled(ready, egui::Button::new("Export"))
                        .on_disabled_hover_text("choose where to copy from and to")
                        .clicked();
                }
                close = ui.button("Close").clicked();
            });
        });
        if start {
            self.export.start();
        } else if stop {
            self.export.stop();
        } else if close {
            self.export.show = false;
        }
        if let Some(what) = choose {
            self.choose_for_export(what);
        }
    }

    fn choose_for_export(&mut self, what: Choose) {
        let (pick, title, now) = match what {
            Choose::From => (
                Pick::Folder,
                "Choose the folder to export",
                &self.export.from,
            ),
            Choose::To => (
                Pick::Folder,
                "Choose the SD card or folder to copy to",
                &self.export.to,
            ),
            Choose::Browser => (
                Pick::File,
                "Choose a file browser program",
                &self.export.browser,
            ),
        };
        let mut dlg = rfd::FileDialog::new().set_title(title);
        let now = Path::new(now);
        let at = match what {
            Choose::Browser => now.parent().unwrap_or(now),
            _ => now,
        };
        if !at.as_os_str().is_empty() {
            dlg = dlg.set_directory(at);
        }
        self.ask(pick, dlg, move |app, p| {
            let p = p.display().to_string();
            match what {
                Choose::From => app.export.from = p,
                Choose::To => app.export.to = p,
                Choose::Browser => app.export.browser = p,
            }
        });
    }
}

fn report_ui(ui: &mut egui::Ui, r: &Report, total: Option<usize>) {
    match &r.end {
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(match (r.stopped, total) {
                    (true, _) => "Stopping…".to_string(),
                    (_, None) => "Looking for files…".into(),
                    (_, Some(n)) => {
                        let s = if n == 1 { "" } else { "s" };
                        format!("{n} file{s} to do: {}", r.counts())
                    }
                });
            });
        }
        Some(Err(e)) => {
            ui.colored_label(c64::warn(), format!("Export failed: {e}"));
        }
        Some(Ok(())) => {
            let (what, col) = if r.stopped {
                ("Stopped", c64::warn())
            } else {
                ("Done", c64::ok())
            };
            ui.colored_label(col, format!("{what}: {}.", r.counts()));
        }
    }
    if r.lines.is_empty() {
        return;
    }
    let row = ui.text_style_height(&egui::TextStyle::Body);
    egui::ScrollArea::vertical()
        .id_salt("export_scroll")
        .max_height(220.0)
        .auto_shrink([false, true])
        .show_rows(ui, row, r.lines.len(), |ui, rows| {
            for (left, line) in &r.lines[rows] {
                let col = if *left { c64::warn() } else { c64::text_dim() };
                let text = egui::RichText::new(line).color(col);
                ui.add(egui::Label::new(text).truncate())
                    .on_hover_text(line);
            }
        });
}
