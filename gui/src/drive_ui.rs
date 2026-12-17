//! Real drives (TOOL-03): the Real Drive window and the jobs it runs in the
//! background. The command lines and output reading are in `drive.rs`.

use crate::drive::{self, Console, Format, Step};
use crate::*;
use std::io::Read as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

/// What a job's thread and the window share.
#[derive(Default)]
pub(crate) struct Shared {
    pub(crate) console: Console,
    /// How far the running step has got (0 to 1), when its output says.
    pub(crate) progress: Option<f32>,
}

/// How a job that worked ended.
#[derive(Debug, PartialEq)]
pub(crate) struct Ended {
    /// The drive's last status, when the job read it.
    pub(crate) drive: Option<String>,
    /// The disk image read in, to open.
    pub(crate) open: Option<PathBuf>,
}

/// What to do once a job has worked.
pub(crate) enum After {
    Nothing,
    /// Copy the image read into the temporary folder to where the user
    /// chose, and open it.
    Open {
        read: PathBuf,
        to: PathBuf,
    },
}

/// A job to start: what it's called, the programs it runs and where.
pub(crate) struct Plan {
    pub(crate) title: String,
    pub(crate) steps: Vec<Step>,
    /// The folder the programs run in.
    pub(crate) cwd: PathBuf,
    /// A temporary folder to remove when it ends.
    pub(crate) temp: Option<PathBuf>,
    /// How many tracks a nibtools step goes through, for its progress.
    pub(crate) tracks: f32,
    pub(crate) after: After,
    /// Look for the disk's tracks first (reading a D64).
    pub(crate) check: Option<TrackCheck>,
}

/// Before a D64 is read: find which tracks the disk has, so none that
/// isn't there is waited for (TOOL-11).
#[derive(Clone)]
pub(crate) struct TrackCheck {
    pub(crate) unit: u8,
    /// How many tracks the user asked for.
    pub(crate) tracks: u8,
    /// The image the read makes.
    pub(crate) image: String,
}

/// A job running in the background.
pub(crate) struct Job {
    /// What it's doing, for the window and the status line ("Writing
    /// games.d64 to drive 8").
    pub(crate) title: String,
    shared: Arc<Mutex<Shared>>,
    cancel: Arc<AtomicBool>,
    /// How it ended: Ok with the drive's last status, if it gave one.
    done: Receiver<Result<Option<String>, String>>,
    after: After,
    /// Its temporary folder, removed when it ends.
    temp: Option<PathBuf>,
}

/// A step waiting for the user's OK, since it changes the disk.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Pending {
    /// Write the open disk (in this format) over the disk in the drive.
    Write(Format),
    /// Send this DOS command.
    Command(String),
}

/// Everything the Real Drive window keeps.
pub(crate) struct DriveState {
    /// The window is open.
    pub(crate) show: bool,
    /// The drive's number (saved).
    pub(crate) unit: u8,
    /// The folder holding OpenCBM's tools, when they aren't on the PATH
    /// (saved).
    pub(crate) dir: String,
    /// The format Read from Drive makes.
    pub(crate) read_format: Format,
    /// The DOS command being typed.
    pub(crate) command: String,
    pub(crate) pending: Option<Pending>,
    pub(crate) job: Option<Job>,
    /// The output of the jobs so far (the running one's lives in its
    /// `Shared` until it ends).
    pub(crate) console: Arc<Mutex<Shared>>,
    /// Where the next read's temporary folder goes (tests point it
    /// elsewhere).
    pub(crate) temp_root: PathBuf,
}

impl Default for DriveState {
    fn default() -> Self {
        DriveState {
            show: false,
            unit: 8,
            dir: String::new(),
            read_format: Format::D64(35),
            command: String::new(),
            pending: None,
            job: None,
            console: Arc::default(),
            temp_root: std::env::temp_dir(),
        }
    }
}

