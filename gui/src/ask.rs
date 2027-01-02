//! Asking for a file or folder in the system's file window (APP-45).
//!
//! rfd waits for the answer, and on Linux it must not wait on the UI thread:
//! a program that draws nothing and answers nothing for a few seconds is
//! reported as "not responding". So a question is a request with what to do
//! next ([`App::ask`]); the file window runs on its own thread, the window
//! goes on drawing (dimmed, taking no input, so nothing changes under the
//! question), and the answer is handed on in a later frame.
//!
//! Windows and macOS keep rfd's own waiting: their file windows look after
//! the program behind them, and macOS wants them on the main thread.

use crate::*;

/// What to ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    File,
    Files,
    Folder,
    Save,
}

impl Pick {
    /// Open the file window and wait for the answer; empty if cancelled.
    fn run(self, dialog: rfd::FileDialog) -> Vec<PathBuf> {
        match self {
            Pick::File => dialog.pick_file().into_iter().collect(),
            Pick::Files => dialog.pick_files().unwrap_or_default(),
            Pick::Folder => dialog.pick_folder().into_iter().collect(),
            Pick::Save => dialog.save_file().into_iter().collect(),
        }
    }
}

/// What to do with the chosen paths: never empty, one unless [`Pick::Files`].
type Then = Box<dyn FnOnce(&mut App, Vec<PathBuf>)>;

/// A question waiting for its answer.
pub(crate) struct Asking {
    pub(crate) pick: Pick,
    then: Then,
    /// The file window to open, until it's opened.
    dialog: Option<rfd::FileDialog>,
    /// Where its answer comes from.
    answer: Option<std::sync::mpsc::Receiver<Vec<PathBuf>>>,
}

/// "Save first" in the unsaved-changes question, whose saves may each ask
/// where to: how far it has got.
pub(crate) struct SaveFirst {
    /// The panes still to save.
    left: std::collections::VecDeque<Slot>,
}

impl App {
    /// Open a file window, and do `then` with the one path chosen. Nothing
    /// happens if it's cancelled.
    pub(crate) fn ask(
        &mut self,
        pick: Pick,
        dialog: rfd::FileDialog,
        then: impl FnOnce(&mut App, PathBuf) + 'static,
    ) {
        self.ask_many(pick, dialog, move |app, paths| {
            if let Some(p) = paths.into_iter().next() {
                then(app, p);
            }
        });
    }

    /// [`App::ask`] for several files.
    pub(crate) fn ask_many(
        &mut self,
        pick: Pick,
        dialog: rfd::FileDialog,
        then: impl FnOnce(&mut App, Vec<PathBuf>) + 'static,
    ) {
        // One question at a time; a second can only come from the same frame.
        if self.asking.is_some() {
            return;
        }
        self.asking = Some(Asking {
            pick,
            then: Box::new(then),
            dialog: Some(dialog),
            answer: None,
        });
    }

