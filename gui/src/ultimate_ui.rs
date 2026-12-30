//! Tools > Send to Ultimate… (TOOL-04): the window, and the background job
//! that talks to the device so the window never waits on the network. The
//! requests themselves are in `ultimate.rs`.

use std::sync::mpsc::{Receiver, TryRecvError};

use crate::ultimate::{self, Mode, Target};
use crate::*;

/// What to do on the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Send {
    /// Ask what it is.
    Test,
    /// Run the selected program.
    Run,
    /// Put the open disk in a drive.
    Mount,
}

/// The window's state, kept while it's closed.
pub(crate) struct Ultimate {
    pub(crate) show: bool,
    pub(crate) address: String,
    /// The device's network password. Kept until the program closes, never
    /// saved.
    pub(crate) password: String,
    /// Drive A or B.
    pub(crate) drive: char,
    pub(crate) mode: Mode,
    job: Option<Receiver<Result<String, String>>>,
    /// How the last request went.
    pub(crate) result: Option<Result<String, String>>,
}

impl Default for Ultimate {
    fn default() -> Self {
        Ultimate {
            show: false,
            address: String::new(),
            password: String::new(),
            drive: 'a',
            mode: Mode::ReadOnly,
            job: None,
            result: None,
        }
    }
}

impl Ultimate {
    /// What's kept between runs: the address, the drive and the mode. Not
    /// the password.
    pub(crate) fn saved(&self) -> [String; 3] {
        let mode = match self.mode {
            Mode::ReadOnly => "readonly",
            Mode::Unlinked => "unlinked",
        };
        [self.address.clone(), self.drive.to_string(), mode.into()]
    }

    pub(crate) fn restore(&mut self, [address, drive, mode]: [String; 3]) {
        self.address = address;
        self.drive = if drive == "b" { 'b' } else { 'a' };
        self.mode = if mode == "unlinked" {
            Mode::Unlinked
        } else {
            Mode::ReadOnly
        };
    }

    pub(crate) fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn target(&self) -> Target {
        Target {
            address: self.address.clone(),
            password: self.password.clone(),
        }
    }

    /// The finished job's result, once.
    fn poll(&mut self) -> Option<Result<String, String>> {
        let done = match self.job.as_ref()?.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("The request stopped without an answer".into()),
        };
        self.job = None;
        self.result = Some(done.clone());
        Some(done)
    }
}

impl App {
    /// The selected program, if the selection is one: its name and bytes.
    fn selected_program(&self) -> Option<(String, &[u8])> {
        let node = self.pane.selected.and_then(|i| self.pane.nodes.get(i))?;
        let data = node.data.as_ref().ok()?;
        (node.badge.eq_ignore_ascii_case("prg") && data.len() >= 3)
            .then(|| (node.name.clone(), data.as_slice()))
    }