impl DriveState {
    pub(crate) fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Stop the running job: the tools reset the drive bus on Ctrl+C, so
    /// they get that first, and are ended outright if they don't stop.
    pub(crate) fn cancel(&self) {
        if let Some(j) = &self.job {
            j.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// The tools a job needs that can't be found, by name.
    pub(crate) fn missing(&self, tools: &[&str]) -> Vec<&'static str> {
        [
            drive::CBMCTRL,
            drive::D64COPY,
            drive::IMGCOPY,
            drive::NIBREAD,
            drive::NIBWRITE,
            drive::NIBCONV,
        ]
        .into_iter()
        .filter(|t| tools.contains(t) && drive::find_tool(t, &self.dir).is_none())
        .collect()
    }

    /// Start a job in the background.
    pub(crate) fn start(&mut self, plan: Plan, ctx: Option<egui::Context>) -> Result<(), String> {
        let Plan {
            title,
            steps,
            cwd,
            temp,
            tracks,
            after,
            check,
        } = plan;
        let cbmctrl = drive::find_tool(drive::CBMCTRL, &self.dir);
        let mut programs = Vec::new();
        for s in &steps {
            let exe = drive::find_tool(s.program, &self.dir).ok_or_else(|| {
                format!(
                    "couldn't find {} (install OpenCBM{}, or choose the folder it's in)",
                    s.program,
                    if s.program.starts_with("nib") {
                        " and nibtools"
                    } else {
                        ""
                    }
                )
            })?;
            programs.push(exe);
        }
        let shared = self.console.clone();
        {
            let mut sh = shared.lock().unwrap();
            sh.progress = None;
            sh.console.note(&format!("— {title} —"));
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let (sh, c) = (shared.clone(), cancel.clone());
        std::thread::spawn(move || {
            // Ok with the drive's last status, when a step printed one.
            let mut result = Ok(None);
            let mut steps = steps;
            if let (Some(check), Some(exe)) = (&check, &cbmctrl) {
                match check_tracks(check, exe, &cwd, &sh, &c) {
                    Ok(t) => {
                        steps = drive::read_steps(Format::D64(t), &check.image, "", check.unit)
                    }
                    Err(e) => {
                        result = Err(e);
                        steps.clear();
                    }
                }
            }
            for (step, exe) in steps.iter().zip(&programs) {
                match run_step(step, exe, &cwd, tracks, &sh, &c, ctx.as_ref()) {
                    Ok(None) => {}
                    Ok(Some(status)) => result = Ok(Some(status)),
                    Err(e) => {
                        result = Err(e);
                        break;
                    }
                }
            }
            let _ = tx.send(result);
            if let Some(ctx) = &ctx {
                ctx.request_repaint();
            }
        });
        self.job = Some(Job {
            title,
            shared,
            cancel,
            done: rx,
            after,
            temp,
        });
        Ok(())
    }

    /// Whether the running job has ended: its title and how it went (the
    /// drive's last status, if it gave one, and a disk read in to open).
    /// Cleans up after it.
    pub(crate) fn poll(&mut self) -> Option<(String, Result<Ended, String>)> {
        let job = self.job.as_ref()?;
        let result = match job.done.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("the job stopped unexpectedly".into()),
        };
        let job = self.job.take()?;
        let result = result.and_then(|drive| {
            let open = match &job.after {
                After::Nothing => None,
                After::Open { read, to } => match std::fs::metadata(read) {
                    Ok(m) if m.len() > 0 => Some(
                        std::fs::copy(read, to)
                            .map(|_| to.clone())
                            .map_err(|e| format!("can't save {}: {e}", to.display()))?,
                    ),
                    _ => return Err("no disk image was made".into()),
                },
            };
            Ok(Ended { drive, open })
        });
        if let Some(t) = &job.temp {
            let _ = std::fs::remove_dir_all(t);
        }
        let mut sh = job.shared.lock().unwrap();
        sh.progress = None;
        match &result {
            Ok(_) => sh.console.note("Done."),
            Err(e) => sh.console.note(&format!("Failed: {e}.")),
        }
        Some((job.title, result))
    }
}

/// Find which tracks the disk in the drive has, and so how many to read.
/// An error when the disk isn't formatted, or the job was cancelled.
fn check_tracks(
    check: &TrackCheck,
    cbmctrl: &Path,
    cwd: &Path,
    shared: &Arc<Mutex<Shared>>,
    cancel: &AtomicBool,
) -> Result<u8, String> {
    let note = |text: &str| shared.lock().unwrap().console.note(text);
    note("Looking for the disk's tracks…");
    let found = find_tracks(
        &drive::tracks_to_check(check.tracks),
        check.unit,
        cbmctrl,
        cwd,
        cancel,
    );
    if cancel.load(Ordering::SeqCst) {
        return Err("cancelled".into());
    }
    let end = drive::tracks_to_read(check.tracks, &found)?;
    if end < check.tracks {
        note(&format!(
            "The disk ends at track {end}, so {end} tracks are read, not {}.",
            check.tracks
        ));
    }
    Ok(end)
}

/// Ask a 1541 (or a 1571 working as one) whether each track is there, by
/// having its controller look for any sector header: the track goes to
/// $0006, the seek job ($B0) to $0000, and the answer replaces the job. It
/// takes a fraction of a second a track and never waits for a track that's
/// missing. A read job ($80) won't do: the ROM has no sector count for
/// tracks past 35, and reading one that's there never ends. Stops at the first track the drive doesn't answer for.
fn find_tracks(
    tracks: &[u8],
    unit: u8,
    cbmctrl: &Path,
    cwd: &Path,
    cancel: &AtomicBool,
) -> Vec<(u8, Option<bool>)> {
    let u = unit.to_string();
    let run = |args: &[&str]| run_quietly(cbmctrl, args, cwd, cancel);
    let send = |address: &str, bytes: &[u8]| {
        std::fs::write(cwd.join("job.bin"), bytes).is_ok()
            && run(&["upload", &u, address, "job.bin"])
    };
    let ask = |track: u8| -> Option<bool> {
        if !send("0x0006", &[track, 0]) || !send("0x0000", &[0xB0]) {
            return None;
        }
        // The motor may have to start, and the head to find its place.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while std::time::Instant::now() < until {
            let _ = std::fs::remove_file(cwd.join("answer.bin"));
            if !run(&["download", &u, "0x0000", "1", "answer.bin"]) {
                return None;
            }
            let answer = std::fs::read(cwd.join("answer.bin")).ok()?;
            if let Some(there) = drive::track_there(*answer.first()?) {
                return Some(there);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        None
    };
    let mut found = Vec::new();
    // The drive learns the disk's ID, and where its head is.
    if run(&["command", "--", &u, "I0"]) {
        for &t in tracks {
            let there = ask(t);
            found.push((t, there));
            if there.is_none() {
                break;
            }
        }
    }
    for f in ["job.bin", "answer.bin"] {
        let _ = std::fs::remove_file(cwd.join(f));
    }
    found
}

/// Run a quick command without showing it; whether it worked. It's stopped
/// when the job is cancelled, or after 20 seconds.
fn run_quietly(exe: &Path, args: &[&str], cwd: &Path, cancel: &AtomicBool) -> bool {
    let Ok(mut child) = std::process::Command::new(exe)
        .args(args)
        .current_dir(cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return false;
    };
    let started = std::time::Instant::now();
    let mut interrupted: Option<std::time::Instant> = None;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success() && interrupted.is_none(),
            Ok(None) => {}
            Err(_) => return false,
        }
        let stop =
            cancel.load(Ordering::SeqCst) || started.elapsed() > std::time::Duration::from_secs(20);
        match interrupted {
            None if stop => {
                interrupt(&mut child);
                interrupted = Some(std::time::Instant::now());
            }
            Some(t) if t.elapsed() > std::time::Duration::from_secs(5) => {
                let _ = child.kill();
            }
            _ => {}
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Run one program, feeding its output to the console as it comes.
fn run_step(
    step: &Step,
    exe: &Path,
    cwd: &Path,
    tracks: f32,
    shared: &Arc<Mutex<Shared>>,
    cancel: &AtomicBool,
    ctx: Option<&egui::Context>,
) -> Result<Option<String>, String> {
    shared
        .lock()
        .unwrap()
        .console
        .note(&format!("$ {} {}", step.program, step.args.join(" ")));
    let mut child = unbuffered(exe)
        .args(&step.args)
        .current_dir(cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("can't start {}: {e}", exe.display()))?;
    let all = Arc::new(Mutex::new(String::new()));
    let readers: Vec<_> = [
        child
            .stdout
            .take()
            .map(|o| Box::new(o) as Box<dyn std::io::Read + Send>),
        child
            .stderr
            .take()
            .map(|e| Box::new(e) as Box<dyn std::io::Read + Send>),
    ]
    .into_iter()
    .enumerate()
    .filter_map(|(i, pipe)| pipe.map(|p| (i == 1, p)))
    .map(|(is_stderr, mut pipe)| {
        let (sh, all, ctx) = (shared.clone(), all.clone(), ctx.cloned());
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            // Both streams are read at once. stdout goes on as it comes, so
            // a progress line redrawn with \r shows live; stderr's messages
            // (written in pieces: "[Fatal] ", the text, "\n") go on as whole
            // lines above it, so neither breaks up the other's lines.
            let mut partial: Vec<u8> = Vec::new();
            loop {
                let n = pipe.read(&mut buf).unwrap_or(0);
                if !is_stderr {
                    if n == 0 {
                        break;
                    }
                    let text = String::from_utf8_lossy(&buf[..n]);
                    all.lock().unwrap().push_str(&text);
                    sh.lock().unwrap().console.feed(&text);
                } else {
                    partial.extend_from_slice(&buf[..n]);
                    let end = if n == 0 {
                        partial.len()
                    } else {
                        match partial.iter().rposition(|&b| b == b'\n') {
                            Some(e) => e + 1,
                            None => continue,
                        }
                    };
                    let whole: Vec<u8> = partial.drain(..end).collect();
                    let text = String::from_utf8_lossy(&whole);
                    {
                        let mut all = all.lock().unwrap();
                        let mut sh = sh.lock().unwrap();
                        for line in text.lines() {
                            let line = line.trim_end_matches('\r');
                            if !all.is_empty() && !all.ends_with('\n') {
                                all.push('\n');
                            }
                            all.push_str(line);
                            all.push('\n');
                            sh.console.insert_line(line);
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                let mut sh = sh.lock().unwrap();
                let latest = if sh.console.current.is_empty() {
                    sh.console.lines.last().cloned().unwrap_or_default()
                } else {
                    sh.console.current.clone()
                };
                if let Some(p) = drive::progress(&latest, tracks) {
                    sh.progress = Some(p);
                }
                drop(sh);
                if let Some(ctx) = &ctx {
                    ctx.request_repaint();
                }
            }
        })
    })
    .collect();
    let mut interrupted: Option<std::time::Instant> = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s),
            Ok(None) => {}
            Err(e) => break Err(e),
        }
        if cancel.load(Ordering::SeqCst) {
            match interrupted {
                None => {
                    interrupt(&mut child);
                    interrupted = Some(std::time::Instant::now());
                }
                Some(t) if t.elapsed() > std::time::Duration::from_secs(5) => {
                    let _ = child.kill();
                }
                _ => {}
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    };
    for r in readers {
        let _ = r.join();
    }
    if cancel.load(Ordering::SeqCst) {
        return Err(if step.writes {
            "cancelled; the disk in the drive may be half written".into()
        } else {
            "cancelled".into()
        });
    }
    let status = status.map_err(|e| format!("{} didn't finish: {e}", step.program))?;
    let all = all.lock().unwrap();
    if !status.success() {
        let last = all
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty() && !drive::is_noise(l))
            .unwrap_or("");
        return Err(match status.code() {
            Some(c) if last.is_empty() => format!("{} failed (exit code {c})", step.program),
            Some(c) => format!("{} failed (exit code {c}): {last}", step.program),
            None if crashed(&status) => format!(
                "{} crashed: that's a fault in the tool, not the disk",
                step.program
            ),
            None => format!("{} was stopped", step.program),
        });
    }
    if let Some(why) = drive::failure(step.program, &all) {
        return Err(why);
    }
    let status = drive::drive_status(&all);
    match status {
        Some((code, line)) if step.drive_error_fails && drive::is_drive_error(code) => {
            Err(format!("the drive says {line}"))
        }
        _ => Ok(status.map(|(_, line)| line)),
    }
}

/// Names the tools a button needs that aren't installed.
fn missing_label(ui: &mut egui::Ui, missing: &[&str]) {
    if !missing.is_empty() {
        ui.colored_label(
            c64::WARN,
            format!("needs {} (not found)", missing.join(" and ")),
        );
    }
}

/// A command that starts `exe` with its output unbuffered where that's
/// possible. nibtools print with C's stdio and never flush, so through a
/// pipe their output would come all at once at the end; `stdbuf` (GNU
/// coreutils, on Linux) turns the buffering off.
fn unbuffered(exe: &Path) -> std::process::Command {
    if cfg!(unix) {
        if let Some(stdbuf) = drive::find_tool("stdbuf", "") {
            let mut c = std::process::Command::new(stdbuf);
            c.args(["-o0", "-e0"]).arg(exe);
            return c;
        }
    }
    std::process::Command::new(exe)
}

/// Whether a tool died of a fault (a segfault, an abort) rather than being
/// stopped: imgcopy 0.4.99.104 segfaults reading a 1581 in warp mode.
fn crashed(status: &std::process::ExitStatus) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt as _;
        // SIGILL, SIGABRT, SIGBUS, SIGFPE, SIGSEGV.
        matches!(status.signal(), Some(4 | 6 | 7 | 8 | 11))
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        false
    }
}

