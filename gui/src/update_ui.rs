//! The update checker's windows and background jobs (APP-26): Help > Check
//! for Updates…, the one-time question on the first run, and the check at
//! start-up. The logic is in `update.rs`.

use crate::update::{self, Cadence, Found, InstallKind, Progress, Stage};
use crate::*;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

/// A download-and-install running: its progress, and its result to come.
type InstallJob = (Arc<Progress>, Receiver<Result<PathBuf, String>>);

/// Everything the update checker keeps.
#[derive(Default)]
pub(crate) struct Updates {
    /// How often to check by itself (saved).
    pub(crate) cadence: Cadence,
    /// When the last check answered, in seconds since 1970 (saved; 0 for
    /// never).
    pub(crate) last_check: u64,
    /// A version the user chose to skip (saved): automatic checks don't
    /// show it again.
    pub(crate) skip: String,
    /// Whether the first-run question has been answered (saved).
    pub(crate) asked: bool,
    /// The first-run question is showing.
    pub(crate) ask_now: bool,
    /// The Check for Updates window is open.
    pub(crate) show: bool,
    /// How this copy was installed; worked out once, at start-up.
    pub(crate) kind: Option<InstallKind>,
    /// A check running in the background, and whether it was automatic.
    checking: Option<(Receiver<Result<Found, String>>, bool)>,
    /// What the last check found.
    pub(crate) found: Option<Result<Found, String>>,
    /// A download-and-install running in the background.
    job: Option<InstallJob>,
    /// How the last download-and-install went: the program to start, or why
    /// not.
    pub(crate) installed: Option<Result<PathBuf, String>>,
    /// Start this program once the window has closed (Restart Now).
    pub(crate) restart: Option<PathBuf>,
    /// The public key downloads are checked with: the built-in one, except
    /// in tests.
    pub(crate) key: String,
    /// Where to ask: GitHub's and itch.io's addresses, or a test's.
    pub(crate) github_url: String,
    pub(crate) itch_url: String,
}

impl Updates {
    /// Whether something is running in the background.
    pub(crate) fn busy(&self) -> bool {
        self.checking.is_some() || self.job.is_some()
    }

    /// The release found, when it's newer than this copy.
    pub(crate) fn newer(&self) -> Option<&Found> {
        match &self.found {
            Some(Ok(f)) if update::is_newer(f.version(), update::VERSION) => Some(f),
            _ => None,
        }
    }
}

impl App {
    /// Load the update settings, work out how this copy was installed, tidy
    /// up after an earlier update, and start an automatic check if one is
    /// due. `storage` is `None` in tests, which never check.
    pub(crate) fn init_updates(&mut self, storage: Option<&dyn eframe::Storage>) {
        self.init_updates_at(
            storage,
            update::now_secs(),
            update::github_url(),
            update::itch_url(),
        );
    }

    /// [`App::init_updates`] as if started at `now` (seconds since 1970),
    /// asking `github_url` and `itch_url`: tests start it on other days,
    /// against a server of their own.
    pub(crate) fn init_updates_at(
        &mut self,
        storage: Option<&dyn eframe::Storage>,
        now: u64,
        github_url: String,
        itch_url: String,
    ) {
        let u = &mut self.updates;
        u.key = update::PUBLIC_KEY.to_string();
        u.github_url = github_url;
        u.itch_url = itch_url;
        let Some(s) = storage else { return };
        u.cadence = eframe::get_value::<u8>(s, "update_cadence")
            .map(Cadence::from_code)
            .unwrap_or_default();
        u.last_check = eframe::get_value(s, "update_last_check").unwrap_or(0);
        u.skip = eframe::get_value(s, "update_skip").unwrap_or_default();
        u.asked = eframe::get_value(s, "update_asked").unwrap_or(false);
        u.ask_now = !u.asked;
        let kind = std::env::current_exe()
            .map(|exe| {
                let exe = exe.canonicalize().unwrap_or(exe);
                update::running_copy(&exe, &|k| std::env::var_os(k), &update::folder_writable)
            })
            .unwrap_or_else(|_| InstallKind::Elsewhere("its location isn't known".into()));
        if let InstallKind::Package { root, .. } = &kind {
            update::clean_up(root);
        }
        u.kind = Some(kind);
        if u.cadence.due(u.last_check, now) {
            self.start_update_check(true);
        }
    }

    pub(crate) fn save_updates(&self, storage: &mut dyn eframe::Storage) {
        let u = &self.updates;
        eframe::set_value(storage, "update_cadence", &u.cadence.code());
        eframe::set_value(storage, "update_last_check", &u.last_check);
        eframe::set_value(storage, "update_skip", &u.skip);
        eframe::set_value(storage, "update_asked", &u.asked);
    }