    /// Start `what` on the device. The answer comes through
    /// [`App::ultimate_poll`].
    pub(crate) fn ultimate_send(&mut self, what: Send) {
        if self.ultimate.busy() {
            return;
        }
        let target = self.ultimate.target();
        let (drive, mode) = (self.ultimate.drive, self.ultimate.mode);
        // Everything the job needs is worked out here, so it only has the
        // request to make.
        let job: Result<Box<dyn FnOnce() -> Result<String, String> + std::marker::Send>, String> =
            match what {
                Send::Test => Ok(Box::new(move || {
                    ultimate::info(&target).map(|i| format!("{} answered", i.sentence()))
                })),
                Send::Run => match self.selected_program() {
                    Some((name, prg)) => {
                        let prg = prg.to_vec();
                        Ok(Box::new(move || {
                            ultimate::run_prg(&target, &prg)
                                .map(|()| format!("Sent \"{name}\" to the Ultimate to run"))
                        }))
                    }
                    None => Err("Select a program (a PRG file) to run on the Ultimate".into()),
                },
                Send::Mount => match self.pane.map_disk() {
                    Some(disk) => ultimate::disk_type(disk).map(|kind| {
                        let image = disk.image_bytes().to_vec();
                        let name = disk.header().map(|h| h.name).unwrap_or_default();
                        let letter = drive.to_ascii_uppercase();
                        Box::new(move || {
                            ultimate::mount(&target, drive, kind, mode, &image).map(|()| {
                                format!("Put \"{name}\" in the Ultimate's drive {letter}")
                            })
                        })
                            as Box<dyn FnOnce() -> Result<String, String> + std::marker::Send>
                    }),
                    None => Err("Open a disk image to put in the Ultimate's drive".into()),
                },
            };
        // A bad address is said at once, not after a thread has started.
        let job = job.and_then(|j| ultimate::base_url(&self.ultimate.address).map(|_| j));
        match job {
            Ok(job) => {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(job());
                });
                self.ultimate.job = Some(rx);
                self.ultimate.result = None;
                self.status = "Talking to the Ultimate…".into();
            }
            Err(e) => {
                self.status = e.clone();
                self.ultimate.result = Some(Err(e));
            }
        }
    }

    /// Take the answer of a finished request into the status line.
    pub(crate) fn ultimate_poll(&mut self) -> bool {
        match self.ultimate.poll() {
            Some(Ok(done)) | Some(Err(done)) => {
                self.status = done;
                true
            }
            None => false,
        }
    }

    pub(crate) fn ultimate_window(&mut self, ctx: &egui::Context) {
        self.ultimate_poll();
        if self.ultimate.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if !self.ultimate.show {
            return;
        }
        let program = self.selected_program().map(|(name, _)| name);
        let disk = self.pane.map_disk().map(|d| {
            let name = d.header().map(|h| h.name).unwrap_or_default();
            (name, ultimate::disk_type(d))
        });
        let screen = ctx.screen_rect();
        let (mut close, mut send) = (false, None);
        let x = &mut self.ultimate;
        egui::Window::new(
            egui::RichText::new("SEND TO ULTIMATE")
                .color(c64::accent())
                .strong(),
        )
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_width(760.0_f32.min(screen.width() - 60.0));
            ui.label(
                egui::RichText::new(
                    "A 1541 Ultimate-II+, Ultimate 64 or C64 Ultimate on your network. It \
                     needs its network on and, in its Network Settings, the web remote \
                     control enabled.",
                )
                .color(c64::text_dim()),
            );
            ui.add_space(4.0);
            ui.add_enabled_ui(!x.busy(), |ui| {
                egui::Grid::new("ultimate_where")
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.label("Address:");
                        ui.add(
                            egui::TextEdit::singleline(&mut x.address)
                                .id(egui::Id::new("ultimate_address"))
                                .hint_text("name or IP number")
                                .desired_width(400.0),
                        );
                        ui.end_row();
                        ui.label("Network password:");
                        ui.add(
                            egui::TextEdit::singleline(&mut x.password)
                                .id(egui::Id::new("ultimate_password"))
                                .password(true)
                                .hint_text("if it has one")
                                .desired_width(400.0),
                        )
                        .on_hover_text("kept until Sector64 closes, never saved");
                        ui.end_row();
                    });
                ui.add_space(4.0);
                if ui
                    .button("Test")
                    .on_hover_text("ask the Ultimate what it is, to see the address is right")
                    .clicked()
                {
                    send = Some(Send::Test);
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    let label = match &program {
                        Some(name) => format!("Run \"{name}\""),
                        None => "Run Selected Program".to_string(),
                    };
                    if ui
                        .add_enabled(program.is_some(), egui::Button::new(label))
                        .on_hover_text(
                            "load the selected program into the C64's memory and run it; \
                             what the C64 was doing is lost",
                        )
                        .on_disabled_hover_text("select a program (a PRG file) first")
                        .clicked()
                    {
                        send = Some(Send::Run);
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let (label, ok, why) = match &disk {
                        Some((name, Ok(_))) => (format!("Mount \"{name}\""), true, String::new()),
                        Some((_, Err(why))) => ("Mount Open Disk".to_string(), false, why.clone()),
                        None => (
                            "Mount Open Disk".to_string(),
                            false,
                            "open a disk image first".to_string(),
                        ),
                    };
                    if ui
                        .add_enabled(ok, egui::Button::new(label))
                        .on_hover_text(
                            "put the open disk, as it is now, in the Ultimate's drive; the \
                             disk that was in it comes out",
                        )
                        .on_disabled_hover_text(why)
                        .clicked()
                    {
                        send = Some(Send::Mount);
                    }
                    ui.label("in drive");
                    ui.radio_value(&mut x.drive, 'a', "A");
                    ui.radio_value(&mut x.drive, 'b', "B");
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("The C64 sees it as:");
                    for mode in [Mode::ReadOnly, Mode::Unlinked] {
                        ui.radio_value(&mut x.mode, mode, mode.label());
                    }
                });
            });
            ui.separator();
            match (&x.result, x.busy()) {
                (_, true) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Talking to the Ultimate…");
                    });
                }
                (Some(Ok(done)), _) => {
                    ui.colored_label(c64::ok(), done);
                }
                (Some(Err(why)), _) => {
                    ui.colored_label(c64::warn(), why);
                }
                (None, _) => {
                    ui.colored_label(c64::text_dim(), "Nothing sent yet.");
                }
            }
            ui.add_space(4.0);
            close = ui.button("Close").clicked();
        });
        if let Some(what) = send {
            self.ultimate_send(what);
        } else if close {
            self.ultimate.show = false;
        }
    }
}