/// Ask a tool to stop as Ctrl+C would, so it resets the drive bus.
fn interrupt(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let ok = std::process::Command::new("kill")
            .args(["-INT", &child.id().to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            return;
        }
    }
    let _ = child.kill();
}

impl App {
    /// What Write to Drive would write: the format, and the file's name.
    pub(crate) fn drive_write_plan(&self) -> Result<(Format, String), String> {
        let opened = self.pane.opened_path.as_deref().map(Path::new);
        let g64 = self.pane.read_only_disk
            && opened
                .and_then(|p| p.extension())
                .is_some_and(|e| e.eq_ignore_ascii_case("g64"));
        let format = drive::write_format(self.pane.map_disk().map(|d| d.geometry()), g64)?;
        let stem = opened
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .map(safe_file_name)
            .unwrap_or_else(|| "disk".into());
        Ok((format, format!("{stem}.{}", format.ext())))
    }

    /// A temporary folder for one job.
    fn drive_temp(&self) -> PathBuf {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        self.drive
            .temp_root
            .join(format!("sector64-drive-{}-{n}", std::process::id()))
    }

    /// Run one of the drive buttons' commands.
    pub(crate) fn drive_run(
        &mut self,
        title: String,
        steps: Vec<Step>,
        ctx: Option<egui::Context>,
    ) {
        let plan = Plan {
            title,
            steps,
            cwd: self.drive.temp_root.clone(),
            temp: None,
            tracks: 0.0,
            after: After::Nothing,
            check: None,
        };
        if let Err(e) = self.drive.start(plan, ctx) {
            self.status = format!("Real Drive: {e}");
        }
    }

