//! Real drives (TOOL-03): the Real Drive window and the jobs it runs in the
//! background. The command lines and output reading are in `drive.rs`.

use crate::drive::{self, Console, Format, FormatKind, Step};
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
    /// The NIB kept beside it.
    pub(crate) nib: Option<PathBuf>,
    /// What to write now.
    pub(crate) write: Option<Staged>,
}

/// What to do once a job has worked.
pub(crate) enum After {
    Nothing,
    /// Copy the image read into the temporary folder to where the user
    /// chose, and open it.
    Open {
        read: PathBuf,
        to: PathBuf,
        /// The NIB a G64 was made from, to keep beside it.
        nib: Option<PathBuf>,
    },
    /// The floppy is formatted: write this to it.
    Write(Staged),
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
    /// What to find out about the floppy first.
    pub(crate) check: Option<Check>,
}

/// What a job finds out about the floppy before it starts.
pub(crate) enum Check {
    /// Which tracks a D64 read will find.
    Read(TrackCheck),
    /// Whether the floppy is formatted for the image to be written
    /// (TOOL-10). The image comes back with `Failed::NotFormatted`.
    Write { unit: u8, image: Staged },
}

/// An image ready to write to the drive.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Staged {
    pub(crate) format: Format,
    pub(crate) name: String,
    pub(crate) bytes: Arc<Vec<u8>>,
}

/// Why a job didn't work.
#[derive(Debug)]
pub(crate) enum Failed {
    Why(String),
    /// The floppy has to be formatted before this can be written to it.
    NotFormatted(Staged),
}

impl From<String> for Failed {
    fn from(why: String) -> Self {
        Failed::Why(why)
    }
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Failed::Why(why) => f.write_str(why),
            Failed::NotFormatted(image) => write!(
                f,
                "the floppy in the drive isn't formatted for {}",
                image.name
            ),
        }
    }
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
    done: Receiver<Result<Option<String>, Failed>>,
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
    /// Format the floppy.
    Format(FormatForm),
}

/// The questions Format… asks.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct FormatForm {
    pub(crate) kind: FormatKind,
    pub(crate) name: String,
    pub(crate) id: String,
    /// The image that couldn't be written, as the floppy isn't formatted:
    /// it's written once it is.
    pub(crate) then: Option<Staged>,
}

impl FormatForm {
    fn new(kind: FormatKind) -> Self {
        FormatForm {
            kind,
            name: String::new(),
            id: "64".into(),
            then: None,
        }
    }