    /// Ask for the newest version in the background. An automatic check
    /// stays quiet unless there's a version to offer.
    pub(crate) fn start_update_check(&mut self, automatic: bool) {
        if self.updates.checking.is_some() {
            return;
        }
        let kind = self
            .updates
            .kind
            .clone()
            .unwrap_or_else(|| InstallKind::Elsewhere("its location isn't known".into()));
        let (github, itch) = (
            self.updates.github_url.clone(),
            self.updates.itch_url.clone(),
        );
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(update::fetch_latest(&kind, &github, &itch));
        });
        self.updates.checking = Some((rx, automatic));
        if !automatic {
            self.updates.found = None;
        }
    }

    /// Download, check and install the release found, in the background.
    pub(crate) fn start_update_install(&mut self) {
        let u = &mut self.updates;
        let (Some(Found::GitHub(release)), Some(kind)) = (u.newer().cloned(), u.kind.clone())
        else {
            return;
        };
        let progress = Arc::new(Progress::default());
        let (tx, rx) = std::sync::mpsc::channel();
        let (p, key) = (progress.clone(), u.key.clone());
        std::thread::spawn(move || {
            let _ = tx.send(update::download_and_install(&release, &kind, &key, &p));
        });
        u.installed = None;
        u.job = Some((progress, rx));
    }

    /// Sector64 is closing: wait for an update that has begun to replace its
    /// files (it takes a second or so), as half a copy may not start. One
    /// that's still downloading just stops.
    pub(crate) fn finish_update(&mut self) {
        let Some((progress, rx)) = self.updates.job.take() else {
            return;
        };
        if progress.leave() {
            let _ = rx.recv_timeout(std::time::Duration::from_secs(60));
        }
    }

    /// Take the results of finished background jobs. Returns whether any is
    /// still running.
    pub(crate) fn poll_updates(&mut self) -> bool {
        let u = &mut self.updates;
        if let Some((rx, automatic)) = &u.checking {
            let automatic = *automatic;
            let result = match rx.try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("the check stopped".into())),
            };
            if let Some(result) = result {
                u.checking = None;
                if result.is_ok() {
                    u.last_check = update::now_secs();
                }
                // An automatic check only speaks up for a new version the
                // user hasn't skipped.
                let offer = matches!(&result, Ok(f)
                    if update::is_newer(f.version(), update::VERSION) && f.version() != u.skip);
                if !automatic || offer {
                    u.found = Some(result);
                }
                if automatic && offer {
                    u.show = true;
                }
            }
        }
        if let Some((_, rx)) = &u.job {
            let result = match rx.try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("the update stopped".into())),
            };
            if let Some(result) = result {
                u.job = None;
                u.installed = Some(result);
            }
        }
        u.busy()
    }

    /// The question on the first run: check for updates by itself or not.
    pub(crate) fn update_question_ui(&mut self, ctx: &egui::Context) {
        // Asked on the start screen, never over a file just opened, or the
        // reason one couldn't be: it waits (until a later start, if need be).
        let clear = |p: &Pane| p.nothing_open() && p.open_error.is_none();
        let start_screen =
            self.loading.is_none() && clear(&self.pane) && (!self.dual || clear(&self.back));
        if !self.updates.ask_now || !start_screen {
            return;
        }
        let mut answer = None;
        egui::Window::new(
            egui::RichText::new("CHECK FOR UPDATES?")
                .color(c64::accent())
                .strong(),
        )
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_max_width(460.0f32.min(ctx.screen_rect().width() - 60.0));
            ui.label(
                "Sector64 can look for a new version once a week and tell you \
                 when there is one. It asks GitHub (or itch.io, if the itch app \
                 installed it) for the newest version number; nothing about you \
                 or your files is sent.",
            );
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "You can change this, or check now, in Help > Check for Updates.",
                )
                .color(c64::text_dim()),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Check weekly").clicked() {
                    answer = Some(Cadence::Weekly);
                }
                if ui.button("Don't check").clicked() {
                    answer = Some(Cadence::Off);
                }
            });
        });
        if let Some(c) = answer {
            self.updates.cadence = c;
            self.updates.asked = true;
            self.updates.ask_now = false;
            // The week starts now: the first check is a week away.
            self.updates.last_check = update::now_secs();
        }
    }

    /// Help > Check for Updates…: the setting, the check and what it found.
    /// Returns whether Restart Now was pressed.
    pub(crate) fn update_window_ui(&mut self, ctx: &egui::Context) -> bool {
        if !self.updates.show {
            return false;
        }
        let mut open = true;
        let mut check = false;
        let mut install = false;
        let mut restart = false;
        let screen = ctx.screen_rect();
        egui::Window::new(
            egui::RichText::new("CHECK FOR UPDATES")
                .color(c64::accent())
                .strong(),
        )
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .max_height(screen.height() - 60.0)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            let width = 520.0f32.min(screen.width() - 60.0);
            ui.set_min_width(width);
            ui.set_max_width(width);
            let u = &mut self.updates;
            ui.label(format!("This is Sector64 {}.", update::VERSION));
            ui.horizontal(|ui| {
                ui.label("Check by itself:");
                egui::ComboBox::from_id_salt("update_cadence")
                    .selected_text(u.cadence.label())
                    .show_ui(ui, |ui| {
                        for c in Cadence::ALL {
                            ui.selectable_value(&mut u.cadence, c, c.label());
                        }
                    });
            });
            u.asked = true;
            let last = update::ago(u.last_check, update::now_secs());
            ui.label(
                egui::RichText::new(format!(
                    "Last checked: {last}. It asks {} for the newest version \
                     number; nothing about you or your files is sent.",
                    if matches!(u.kind, Some(InstallKind::Itch { .. })) {
                        "itch.io"
                    } else {
                        "GitHub"
                    }
                ))
                .color(c64::text_dim()),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let busy = u.busy();
                if ui
                    .add_enabled(!busy, egui::Button::new("Check Now"))
                    .clicked()
                {
                    check = true;
                }
                if u.checking.is_some() {
                    ui.spinner();
                    ui.label("Checking…");
                }
            });
            ui.add_space(6.0);
            match &u.found {
                None => {}
                Some(Err(why)) => {
                    ui.colored_label(c64::warn(), format!("The check didn't work: {why}."));
                    ui.label("Check your connection and try again.");
                }
                Some(Ok(f)) if !update::is_newer(f.version(), update::VERSION) => {
                    ui.colored_label(
                        c64::ok(),
                        format!("You have the newest version ({}).", update::VERSION),
                    );
                }
                Some(Ok(f)) => {
                    let version = f.version().to_string();
                    ui.colored_label(c64::ok(), format!("Sector64 {version} is out."));
                    if let Found::GitHub(r) = f {
                        if !r.notes.trim().is_empty() {
                            egui::ScrollArea::vertical()
                                .max_height(220.0)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(update::notes_text(&r.notes));
                                });
                        }
                    }
                    ui.add_space(6.0);
                    found_actions(ui, u, &version, &mut install, &mut restart);
                }
            }
        });
        if !open {
            self.updates.show = false;
        }
        if check {
            self.start_update_check(false);
        }
        if install {
            self.start_update_install();
        }
        restart
    }
}