    /// Write the open disk (with any unsaved edits) over the disk in the
    /// drive, from a temporary copy. The user has said yes.
    pub(crate) fn drive_write(&mut self, ctx: Option<egui::Context>) {
        let (format, name) = match self.drive_write_plan() {
            Ok(p) => p,
            Err(e) => {
                self.status = format!("Write to Drive: {e}");
                return;
            }
        };
        let bytes: Vec<u8> = if format == Format::G64 {
            // A G64 is written as the file it is, track by track.
            match self
                .pane
                .opened_path
                .as_deref()
                .map(std::fs::read)
                .unwrap_or_else(|| Err(std::io::ErrorKind::NotFound.into()))
            {
                Ok(b) => b,
                Err(e) => {
                    self.status = format!("Write to Drive failed: can't read the G64: {e}");
                    return;
                }
            }
        } else {
            match self.pane.map_disk() {
                Some(d) => d.image_bytes().to_vec(),
                None => return,
            }
        };
        let temp = self.drive_temp();
        let file = temp.join(&name);
        if let Err(e) = std::fs::create_dir_all(&temp).and_then(|_| std::fs::write(&file, &bytes)) {
            self.status = format!("Write to Drive failed: can't write {}: {e}", file.display());
            return;
        }
        let unit = self.drive.unit;
        let steps = drive::write_steps(format, &name, unit);
        let tracks = drive::nib_tracks(true, &bytes);
        let title = format!("Writing {name} to drive {unit}");
        let plan = Plan {
            title,
            steps,
            cwd: temp.clone(),
            temp: Some(temp.clone()),
            tracks,
            after: After::Nothing,
            check: None,
        };
        if let Err(e) = self.drive.start(plan, ctx) {
            let _ = std::fs::remove_dir_all(&temp);
            self.status = format!("Write to Drive: {e}");
        }
    }