    /// Each frame: open the file window asked for, or take its answer.
    pub(crate) fn poll_asking(&mut self, ctx: &egui::Context) {
        let Some(asking) = &mut self.asking else {
            return;
        };
        if let Some(dialog) = asking.dialog.take() {
            // Tests answer for themselves.
            if cfg!(test) {
                return;
            }
            let pick = asking.pick;
            if cfg!(target_os = "linux") {
                let (tx, rx) = std::sync::mpsc::channel();
                asking.answer = Some(rx);
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(pick.run(dialog));
                    ctx.request_repaint();
                });
            } else {
                let paths = pick.run(dialog);
                self.answer(paths);
                ctx.request_repaint();
            }
            return;
        }
        use std::sync::mpsc::TryRecvError;
        match asking.answer.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(paths)) => self.answer(paths),
            // The thread died without an answer: as if cancelled.
            Some(Err(TryRecvError::Disconnected)) => self.answer(Vec::new()),
            Some(Err(TryRecvError::Empty)) => {
                // The thread wakes the window, but one that's hidden or
                // just starting may miss it.
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
            None => {}
        }
    }

    /// The question's answer: what was chosen, or nothing.
    pub(crate) fn answer(&mut self, paths: Vec<PathBuf>) {
        if let Some(asking) = self.asking.take() {
            if !paths.is_empty() {
                (asking.then)(self, paths);
            }
        }
    }

    /// While a file window is open, this window takes no input, as before
    /// when it was frozen: what the question is about must not change.
    /// Releases still count, so no key or button stays down.
    pub(crate) fn hold_input(&self, input: &mut egui::RawInput) {
        if self.asking.is_none() {
            return;
        }
        let before = input.events.len();
        input.events.retain(|e| {
            matches!(
                e,
                egui::Event::Key { pressed: false, .. }
                    | egui::Event::PointerButton { pressed: false, .. }
                    | egui::Event::PointerGone
                    | egui::Event::WindowFocused(_)
                    | egui::Event::Screenshot { .. }
            )
        });
        // Only in place of something: egui draws again after any event, so one
        // in every frame would draw flat out.
        if input.events.len() < before {
            input.events.push(egui::Event::PointerGone);
        }
        input.dropped_files.clear();
        input.hovered_files.clear();
    }

    /// Dim the window while a file window is open, and say why.
    pub(crate) fn asking_ui(&self, ctx: &egui::Context) {
        let Some(asking) = &self.asking else {
            return;
        };
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("asking"),
        ));
        painter.rect_filled(screen, 0.0, Color32::from_black_alpha(140));
        let text = match asking.pick {
            Pick::File => "Choose a file in the other window",
            Pick::Files => "Choose the files in the other window",
            Pick::Folder => "Choose a folder in the other window",
            Pick::Save => "Choose where to save in the other window",
        };
        let font = egui::TextStyle::Body.resolve(&ctx.style());
        let galley = painter.layout(
            text.to_string(),
            font,
            c64::text(),
            (screen.width() - 40.0).max(80.0),
        );
        let rect = egui::Align2::CENTER_CENTER.anchor_size(screen.center(), galley.size());
        painter.rect_filled(rect.expand(10.0), 0.0, c64::bg());
        painter.galley(rect.min, galley, c64::text());
        if asking.dialog.is_some() {
            // The next frame opens the file window.
            ctx.request_repaint();
        }
    }

    /// Do `f` with another pane in the focused one's place, and the same
    /// for what it does once its question is answered.
    pub(crate) fn with_slot(&mut self, slot: Slot, f: impl FnOnce(&mut App)) {
        let swap = move |app: &mut App| {
            let mut pane = std::mem::take(&mut app.pane);
            if let Some(other) = app.slot(slot).filter(|_| slot != Slot::Here) {
                std::mem::swap(&mut pane, other);
            }
            app.pane = pane;
        };
        let asked_before = self.asking.is_some();
        swap(self);
        f(self);
        swap(self);
        if asked_before {
            return;
        }
        if let Some(asking) = self.asking.take() {
            let then = asking.then;
            self.asking = Some(Asking {
                then: Box::new(move |app, paths| {
                    swap(app);
                    then(app, paths);
                    swap(app);
                }),
                ..asking
            });
        }
    }

    /// "Save first" was chosen: these are the panes to save. Quitting, the
    /// Sector and Hex Editors' changes are written to them first; if one
    /// can't be, nothing is saved and the question goes, to let the user see
    /// to it.
    pub(crate) fn start_save_first(&mut self, ctx: &egui::Context) {
        if matches!(self.confirm, Some(Confirm::Quit)) && !self.write_unwritten() {
            self.confirm = None;
            self.updates.restart = None;
            return;
        }
        let left = self.slots_at_risk().into();
        self.save_first = Some(SaveFirst { left });
        self.save_first(ctx);
    }

    /// The panes the unsaved-changes question is about: every one with
    /// unsaved changes when quitting, else the showing one.
    pub(crate) fn slots_at_risk(&self) -> Vec<Slot> {
        let mut slots = self.unsaved_slots();
        if !matches!(self.confirm, Some(Confirm::Quit)) {
            slots.retain(|&s| s == Slot::Here);
        }
        slots
    }

    /// "Save first": save each pane that needs it, one question at a time,
    /// then do what was waiting, if everything was saved.
    pub(crate) fn save_first(&mut self, ctx: &egui::Context) {
        while self.asking.is_none() {
            let Some(saving) = &mut self.save_first else {
                return;
            };
            if let Some(slot) = saving.left.pop_front() {
                self.with_slot(slot, App::save_pane);
                continue;
            }
            self.save_first = None;
            if !self.slots_at_risk().is_empty() {
                return;
            }
            match self.confirm.take() {
                Some(Confirm::CloseTab) => self.drop_tab(),
                Some(Confirm::Quit) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                None => {}
            }
        }
    }
}