/// The buttons and progress under a newer version: install it here, or
/// where to get it.
fn found_actions(
    ui: &mut egui::Ui,
    u: &mut Updates,
    version: &str,
    install: &mut bool,
    restart: &mut bool,
) {
    if let Some((p, _)) = &u.job {
        let (got, total) = (
            p.got.load(std::sync::atomic::Ordering::Relaxed),
            p.total.load(std::sync::atomic::Ordering::Relaxed),
        );
        let text = match p.stage() {
            Stage::Downloading if total > 0 => format!(
                "Downloading… {:.1} of {:.1} MB",
                got as f64 / 1e6,
                total as f64 / 1e6
            ),
            Stage::Downloading => format!("Downloading… {:.1} MB", got as f64 / 1e6),
            Stage::Checking => "Checking its signature…".to_string(),
            Stage::Installing => "Installing…".to_string(),
        };
        ui.label(egui::RichText::new(text).color(c64::text_dim()));
        let frac = if total > 0 {
            got as f32 / total as f32
        } else {
            0.0
        };
        ui.add(egui::ProgressBar::new(frac).animate(p.stage() != Stage::Downloading));
        return;
    }
    match &u.installed {
        Some(Ok(program)) => {
            ui.colored_label(
                c64::ok(),
                format!("Sector64 {version} is installed. Restart to use it."),
            );
            ui.horizontal(|ui| {
                if ui.button("Restart Now").clicked() {
                    u.restart = Some(program.clone());
                    *restart = true;
                }
                if ui.button("Later").clicked() {
                    u.show = false;
                }
            });
            return;
        }
        Some(Err(why)) => {
            ui.colored_label(c64::warn(), format!("The update didn't install: {why}"));
        }
        None => {}
    }
    ui.horizontal(|ui| match u.kind.clone() {
        Some(InstallKind::Package { .. }) => {
            if ui.button("Download and Install").clicked() {
                *install = true;
            }
            skip_button(ui, u, version);
        }
        Some(InstallKind::Itch { .. }) => {
            ui.label("Update it from the itch app.");
            if ui.button("Open itch.io Page").clicked() {
                update::open_url(update::ITCH_PAGE);
            }
            skip_button(ui, u, version);
        }
        _ => {
            if ui.button("Open Download Page").clicked() {
                update::open_url(update::RELEASES_PAGE);
            }
            skip_button(ui, u, version);
        }
    });
    let note = match &u.kind {
        Some(InstallKind::Package { .. }) => "It downloads the package from GitHub, checks its \
            signature, and replaces the files in this copy's folder."
            .to_string(),
        Some(InstallKind::Elsewhere(why)) => format!("This copy can't update itself: {why}."),
        _ => String::new(),
    };
    if !note.is_empty() {
        ui.label(egui::RichText::new(note).color(c64::text_dim()));
    }
}

fn skip_button(ui: &mut egui::Ui, u: &mut Updates, version: &str) {
    if ui
        .button("Skip This Version")
        .on_hover_text("don't offer this version when checking by itself")
        .clicked()
    {
        u.skip = version.to_string();
        u.show = false;
    }
}