    /// Read the disk in the drive into `to`, then open it.
    pub(crate) fn drive_read(&mut self, to: PathBuf, ctx: Option<egui::Context>) {
        let format = self.drive.read_format;
        let temp = self.drive_temp();
        if let Err(e) = std::fs::create_dir_all(&temp) {
            self.status = format!("Read from Drive failed: can't make a temporary folder: {e}");
            return;
        }
        let name = format!("disk.{}", format.ext());
        let unit = self.drive.unit;
        let steps = drive::read_steps(format, &name, "disk.nib", unit);
        let title = format!(
            "Reading drive {unit} into {}",
            to.file_name().unwrap_or_default().to_string_lossy()
        );
        let after = After::Open {
            read: temp.join(&name),
            to,
        };
        let tracks = drive::nib_tracks(false, &[]);
        let check = match format {
            Format::D64(tracks) => Some(TrackCheck {
                unit,
                tracks,
                image: name,
            }),
            _ => None,
        };
        let plan = Plan {
            title,
            steps,
            cwd: temp.clone(),
            temp: Some(temp.clone()),
            tracks,
            after,
            check,
        };
        if let Err(e) = self.drive.start(plan, ctx) {
            let _ = std::fs::remove_dir_all(&temp);
            self.status = format!("Read from Drive: {e}");
        }
    }