    /// For a floppy that `image` is to be written to. The name only lasts
    /// until the image's own replaces it; the ID, which stays in every
    /// sector's header, is the image's if the drive can take it.
    fn before(image: Staged) -> Self {
        let id = Disk::load(image.bytes.to_vec())
            .and_then(|d| d.header())
            .map(|h| h.id)
            .ok()
            .filter(|id| drive::format_label("X", id).is_ok())
            .unwrap_or_else(|| "64".into());
        FormatForm {
            name: "SECTOR64".into(),
            id,
            then: Some(image.clone()),
            ..FormatForm::new(FormatKind::needed_by(image.format).unwrap_or(FormatKind::Cbm1541))
        }
    }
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
    /// Reading a G64 keeps the NIB it's made from too (saved).
    pub(crate) keep_nib: bool,
    /// Show the tools' output while a job runs (saved). What a button asked
    /// the drive (Status, Directory…) shows either way: it's the answer.
    pub(crate) show_output: bool,
    /// The latest job is one of those.
    pub(crate) answer: bool,
    /// How the latest job went, for when its output is hidden.
    pub(crate) outcome: Option<Result<String, String>>,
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
            keep_nib: true,
            show_output: true,
            answer: false,
            outcome: None,
            command: String::new(),
            pending: None,
            job: None,
            console: Arc::default(),
            temp_root: outside::temp_dir(),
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
            drive::CBMFORMAT,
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
        std::fs::create_dir_all(&cwd).map_err(|e| format!("can't make {}: {e}", cwd.display()))?;
        self.outcome = None;
        self.answer = false;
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
            let mut result: Result<Option<String>, Failed> = Ok(None);
            let mut steps = steps;
            if let (Some(check), Some(exe)) = (check, &cbmctrl) {
                let checked = match check {
                    Check::Read(check) => check_tracks(&check, exe, &cwd, &sh, &c).map(|t| {
                        steps = drive::read_steps(Format::D64(t), &check.image, "", check.unit)
                    }),
                    Check::Write { unit, image } => check_format(unit, image, exe, &cwd, &sh, &c),
                };
                if let Err(e) = checked {
                    result = Err(e);
                    steps.clear();
                }
            }
            for (step, exe) in steps.iter().zip(&programs) {
                match run_step(step, exe, &cwd, tracks, &sh, &c, ctx.as_ref()) {
                    Ok(None) => {}
                    Ok(Some(status)) => result = Ok(Some(status)),
                    Err(e) => {
                        result = Err(e.into());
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
    /// Cleans up after it, but keeps what was read and couldn't be saved.
    pub(crate) fn poll(&mut self) -> Option<(String, Result<Ended, Failed>)> {
        let job = self.job.as_ref()?;
        let result = match job.done.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                Err(Failed::Why("the job stopped unexpectedly".into()))
            }
        };
        let job = self.job.take()?;
        // What was read couldn't be saved where it was to go, so the
        // temporary folder has the only copy.
        let mut keep = false;
        let result = result.and_then(|drive| {
            let open = match &job.after {
                After::Nothing | After::Write(_) => None,
                After::Open { read, to, .. } => match std::fs::metadata(read) {
                    Ok(m) if m.len() > 0 => Some(
                        std::fs::read(read)
                            .and_then(|image| sector64::savefile::save(to, image))
                            .map(|()| to.clone())
                            .map_err(|e| {
                                keep = true;
                                format!(
                                    "can't save {}: {e}. What was read is kept as {}, in a \
                                     temporary folder, so copy it somewhere else soon",
                                    to.display(),
                                    read.display()
                                )
                            })?,
                    ),
                    _ => return Err(Failed::Why("no disk image was made".into())),
                },
            };
            // The G64 is safe by now, so trouble with the NIB only gets a note.
            let nib = match &job.after {
                After::Open {
                    to, nib: Some(nib), ..
                } => {
                    let beside = free_nib_name(to);
                    let mut sh = job.shared.lock().unwrap();
                    match std::fs::copy(nib, &beside) {
                        Ok(_) => {
                            sh.console
                                .note(&format!("The NIB is kept as {}.", beside.display()));
                            Some(beside)
                        }
                        Err(e) => {
                            keep = true;
                            sh.console.note(&format!(
                                "The NIB couldn't be saved as {}: {e}. It's kept as {}, in a \
                                 temporary folder, so copy it somewhere else soon.",
                                beside.display(),
                                nib.display()
                            ));
                            None
                        }
                    }
                }
                _ => None,
            };
            let write = match &job.after {
                After::Write(image) => Some(image.clone()),
                _ => None,
            };
            Ok(Ended {
                drive,
                open,
                nib,
                write,
            })
        });
        if let Some(t) = job.temp.as_ref().filter(|_| !keep) {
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
) -> Result<u8, Failed> {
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
        return Err(Failed::Why("cancelled".into()));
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

/// Before `image` is written: whether the floppy is formatted for it. A
/// drive that doesn't answer is left for the writing tool to report.
fn check_format(
    unit: u8,
    image: Staged,
    cbmctrl: &Path,
    cwd: &Path,
    shared: &Arc<Mutex<Shared>>,
    cancel: &AtomicBool,
) -> Result<(), Failed> {
    shared
        .lock()
        .unwrap()
        .console
        .note("Checking that the floppy is formatted…");
    let formatted = match image.format {
        Format::D64(tracks) => {
            let found = find_tracks(&drive::tracks_to_check(tracks), unit, cbmctrl, cwd, cancel);
            let missing = |t: &(u8, Option<bool>)| t.1 == Some(false);
            let formatted = !found.iter().any(|t| t.0 <= 40 && missing(t));
            // cbmformat makes 40 tracks at most, so formatting is no help.
            if formatted && found.iter().any(missing) {
                return Err(Failed::Why(format!(
                    "the image has {tracks} tracks and the floppy doesn't; nothing was written"
                )));
            }
            formatted
        }
        Format::D71 | Format::D81 => {
            let u = unit.to_string();
            let ask = |args: &[&str]| run_quietly(cbmctrl, args, cwd, cancel);
            ask(&["command", "--", &u, "I0"])
                .and_then(|_| ask(&["status", &u]))
                .and_then(|answer| drive::drive_status(&answer))
                .is_none_or(|(code, _)| !drive::unformatted(code))
        }
        Format::G64 | Format::Nib => true,
    };
    if cancel.load(Ordering::SeqCst) {
        Err(Failed::Why("cancelled".into()))
    } else if formatted {
        Ok(())
    } else {
        Err(Failed::NotFormatted(image))
    }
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
    let run = |args: &[&str]| run_quietly(cbmctrl, args, cwd, cancel).is_some();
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

/// Run a quick command without showing it: what it printed, or None if it
/// didn't work. It's stopped when the job is cancelled, or after 20 seconds.
fn run_quietly(exe: &Path, args: &[&str], cwd: &Path, cancel: &AtomicBool) -> Option<String> {
    let Ok(mut child) = outside::command(exe, true)
        .args(args)
        .current_dir(cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return None;
    };
    let started = std::time::Instant::now();
    let mut interrupted: Option<std::time::Instant> = None;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() || interrupted.is_some() {
                    return None;
                }
                // A line or two at most, so it can't have filled the pipe.
                let mut out = Vec::new();
                child.stdout.take()?.read_to_end(&mut out).ok()?;
                return Some(String::from_utf8_lossy(&out).into_owned());
            }
            Ok(None) => {}
            Err(_) => return None,
        }
        let stop =
            cancel.load(Ordering::SeqCst) || started.elapsed() > std::time::Duration::from_secs(20);
        match interrupted {
            None if stop => {
                interrupt(&mut child);
                interrupted = Some(std::time::Instant::now());
            }
            Some(t) => end(&mut child, t.elapsed()),
            None => {}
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
    // Cancelled since the last step: this one may be the one that wipes the
    // floppy, so it isn't started at all.
    if cancel.load(Ordering::SeqCst) {
        return Err("cancelled".into());
    }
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
                Some(t) => end(&mut child, t.elapsed()),
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    };
    // Something a cancelled tool left running may hold its output open.
    let patience = std::time::Instant::now() + std::time::Duration::from_secs(2);
    for r in readers {
        while interrupted.is_some() && !r.is_finished() && std::time::Instant::now() < patience {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if interrupted.is_none() || r.is_finished() {
            let _ = r.join();
        }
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
            _ if crashed(&status) => format!(
                "{} crashed: that's a fault in the tool, not the disk",
                step.program
            ),
            Some(c) if last.is_empty() => format!("{} failed (exit code {c})", step.program),
            Some(c) => format!("{} failed (exit code {c}): {last}", step.program),
            None => format!("{} was stopped", step.program),
        });
    }
    if let Some(why) = drive::failure(step.program, &all) {
        return Err(why);
    }
    let settled = std::time::Instant::now() + step.settle;
    while std::time::Instant::now() < settled && !cancel.load(Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let status = drive::drive_status(&all);
    match status {
        Some((code, line)) if step.drive_error_fails && drive::is_drive_error(code) => {
            Err(format!("the drive says {line}"))
        }
        _ => Ok(status.map(|(_, line)| line)),
    }
}

/// Format…'s questions and its warning. Some(true) when the user says to
/// format, Some(false) when they cancel.
fn format_form_ui(
    ui: &mut egui::Ui,
    form: &mut FormatForm,
    unit: u8,
    missing: &[&str],
) -> Option<bool> {
    let mut answer = None;
    ui.add_space(6.0);
    if let Some(image) = &form.then {
        ui.label(format!(
            "The floppy in drive {unit} isn't formatted for {}. Format it, then write?",
            image.name
        ));
    }
    ui.horizontal(|ui| {
        ui.label("Format as:");
        // What's to be written decides the format.
        ui.add_enabled_ui(form.then.is_none(), |ui| {
            egui::ComboBox::from_id_salt("drive_format_kind")
                .width(150.0)
                .selected_text(form.kind.label())
                .show_ui(ui, |ui| {
                    for k in FormatKind::ALL {
                        ui.selectable_value(&mut form.kind, k, k.label());
                    }
                });
        });
        ui.label("Name:");
        ui.add(
            egui::TextEdit::singleline(&mut form.name)
                .char_limit(drive::NAME_MAX)
                .desired_width(150.0),
        );
        ui.label("ID:");
        ui.add(
            egui::TextEdit::singleline(&mut form.id)
                .char_limit(2)
                .desired_width(28.0),
        );
    });
    ui.colored_label(
        c64::warn(),
        format!(
            "This wipes the whole floppy in drive {unit}: everything on it will be lost. \
             It takes about {}.",
            form.kind.time()
        ),
    );
    let label = drive::format_label(&form.name, &form.id);
    ui.horizontal(|ui| {
        let yes = if form.then.is_some() {
            "Format and Write"
        } else {
            "Format"
        };
        if ui
            .add_enabled(label.is_ok() && missing.is_empty(), egui::Button::new(yes))
            .clicked()
        {
            answer = Some(true);
        }
        if ui.button("Cancel").clicked() {
            answer = Some(false);
        }
        missing_label(ui, missing);
        if let Err(why) = &label {
            ui.label(egui::RichText::new(why.as_str()).color(c64::text_dim()));
        }
    });
    answer
}

/// Names the tools a button needs that aren't installed.
fn missing_label(ui: &mut egui::Ui, missing: &[&str]) {
    if !missing.is_empty() {
        ui.colored_label(
            c64::warn(),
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
            let mut c = outside::command(&stdbuf, true);
            c.args(["-o0", "-e0"]).arg(exe);
            return c;
        }
    }
    outside::command(exe, true)
}

/// Whether a tool died of a fault (a segfault, an abort) rather than being
/// stopped: imgcopy 0.4.99.104 segfaults reading a 1581 in warp mode.
fn crashed(status: &std::process::ExitStatus) -> bool {
    #[cfg(unix)]
    {
        // SIGILL, SIGABRT, SIGBUS, SIGFPE, SIGSEGV.
        matches!(outside::signal(status), Some(4 | 6 | 7 | 8 | 11))
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        false
    }
}

/// Ask a tool to stop as Ctrl+C would, so it resets the drive bus.
fn interrupt(child: &mut std::process::Child) {
    if !signal(child, "-INT") {
        let _ = child.kill();
    }
}

/// End a tool that was interrupted `since` ago and hasn't stopped: ask it
/// harder after five seconds, then kill it. From a Flatpak the kill only
/// ends this side's `flatpak-spawn`; the asking reaches the tool itself.
fn end(child: &mut std::process::Child, since: std::time::Duration) {
    if since > std::time::Duration::from_secs(7) || (since.as_secs() >= 5 && cfg!(not(unix))) {
        let _ = child.kill();
    } else if since > std::time::Duration::from_secs(5) {
        signal(child, "-TERM");
    }
}

/// Send a tool a signal; false where there are none, or it didn't work.
fn signal(child: &std::process::Child, which: &str) -> bool {
    cfg!(unix)
        && std::process::Command::new("kill")
            .args([which, &child.id().to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

/// Where the NIB of a G64 saved as `g64` goes: the same name with .nib, or
/// with a number when that's taken, as nobody was asked about replacing it.
fn free_nib_name(g64: &Path) -> PathBuf {
    let stem = g64.file_stem().unwrap_or_default().to_string_lossy();
    let mut to = g64.with_file_name(format!("{stem}.nib"));
    let mut n = 2;
    while to.exists() {
        to = g64.with_file_name(format!("{stem} ({n}).nib"));
        n += 1;
    }
    to
}

/// The G64 or NIB that was opened from `path`: the file itself, the one in
/// a ZIP, or an NBZ unpacked.
fn raw_image(path: Option<&str>) -> Result<Vec<u8>, String> {
    let path = path.ok_or("its file isn't known")?;
    let mut bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if sector64::zip::is_zip(&bytes) {
        if let Some((_, data)) = sector64::listing::zip_inner(&bytes) {
            bytes = data;
        }
    }
    if sector64::nib::is_nib(&bytes) {
        return sector64::nib::unpacked(&bytes).map_err(|e| e.to_string());
    }
    if bytes.starts_with(b"GCR-1541") {
        return Ok(bytes);
    }
    Err("the file has changed since it was opened".into())
}

impl App {
    /// What Write to Drive would write: the format, and the file's name.
    pub(crate) fn drive_write_plan(&self) -> Result<(Format, String), String> {
        let opened = self.pane.opened_path.as_deref().map(Path::new);
        let disk = self.pane.map_disk();
        let format = drive::write_format(
            disk.map(|d| d.geometry()),
            disk.and_then(|d| d.raw_format()),
        )?;
        let stem = opened
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .map(safe_file_name)
            .unwrap_or_else(|| "disk".into());
        Ok((format, format!("{stem}.{}", format.ext())))
    }

    /// A temporary folder for one job.
    fn drive_temp(&self) -> std::io::Result<PathBuf> {
        outside::temp_folder(&self.drive.temp_root, "drive")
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
        match self.drive.start(plan, ctx) {
            Ok(()) => self.drive.answer = true,
            Err(e) => self.status = format!("Real Drive: {e}"),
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
        let bytes: Vec<u8> = if matches!(format, Format::G64 | Format::Nib) {
            // Written as the file it is, track by track.
            match raw_image(self.pane.opened_path.as_deref()) {
                Ok(b) => b,
                Err(e) => {
                    self.status = format!("Write to Drive failed: can't read the image: {e}");
                    return;
                }
            }
        } else {
            match self.pane.map_disk() {
                Some(d) => d.image_bytes().to_vec(),
                None => return,
            }
        };
        self.drive_write_image(
            Staged {
                format,
                name,
                bytes: Arc::new(bytes),
            },
            ctx,
        );
    }

    /// Write an image over the disk in the drive, if the floppy is
    /// formatted for it; `drive_poll` offers to format it when it isn't.
    fn drive_write_image(&mut self, image: Staged, ctx: Option<egui::Context>) {
        let Staged {
            format,
            name,
            bytes,
        } = image.clone();
        let temp = match self.drive_temp() {
            Ok(t) => t,
            Err(e) => {
                self.status = format!("Write to Drive failed: can't make a temporary folder: {e}");
                return;
            }
        };
        let file = temp.join(&name);
        if let Err(e) = std::fs::write(&file, &*bytes) {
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
            check: Some(Check::Write { unit, image }),
        };
        if let Err(e) = self.drive.start(plan, ctx) {
            let _ = std::fs::remove_dir_all(&temp);
            self.status = format!("Write to Drive: {e}");
        }
    }

    /// Format the floppy in the drive, then write the image that was
    /// waiting for it, if one was. The user has said yes.
    pub(crate) fn drive_format(&mut self, form: FormatForm, ctx: Option<egui::Context>) {
        let label = match drive::format_label(&form.name, &form.id) {
            Ok(l) => l,
            Err(e) => {
                self.status = format!("Format: {e}");
                return;
            }
        };
        let unit = self.drive.unit;
        let plan = Plan {
            title: format!(
                "Formatting the floppy in drive {unit} (about {})",
                form.kind.time()
            ),
            steps: drive::format_steps(form.kind, &label, unit),
            cwd: self.drive.temp_root.clone(),
            temp: None,
            tracks: 40.0,
            after: form.then.map_or(After::Nothing, After::Write),
            check: None,
        };
        if let Err(e) = self.drive.start(plan, ctx) {
            self.status = format!("Format: {e}");
        }
    }

    /// Read the disk in the drive into `to`, then open it.
    pub(crate) fn drive_read(&mut self, to: PathBuf, ctx: Option<egui::Context>) {
        let format = self.drive.read_format;
        let temp = match self.drive_temp() {
            Ok(t) => t,
            Err(e) => {
                self.status = format!("Read from Drive failed: can't make a temporary folder: {e}");
                return;
            }
        };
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
            nib: (format == Format::G64 && self.drive.keep_nib).then(|| temp.join("disk.nib")),
        };
        let tracks = drive::nib_tracks(false, &[]);
        let check = match format {
            Format::D64(tracks) => Some(Check::Read(TrackCheck {
                unit,
                tracks,
                image: name,
            })),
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
    pub(crate) fn drive_poll(&mut self, ctx: Option<&egui::Context>) {
        let Some((title, result)) = self.drive.poll() else {
            return;
        };
        self.drive.outcome = Some(match &result {
            Ok(_) => Ok(format!("{title}: done")),
            Err(Failed::Why(e)) => Err(format!("{title}: failed: {e}")),
            Err(e) => Err(format!("{title}: {e}")),
        });
        match result {
            Ok(Ended {
                drive, open, write, ..
            }) => {
                self.status = match drive {
                    Some(answer) => format!("{title}: {answer}"),
                    None => format!("{title}: done"),
                };
                if let Some(image) = write {
                    self.drive_write_image(image, ctx.cloned());
                }
                let Some(path) = open else { return };
                self.open_files(vec![path]);
            }
            Err(Failed::NotFormatted(image)) => {
                self.status = format!("{title}: {}", Failed::NotFormatted(image.clone()));
                self.drive.pending = Some(Pending::Format(FormatForm::before(image)));
                // The offer is in the window, which may have been closed.
                self.drive.show = true;
            }
            Err(Failed::Why(e)) => self.status = format!("{title}: failed: {e}"),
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
        let mut format: Option<FormatForm> = None;
        let mut choose_dir = false;
        let screen = ctx.screen_rect();
        egui::Window::new(
            egui::RichText::new("REAL DRIVE")
                .color(c64::accent())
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
                // A question on show names the drive, and may have checked
                // the floppy in it.
                ui.add_enabled_ui(!busy && d.pending.is_none(), |ui| {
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
                if ui
                    .add_enabled(!busy, egui::Button::new("Choose Folder…"))
                    .on_hover_text("the folder holding OpenCBM's cbmctrl, d64copy and imgcopy")
                    .clicked()
                {
                    choose_dir = true;
                }
                match drive::find_tool(drive::CBMCTRL, &d.dir) {
                    // On one line: a long path would push the buttons below
                    // out of the window.
                    Some(p) => {
                        let dir = p.parent().unwrap_or(&p).display().to_string();
                        let text = egui::RichText::new(format!("OpenCBM: {dir}"));
                        ui.add(egui::Label::new(text.color(c64::text_dim())).truncate())
                            .on_hover_text(dir);
                    }
                    None => {
                        ui.colored_label(c64::warn(), "OpenCBM not found");
                    }
                }
            });
            if drive::find_tool(drive::CBMCTRL, &d.dir).is_none() {
                ui.label(
                    egui::RichText::new(
                        "Sector64 uses OpenCBM's tools to reach a 1541, 1571 or 1581 \
                             through a ZoomFloppy or XUM1541, and nibtools for G64s. \
                             Install them, or choose the folder they're in.",
                    )
                    .color(c64::text_dim()),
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
                                .color(c64::text_dim()),
                        );
                        missing_label(ui, &d.missing(format.tools(true)));
                    }
                    Err(why) => {
                        ui.add_enabled(false, egui::Button::new(format!("Write to Drive {unit}…")));
                        ui.label(egui::RichText::new(why.as_str()).color(c64::text_dim()));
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
                if d.read_format == Format::G64 {
                    ui.checkbox(&mut d.keep_nib, "Keep the NIB too")
                        .on_hover_text(
                            "save what nibread got from the disk beside the G64 made from it: \
                             it holds more of a protected disk",
                        );
                }
                ui.horizontal(|ui| {
                    if ui
                        .button(format!("Format Disk in {unit}…"))
                        .on_hover_text("format a new floppy, or wipe an old one")
                        .clicked()
                    {
                        d.pending = Some(Pending::Format(FormatForm::new(FormatKind::Cbm1541)));
                    }
                });
            });

            // A step that changes the disk waits for an OK.
            if let Some(Pending::Format(mut form)) = d.pending.clone() {
                let missing = d.missing(form.kind.tools());
                let answer = format_form_ui(ui, &mut form, unit, &missing);
                d.pending = match answer {
                    None => Some(Pending::Format(form)),
                    Some(yes) => {
                        format = yes.then_some(form);
                        None
                    }
                };
            } else if let Some(p) = d.pending.clone() {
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
                    Pending::Format(_) => return,
                };
                ui.colored_label(c64::warn(), question);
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
                            Pending::Format(_) => {}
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
            let shown = d.show_output || d.answer;
            let text = if shown {
                sh.console.text()
            } else {
                String::new()
            };
            drop(sh);
            if shown {
                // A question above it needs the room more.
                let height = if d.pending.is_some() { 110.0 } else { 240.0 };
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if text.is_empty() {
                            ui.label(
                                egui::RichText::new("The tools' output shows here.")
                                    .color(c64::text_dim()),
                            );
                        } else {
                            ui.label(egui::RichText::new(text).text_style(fixed_text()));
                        }
                    });
            } else {
                match &d.outcome {
                    Some(Ok(done)) => {
                        ui.label(done);
                    }
                    Some(Err(why)) => {
                        ui.colored_label(c64::warn(), why);
                    }
                    None => {}
                }
            }
            ui.horizontal(|ui| {
                ui.checkbox(&mut d.show_output, "Show the tools' output")
                    .on_hover_text(
                        "what OpenCBM and nibtools print as they work; what Detect, Status, \
                         Directory and DOS commands answer shows either way",
                    );
                if shown && !busy && ui.button("Clear").clicked() {
                    d.console.lock().unwrap().console.clear();
                }
            });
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
        if let Some(form) = format {
            self.drive_format(form, ctx.clone());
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