    /// Each frame: whether a drive job has ended, and what follows.
    pub(crate) fn drive_poll(&mut self) {
        let Some((title, result)) = self.drive.poll() else {
            return;
        };
        match result {
            Ok(Ended { drive, open }) => {
                self.status = match drive {
                    Some(answer) => format!("{title}: {answer}"),
                    None => format!("{title}: done"),
                };
                let Some(path) = open else { return };
                if self.pane.is_dirty() {
                    self.confirm = Some(Confirm::OpenFile(path));
                } else {
                    self.start_open(path, None);
                }
            }
            Err(e) => self.status = format!("{title}: failed: {e}"),
        }
    }

    /// The Real Drive window (Tools ▸ Real Drive…).
    pub(crate) fn drive_window_ui(&mut self, ctx: &egui::Context) {
        if !self.drive.show {
            return;
        }
        let plan = self.drive_write_plan();
        let mut open = true;
        let mut run: Option<(String, Vec<Step>)> = None;
        let mut write = false;
        let mut read = false;
        let mut choose_dir = false;
        let screen = ctx.screen_rect();
        egui::Window::new(
            egui::RichText::new("REAL DRIVE")
                .color(c64::ACCENT)
                .strong(),
        )
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .max_height(screen.height() - 60.0)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            let width = 620.0f32.min(screen.width() - 60.0);
            ui.set_min_width(width);
            ui.set_max_width(width);
            let d = &mut self.drive;
            let busy = d.busy();
            let unit = d.unit;

            // Which drive, and where the tools are.
            ui.horizontal(|ui| {
                ui.label("Drive:");
                ui.add_enabled_ui(!busy, |ui| {
                    egui::ComboBox::from_id_salt("drive_unit")
                        .width(50.0)
                        .selected_text(unit.to_string())
                        .show_ui(ui, |ui| {
                            for u in drive::UNITS {
                                ui.selectable_value(&mut d.unit, u, u.to_string());
                            }
                        });
                });
                ui.separator();
                match drive::find_tool(drive::CBMCTRL, &d.dir) {
                    Some(p) => ui.label(
                        egui::RichText::new(format!(
                            "OpenCBM: {}",
                            p.parent().unwrap_or(&p).display()
                        ))
                        .color(c64::TEXT_DIM),
                    ),
                    None => ui.colored_label(c64::WARN, "OpenCBM not found"),
                };
                if ui
                    .add_enabled(!busy, egui::Button::new("Choose Folder…"))
                    .on_hover_text("the folder holding OpenCBM's cbmctrl, d64copy and imgcopy")
                    .clicked()
                {
                    choose_dir = true;
                }
            });
            if drive::find_tool(drive::CBMCTRL, &d.dir).is_none() {
                ui.label(
                    egui::RichText::new(
                        "Sector64 uses OpenCBM's tools to reach a 1541, 1571 or 1581 \
                             through a ZoomFloppy or XUM1541, and nibtools for G64s. \
                             Install them, or choose the folder they're in.",
                    )
                    .color(c64::TEXT_DIM),
                );
            }
            ui.add_space(4.0);

            // The drive's own commands.
            ui.add_enabled_ui(!busy && d.pending.is_none(), |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button("Detect Drives")
                        .on_hover_text("list the drives on the bus (cbmctrl detect)")
                        .clicked()
                    {
                        run = Some(("Detecting drives".into(), drive::detect_steps()));
                    }
                    if ui
                        .button("Status")
                        .on_hover_text("read the drive's error channel (cbmctrl status)")
                        .clicked()
                    {
                        run = Some((format!("Status of drive {unit}"), drive::status_steps(unit)));
                    }
                    if ui
                        .button("Directory")
                        .on_hover_text("list the disk in the drive (cbmctrl dir)")
                        .clicked()
                    {
                        run = Some((format!("Directory of drive {unit}"), drive::dir_steps(unit)));
                    }
                    if ui
                        .button("Reset Bus")
                        .on_hover_text("reset every drive on the bus (cbmctrl reset)")
                        .clicked()
                    {
                        run = Some(("Resetting the bus".into(), drive::reset_steps()));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("DOS command:");
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut d.command)
                            .desired_width(200.0)
                            .hint_text("I0, V0, N0:NAME,ID…"),
                    );
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let has = !d.command.trim().is_empty();
                    if (ui.add_enabled(has, egui::Button::new("Send")).clicked() || enter) && has {
                        if drive::command_changes_disk(&d.command) {
                            d.pending = Some(Pending::Command(d.command.trim().to_string()));
                        } else {
                            run = Some((
                                format!(
                                    "Sending {} to drive {unit}",
                                    d.command.trim().to_ascii_uppercase()
                                ),
                                drive::command_steps(unit, &d.command),
                            ));
                        }
                    }
                });
            });
            ui.separator();

            // Write the open disk; read a disk in.
            ui.add_enabled_ui(!busy && d.pending.is_none(), |ui| {
                ui.horizontal(|ui| match &plan {
                    Ok((format, name)) => {
                        if ui
                            .button(format!("Write to Drive {unit}…"))
                            .on_hover_text(
                                "write the open disk, unsaved edits included, over the \
                                     disk in the drive",
                            )
                            .clicked()
                        {
                            d.pending = Some(Pending::Write(*format));
                        }
                        ui.label(
                            egui::RichText::new(format!("{name} with {}", format.tool(true)))
                                .color(c64::TEXT_DIM),
                        );
                        missing_label(ui, &d.missing(format.tools(true)));
                    }
                    Err(why) => {
                        ui.add_enabled(false, egui::Button::new(format!("Write to Drive {unit}…")));
                        ui.label(egui::RichText::new(why.as_str()).color(c64::TEXT_DIM));
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .button(format!("Read from Drive {unit}…"))
                        .on_hover_text(
                            "read the disk in the drive into an image file, then open it",
                        )
                        .clicked()
                    {
                        read = true;
                    }
                    ui.label("as");
                    egui::ComboBox::from_id_salt("drive_read_format")
                        .width(260.0)
                        .selected_text(d.read_format.label())
                        .show_ui(ui, |ui| {
                            for f in Format::READ {
                                ui.selectable_value(&mut d.read_format, f, f.label());
                            }
                        });
                    missing_label(ui, &d.missing(d.read_format.tools(false)));
                });
            });

            // A step that changes the disk waits for an OK.
            if let Some(p) = d.pending.clone() {
                ui.add_space(6.0);
                let (question, yes) = match &p {
                    Pending::Write(_) => (
                        format!(
                            "This writes {} over the whole disk in drive {unit}. Everything \
                                 on that disk will be lost. Write it?",
                            plan.as_ref()
                                .map(|(_, n)| n.as_str())
                                .unwrap_or("the open disk")
                        ),
                        "Write",
                    ),
                    Pending::Command(c) => (
                        format!(
                            "{} can change or erase the disk in drive {unit} \
                                 (N formats it, S scratches files, V validates). Send it?",
                            c.to_ascii_uppercase()
                        ),
                        "Send",
                    ),
                };
                ui.colored_label(c64::WARN, question);
                ui.horizontal(|ui| {
                    if ui.button(yes).clicked() {
                        match &p {
                            Pending::Write(_) => write = true,
                            Pending::Command(c) => {
                                run = Some((
                                    format!("Sending {} to drive {unit}", c.to_ascii_uppercase()),
                                    drive::command_steps(unit, c),
                                ))
                            }
                        }
                        d.pending = None;
                    }
                    if ui.button("Cancel").clicked() {
                        d.pending = None;
                    }
                });
            }

            // The running job, and the output.
            ui.separator();
            let sh = d.console.lock().unwrap();
            if let Some(job) = &d.job {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("{}…", job.title));
                    if ui
                        .add_enabled(
                            !job.cancel.load(Ordering::SeqCst),
                            egui::Button::new("Cancel"),
                        )
                        .clicked()
                    {
                        job.cancel.store(true, Ordering::SeqCst);
                    }
                });
                if let Some(p) = sh.progress {
                    ui.add(egui::ProgressBar::new(p).show_percentage());
                }
            }
            let text = sh.console.text();
            drop(sh);
            egui::ScrollArea::vertical()
                .max_height(240.0)
                .min_scrolled_height(240.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if text.is_empty() {
                        ui.label(
                            egui::RichText::new("The tools' output shows here.")
                                .color(c64::TEXT_DIM),
                        );
                    } else {
                        ui.label(egui::RichText::new(text).monospace());
                    }
                });
            if !busy && ui.button("Clear").clicked() {
                d.console.lock().unwrap().console.clear();
            }
        });
        if !open {
            // A job keeps going with the window closed; its result shows in
            // the status line.
            self.drive.show = false;
            self.drive.pending = None;
        }
        if choose_dir {
            self.ask_opencbm_dir();
        }
        let ctx = Some(ctx.clone());
        if let Some((title, steps)) = run {
            self.drive_run(title, steps, ctx.clone());
        }
        if write {
            self.drive_write(ctx.clone());
        }
        if read {
            let format = self.drive.read_format;
            let dlg = rfd::FileDialog::new()
                .set_title(format!("Save the disk read from drive {}", self.drive.unit))
                .add_filter(format.ext().to_uppercase(), &[format.ext()])
                .set_file_name(format!("disk.{}", format.ext()));
            self.ask(Pick::Save, dlg, |app, to| app.drive_read(to, ctx));
        }
    }

    /// Ask where OpenCBM is (the Real Drive window and Settings).
    pub(crate) fn ask_opencbm_dir(&mut self) {
        let dlg =
            rfd::FileDialog::new().set_title("Choose the folder that holds OpenCBM's cbmctrl");
        self.ask(Pick::Folder, dlg, |app, d| {
            app.drive.dir = d.display().to_string();
        });
    }
}
