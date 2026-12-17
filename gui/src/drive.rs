//! Real drives (TOOL-03): the logic behind Tools ▸ Real Drive…. Sector64
//! doesn't talk to a drive itself; it runs OpenCBM's tools (`cbmctrl`,
//! `d64copy`, `imgcopy`) and nibtools (`nibread`, `nibwrite`, `nibconv`),
//! as Run in VICE runs VICE. This file finds them, works out each job's
//! command lines, and reads their output; `drive_ui.rs` runs the jobs and
//! draws the window. Nothing of those tools is copied or linked: they're GPL
//! programs started as separate processes.

use crate::*;

/// The programs a job can run.
pub(crate) const CBMCTRL: &str = "cbmctrl";
pub(crate) const D64COPY: &str = "d64copy";
pub(crate) const IMGCOPY: &str = "imgcopy";
pub(crate) const NIBREAD: &str = "nibread";
pub(crate) const NIBWRITE: &str = "nibwrite";
pub(crate) const NIBCONV: &str = "nibconv";

/// The drive numbers the window offers.
pub(crate) const UNITS: std::ops::RangeInclusive<u8> = 8..=11;

/// Find one of the tools: in the chosen folder (or its `bin`), then on the
/// PATH, then where OpenCBM's installers usually put it (an app started
/// from the macOS Finder doesn't get the shell's PATH).
pub(crate) fn find_tool(name: &str, dir: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if !dir.is_empty() {
        dirs.push(PathBuf::from(dir));
        dirs.push(Path::new(dir).join("bin"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    if cfg!(windows) {
        for pf in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(p) = std::env::var_os(pf) {
                dirs.push(Path::new(&p).join("opencbm"));
            }
        }
    } else {
        dirs.extend(
            [
                "/usr/local/bin",
                "/opt/homebrew/bin",
                "/opt/local/bin",
                "/usr/bin",
            ]
            .map(PathBuf::from),
        );
    }
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    dirs.iter().map(|d| d.join(&file)).find(|p| p.is_file())
}

/// A kind of disk image a job writes to a drive or reads from one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Format {
    /// A 1541 disk, with this many tracks (35, or up to 40).
    D64(u8),
    /// A double-sided 1571 disk.
    D71,
    /// A 1581 disk.
    D81,
    /// A G64, track by track as the drive's head sees it (nibtools), for
    /// copy-protected disks.
    G64,
}

impl Format {
    /// The formats Read from Drive offers, in its list.
    pub(crate) const READ: [Format; 5] = [
        Format::D64(35),
        Format::D64(40),
        Format::D71,
        Format::D81,
        Format::G64,
    ];

    pub(crate) fn ext(self) -> &'static str {
        match self {
            Format::D64(_) => "d64",
            Format::D71 => "d71",
            Format::D81 => "d81",
            Format::G64 => "g64",
        }
    }

    /// How the list names it.
    pub(crate) fn label(self) -> String {
        match self {
            Format::D64(35) => "D64 (1541)".into(),
            Format::D64(t) => format!("D64, {t} tracks (1541)"),
            Format::D71 => "D71 (1571, both sides)".into(),
            Format::D81 => "D81 (1581)".into(),
            Format::G64 => "G64 (copy-protected; a 1571, or a 1541 with a parallel cable)".into(),
        }
    }

    /// The tool that does the copying (for G64 reads, the first of two).
    pub(crate) fn tool(self, write: bool) -> &'static str {
        match self {
            Format::D64(_) | Format::D71 => D64COPY,
            Format::D81 => IMGCOPY,
            Format::G64 if write => NIBWRITE,
            Format::G64 => NIBREAD,
        }
    }

    /// The tools a job in this format needs.
    pub(crate) fn tools(self, write: bool) -> &'static [&'static str] {
        match (self, write) {
            (Format::G64, false) => &[NIBREAD, NIBCONV],
            (Format::G64, true) => &[NIBWRITE],
            (Format::D81, _) => &[IMGCOPY],
            _ => &[D64COPY],
        }
    }
}

/// What can be written from the open disk, or why it can't.
/// `g64` says the open file is a G64 (written as it is, with nibwrite).
pub(crate) fn write_format(
    geometry: Option<sector64::geometry::Geometry>,
    g64: bool,
) -> Result<Format, String> {
    use sector64::geometry::Geometry;
    if g64 {
        return Ok(Format::G64);
    }
    match geometry {
        None => Err("open a disk image to write it to a drive".into()),
        Some(Geometry::Cbm1541 { tracks }) => Ok(Format::D64(tracks)),
        Some(Geometry::Cbm1571) => Ok(Format::D71),
        Some(Geometry::Cbm1581) => Ok(Format::D81),
        Some(Geometry::CmdNative { .. }) => {
            Err("a CMD native disk needs a CMD drive; OpenCBM can't write one".into())
        }
        Some(Geometry::Cbm8050 | Geometry::Cbm8250) => {
            Err("writing 8050 and 8250 disks isn't supported yet".into())
        }
    }
}

/// One program to run, with its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub(crate) program: &'static str,
    pub(crate) args: Vec<String>,
    /// The step fails when the drive's status at the end of its output is
    /// an error (a directory that can't be read, a command the drive
    /// refused). The Status button only shows it.
    pub(crate) drive_error_fails: bool,
    /// The step writes to the disk in the drive, so one that's cancelled
    /// can leave it half written.
    pub(crate) writes: bool,
}

fn step(program: &'static str, args: &[&str]) -> Step {
    Step {
        program,
        args: args.iter().map(|s| s.to_string()).collect(),
        drive_error_fails: false,
        writes: false,
    }
}

fn writing(mut s: Step) -> Step {
    s.writes = true;
    s
}

fn checked(mut s: Step) -> Step {
    s.drive_error_fails = true;
    s
}

/// The last drive status in some output (`00, ok,00,00`,
/// `74,drive not ready,00,00`): its code and the line as the drive gave it.
pub(crate) fn drive_status(output: &str) -> Option<(u8, String)> {
    output.lines().rev().find_map(|l| {
        let l = l.trim();
        let parts: Vec<&str> = l.split(',').collect();
        let two_digits =
            |s: &str| s.trim().len() == 2 && s.trim().bytes().all(|b| b.is_ascii_digit());
        if parts.len() == 4 && two_digits(parts[0]) && two_digits(parts[2]) && two_digits(parts[3])
        {
            Some((parts[0].trim().parse().ok()?, l.to_string()))
        } else {
            None
        }
    })
}

/// Whether a drive status code is an error: 20 and up, except 73, the
/// drive's name and DOS version it gives after a reset.
pub(crate) fn is_drive_error(code: u8) -> bool {
    code >= 20 && code != 73
}

/// The steps that write `image` (a file of `format`) to drive `unit`.
pub(crate) fn write_steps(format: Format, image: &str, unit: u8) -> Vec<Step> {
    let u = unit.to_string();
    vec![writing(match format {
        Format::D64(35) => step(D64COPY, &[image, &u]),
        Format::D64(t) => step(D64COPY, &["-e", &t.to_string(), image, &u]),
        // d64copy can't use warp mode on both sides of a 1571 disk.
        Format::D71 => step(D64COPY, &["-2", "--no-warp", image, &u]),
        // Without -d, imgcopy takes a drive it can't identify for an 8050
        // and refuses a D81 ("invalid imagetype for this drive type").
        // -b writes only the blocks the image's BAM uses (the header, BAM and
        // directory among them): a whole 1581 disk takes about 25 minutes through
        // imgcopy, and free blocks just keep what the floppy held before.
        Format::D81 => step(IMGCOPY, &["-b", "-d", "1581", image, &u]),
        Format::G64 => step(NIBWRITE, &[&format!("-D{u}"), image]),
    })]
}

/// The steps that read the disk in drive `unit` into `image` (named with
/// `format`'s extension). nibread only writes NIB files, so a G64 is read
/// into `nib` and converted with nibconv.
pub(crate) fn read_steps(format: Format, image: &str, nib: &str, unit: u8) -> Vec<Step> {
    let u = unit.to_string();
    match format {
        // In warp mode (d64copy's default) the drive waits for a track it
        // can't find forever, and stopping it then can leave the ZoomFloppy
        // stuck until it's unplugged (TOOL-11). Without it, a whole healthy
        // disk takes 97 seconds rather than 73, and a bad sector is an error
        // in the table.
        Format::D64(35) => vec![step(D64COPY, &["--no-warp", &u, image])],
        Format::D64(t) => vec![step(
            D64COPY,
            &["--no-warp", "-e", &t.to_string(), &u, image],
        )],
        Format::D71 => vec![step(D64COPY, &["-2", "--no-warp", &u, image])],
        // imgcopy reads in warp mode by default, which isn't there for a
        // 1581: it calls a missing function and crashes at once.
        Format::D81 => vec![step(IMGCOPY, &["--no-warp", "-d", "1581", &u, image])],
        Format::G64 => vec![
            step(NIBREAD, &[&format!("-D{u}"), nib]),
            step(NIBCONV, &[nib, image]),
        ],
    }
}

/// The steps of the drive buttons.
pub(crate) fn detect_steps() -> Vec<Step> {
    vec![step(CBMCTRL, &["detect"])]
}
pub(crate) fn status_steps(unit: u8) -> Vec<Step> {
    vec![step(CBMCTRL, &["status", &unit.to_string()])]
}
pub(crate) fn dir_steps(unit: u8) -> Vec<Step> {
    vec![checked(step(CBMCTRL, &["dir", &unit.to_string()]))]
}
pub(crate) fn reset_steps() -> Vec<Step> {
    vec![step(CBMCTRL, &["reset"])]
}
/// A DOS command for the drive, as typed. cbmctrl sends it as raw bytes,
/// where a PETSCII command's letters are ASCII capitals, so it's sent in
/// capitals (lower case would reach the drive as shifted characters).
/// The drive's status is read after it, as the answer.
pub(crate) fn command_steps(unit: u8, command: &str) -> Vec<Step> {
    let u = unit.to_string();
    let mut send = step(
        CBMCTRL,
        &["command", "--", &u, &command.trim().to_ascii_uppercase()],
    );
    send.writes = command_changes_disk(command);
    vec![send, checked(step(CBMCTRL, &["status", &u]))]
}

/// Whether a DOS command can change the disk, so it's confirmed first.
/// Only commands known to leave it alone go straight through: I
/// (initialize), UI/UJ (reset the drive) and M-R (read drive memory).
pub(crate) fn command_changes_disk(command: &str) -> bool {
    let c = command.trim().to_ascii_uppercase();
    let safe = c == "UI"
        || c == "UJ"
        || c.starts_with("M-R")
        || (c.starts_with('I') && c[1..].chars().all(|ch| ch.is_ascii_digit()));
    !safe
}

/// What a 1541's job queue answers when it's sent to a track: whether the
/// track is there. 2 is "header not found" and 3 "no sync", an unformatted
/// track; anything else (1 is fine, the others are a damaged header or
/// another disk ID) means the head found something. None while the job still runs.
pub(crate) fn track_there(answer: u8) -> Option<bool> {
    (answer < 0x80).then_some(!matches!(answer, 2 | 3))
}

/// The tracks to look for before a D64 of `tracks` tracks is read: three
/// that every formatted disk has, then each one past 35.
pub(crate) fn tracks_to_check(tracks: u8) -> Vec<u8> {
    [18, 1, 35].into_iter().chain(36..=tracks).collect()
}

/// How many tracks to read, given which of `tracks_to_check` are there
/// (None where the drive didn't say): up to the last one that may be there.
/// An error when nothing is.
pub(crate) fn tracks_to_read(wanted: u8, found: &[(u8, Option<bool>)]) -> Result<u8, String> {
    let missing = |t: u8| found.contains(&(t, Some(false)));
    if [18, 1, 35].into_iter().all(missing) {
        return Err("there's no formatted disk in the drive".into());
    }
    Ok((36..=wanted).rev().find(|&t| !missing(t)).unwrap_or(35))
}

/// What the window shows of the tools' output: lines, with a carriage
/// return starting its line again, as a terminal does (d64copy redraws its
/// progress line that way).
#[derive(Default)]
pub(crate) struct Console {
    pub(crate) lines: Vec<String>,
    /// The line being written, not yet ended.
    pub(crate) current: String,
    /// A carriage return came: the next character starts the line again.
    cr: bool,
}

/// The most lines kept; older ones scroll away.
const MAX_LINES: usize = 2000;

/// A line every OpenCBM tool prints with systemd 262's libudev: libudev
/// looks for an optional function, and OpenCBM prints the leftover message
/// though loading its driver worked. Not shown.
pub(crate) fn is_noise(line: &str) -> bool {
    line.contains("undefined symbol: keyctl")
}

impl Console {
    pub(crate) fn feed(&mut self, text: &str) {
        for ch in text.chars() {
            match ch {
                '\n' => {
                    let line = std::mem::take(&mut self.current);
                    self.cr = false;
                    if !is_noise(&line) {
                        self.lines.push(line);
                    }
                }
                '\r' => self.cr = true,
                _ => {
                    if self.cr {
                        self.current.clear();
                        self.cr = false;
                    }
                    self.current.push(ch);
                }
            }
        }
        if self.lines.len() > MAX_LINES {
            self.lines.drain(..self.lines.len() - MAX_LINES);
        }
    }

    /// A whole line from the tool's other stream (stderr), put above the
    /// line being written (a progress line on stdout) without breaking it.
    pub(crate) fn insert_line(&mut self, line: &str) {
        if !is_noise(line) {
            self.lines.push(line.to_string());
        }
        if self.lines.len() > MAX_LINES {
            self.lines.drain(..self.lines.len() - MAX_LINES);
        }
    }

    /// A line of Sector64's own (what it runs, how it went).
    pub(crate) fn note(&mut self, text: &str) {
        if !self.current.is_empty() {
            self.feed("\n");
        }
        self.feed(text);
        self.feed("\n");
    }

    pub(crate) fn clear(&mut self) {
        *self = Console::default();
    }

    /// Every line, the one being written last.
    pub(crate) fn text(&self) -> String {
        let mut s = self.lines.join("\n");
        if !self.current.is_empty() && !is_noise(&self.current) {
            if !s.is_empty() {
                s.push('\n');
            }
            s.push_str(&self.current);
        }
        s
    }
}

/// How far a job has got, from its latest output: d64copy and imgcopy
/// print `NN%  done/total` blocks; nibread and nibwrite start each track's
/// line with its number (`17.0:`), out of `tracks`.
pub(crate) fn progress(line: &str, tracks: f32) -> Option<f32> {
    let line = line.trim();
    if let Some(p) = line.rfind('%') {
        let (done, total) = line[p + 1..].trim().split_once('/')?;
        let done: f32 = done.trim().parse().ok()?;
        let total: f32 = total.trim().parse().ok()?;
        return (total > 0.0).then(|| (done / total).clamp(0.0, 1.0));
    }
    let (head, _) = line.split_once(':')?;
    let track: f32 = head.trim().parse().ok()?;
    if !head.contains('.') || tracks <= 0.0 {
        return None;
    }
    Some((track / tracks).clamp(0.0, 1.0))
}

/// Why a step failed, from its output, when its exit code doesn't say:
/// d64copy and imgcopy exit with 0 even when the copy failed (only `N
/// blocks copied.` says it worked), and nibtools exit with 0 on most
/// errors.
pub(crate) fn failure(program: &str, output: &str) -> Option<String> {
    let fatal = output
        .lines()
        .find(|l| l.starts_with("[Fatal]"))
        .map(|l| l.trim_start_matches("[Fatal]").trim().to_string());
    match program {
        D64COPY | IMGCOPY => {
            if let Some(f) = fatal {
                Some(f)
            } else if !output.contains("blocks copied.") {
                Some(format!("{program} didn't finish the copy"))
            } else {
                None
            }
        }
        NIBREAD | NIBWRITE if output.contains("Failed port transfer test") => Some(
            "nibtools couldn't use a parallel cable: on a 1541 they need an XP1541 \
             parallel cable to the ZoomFloppy as well as the serial one"
                .into(),
        ),
        NIBREAD | NIBWRITE => [
            "Is your X-cable properly configured?",
            "Floppy drive initialization failed",
            "Operation failed",
            "Couldn't create log file",
            "Unknown image type",
        ]
        .iter()
        .find(|m| output.contains(*m))
        .map(|m| m.trim_end_matches('?').to_string()),
        _ => fatal,
    }
}

/// How many tracks a nibtools job goes through: nibread reads to track 41
/// unless told otherwise; nibwrite writes the G64's tracks (byte 9 of its
/// header counts half tracks).
pub(crate) fn nib_tracks(write: bool, g64: &[u8]) -> f32 {
    if write {
        match g64.get(9) {
            Some(&h) if h > 0 => h as f32 / 2.0,
            _ => 42.0,
        }
    } else {
        41.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sector64::geometry::Geometry;

    fn args(steps: &[Step]) -> Vec<String> {
        steps
            .iter()
            .map(|s| format!("{} {}", s.program, s.args.join(" ")))
            .collect()
    }

    #[test]
    fn each_format_writes_and_reads_with_its_tool() {
        assert_eq!(
            args(&write_steps(Format::D64(35), "a.d64", 8)),
            ["d64copy a.d64 8"]
        );
        assert_eq!(
            args(&write_steps(Format::D64(40), "a.d64", 9)),
            ["d64copy -e 40 a.d64 9"]
        );
        assert_eq!(
            args(&write_steps(Format::D71, "a.d71", 8)),
            ["d64copy -2 --no-warp a.d71 8"]
        );
        assert_eq!(
            args(&write_steps(Format::D81, "a.d81", 10)),
            ["imgcopy -b -d 1581 a.d81 10"]
        );
        assert_eq!(
            args(&write_steps(Format::G64, "a.g64", 8)),
            ["nibwrite -D8 a.g64"]
        );
        assert_eq!(
            args(&read_steps(Format::D64(35), "d.d64", "d.nib", 8)),
            ["d64copy --no-warp 8 d.d64"]
        );
        assert_eq!(
            args(&read_steps(Format::D64(40), "d.d64", "d.nib", 8)),
            ["d64copy --no-warp -e 40 8 d.d64"]
        );
        assert_eq!(
            args(&read_steps(Format::D71, "d.d71", "d.nib", 8)),
            ["d64copy -2 --no-warp 8 d.d71"]
        );
        assert_eq!(
            args(&read_steps(Format::D81, "d.d81", "d.nib", 11)),
            ["imgcopy --no-warp -d 1581 11 d.d81"]
        );
        assert_eq!(
            args(&read_steps(Format::G64, "d.g64", "d.nib", 8)),
            ["nibread -D8 d.nib", "nibconv d.nib d.g64"]
        );
        for f in Format::READ {
            let tools = f.tools(false);
            for s in read_steps(f, "x", "y", 8) {
                assert!(tools.contains(&s.program), "{f:?} {}", s.program);
            }
            for s in write_steps(f, "x", 8) {
                assert!(f.tools(true).contains(&s.program), "{f:?} {}", s.program);
                assert_eq!(s.program, f.tool(true));
            }
        }
    }

    #[test]
    fn the_open_disk_picks_the_format_or_says_why_not() {
        assert_eq!(
            write_format(Some(Geometry::Cbm1541 { tracks: 35 }), false),
            Ok(Format::D64(35))
        );
        assert_eq!(
            write_format(Some(Geometry::Cbm1541 { tracks: 40 }), false),
            Ok(Format::D64(40))
        );
        // FMT-26: d64copy's end track goes to 42.
        assert_eq!(
            write_format(Some(Geometry::Cbm1541 { tracks: 42 }), false),
            Ok(Format::D64(42))
        );
        assert_eq!(
            args(&write_steps(Format::D64(42), "a.d64", 8))[0],
            "d64copy -e 42 a.d64 8"
        );
        assert_eq!(
            write_format(Some(Geometry::Cbm1571), false),
            Ok(Format::D71)
        );
        assert_eq!(
            write_format(Some(Geometry::Cbm1581), false),
            Ok(Format::D81)
        );
        assert_eq!(
            write_format(Some(Geometry::Cbm1541 { tracks: 35 }), true),
            Ok(Format::G64)
        );
        assert!(
            write_format(Some(Geometry::CmdNative { blocks: 3200 }), false)
                .unwrap_err()
                .contains("CMD")
        );
        assert!(write_format(Some(Geometry::Cbm8050), false).is_err());
        assert!(write_format(None, false)
            .unwrap_err()
            .contains("open a disk"));
    }

    #[test]
    fn commands_that_can_change_the_disk_are_confirmed() {
        for c in [
            "N0:GAMES,01",
            "s0:old",
            "V0",
            "R0:NEW=OLD",
            "C0:B=A",
            "B-W",
            "U2",
            "M-W",
            "X",
        ] {
            assert!(command_changes_disk(c), "{c}");
        }
        for c in ["I", "I0", " i0 ", "UI", "uj", "M-R"] {
            assert!(!command_changes_disk(c), "{c}");
        }
        assert_eq!(
            args(&command_steps(8, " v0 ")),
            ["cbmctrl command -- 8 V0", "cbmctrl status 8"]
        );
    }

    #[test]
    fn only_jobs_that_write_say_the_disk_may_be_half_written() {
        for f in Format::READ {
            assert!(write_steps(f, "x", 8).iter().all(|s| s.writes), "{f:?}");
            assert!(!read_steps(f, "x", "y", 8).iter().any(|s| s.writes));
        }
        assert!(command_steps(8, "n0:a,01")[0].writes);
        assert!(!command_steps(8, "i0")[0].writes);
        assert!(!dir_steps(8)[0].writes);
    }

    /// TOOL-11: what a real 1541 answered for a 35-track floppy was 1 for
    /// tracks 1, 18 and 35, and 3 for 36 to 40; with a 40-track one, 1 for all.
    #[test]
    fn a_read_stops_at_the_last_track_the_drive_finds() {
        assert_eq!(track_there(0x80), None);
        assert_eq!(track_there(1), Some(true));
        assert_eq!(track_there(3), Some(false));
        assert_eq!(track_there(2), Some(false));
        // A damaged header (9) and another ID (11) are on a track that's there.
        assert_eq!(track_there(9), Some(true));
        assert_eq!(track_there(11), Some(true));

        assert_eq!(tracks_to_check(35), [18, 1, 35]);
        assert_eq!(tracks_to_check(40), [18, 1, 35, 36, 37, 38, 39, 40]);
        let disk = |there: &[u8]| -> Vec<(u8, Option<bool>)> {
            tracks_to_check(40)
                .into_iter()
                .map(|t| (t, Some(there.contains(&t))))
                .collect()
        };
        assert_eq!(tracks_to_read(40, &disk(&[18, 1, 35])), Ok(35));
        assert_eq!(
            tracks_to_read(40, &disk(&[18, 1, 35, 36, 37, 38, 39, 40])),
            Ok(40)
        );
        // A gap is read, its sectors as errors.
        assert_eq!(tracks_to_read(40, &disk(&[18, 1, 35, 36, 38])), Ok(38));
        // One damaged track isn't a blank disk.
        assert_eq!(tracks_to_read(35, &disk(&[1, 35])), Ok(35));
        assert!(tracks_to_read(35, &disk(&[])).is_err());
        // The drive didn't say: read what was asked for.
        assert_eq!(tracks_to_read(40, &[]), Ok(40));
        assert_eq!(tracks_to_read(40, &[(18, None), (40, None)]), Ok(40));
    }

    #[test]
    fn the_console_redraws_a_line_on_carriage_return_and_drops_the_libudev_noise() {
        let mut c = Console::default();
        c.feed("/usr/lib/libudev.so.1: undefined symbol: keyctl\n");
        c.feed("\r 1: *****                     5%    21/683");
        c.feed("\r 1: *********************    21%    42/683");
        assert_eq!(c.text(), " 1: *********************    21%    42/683");
        c.feed("\r 1: *********************               \n\r 2: *");
        c.feed("\n683 blocks copied.\n");
        assert_eq!(
            c.lines,
            [
                " 1: *********************               ",
                " 2: *",
                "683 blocks copied."
            ]
        );
        c.note("Done.");
        assert_eq!(c.lines.last().unwrap(), "Done.");
        for i in 0..MAX_LINES + 50 {
            c.feed(&format!("{i}\n"));
        }
        assert_eq!(c.lines.len(), MAX_LINES);
        assert_eq!(c.lines.last().unwrap(), &(MAX_LINES + 49).to_string());
        c.clear();
        assert_eq!(c.text(), "");
    }

    #[test]
    fn progress_comes_from_block_counts_or_track_numbers() {
        let p = progress("17: ****-**            50%   340/683", 0.0).unwrap();
        assert!((p - 340.0 / 683.0).abs() < 1e-6);
        assert_eq!(progress(" 1: *               0%     0/683", 0.0), Some(0.0));
        // imgcopy writing a D81 to a real 1581.
        let p = progress("43: ********-------- 53%  1704/3200", 0.0).unwrap();
        assert!((p - 0.5325).abs() < 1e-4);
        let p = progress("17.0: (1:3", 41.0).unwrap();
        assert!((p - 17.0 / 41.0).abs() < 1e-6);
        assert_eq!(progress("41.0: (0", 35.0), Some(1.0));
        // Not progress: a drive found, a status, plain text.
        assert_eq!(progress(" 8: JiffyDOS 1541", 41.0), None);
        assert_eq!(progress("00, ok,00,00", 41.0), None);
        assert_eq!(progress("50% done", 41.0), None);
        assert_eq!(progress("", 41.0), None);
    }

    #[test]
    fn failures_are_found_in_the_output_when_the_exit_code_hides_them() {
        assert_eq!(failure(D64COPY, "\n683 blocks copied.\n"), None);
        assert_eq!(
            failure(D64COPY, "[Fatal] drive not present\n").as_deref(),
            Some("drive not present")
        );
        assert!(failure(IMGCOPY, "").unwrap().contains("didn't finish"));
        // What imgcopy printed on a real 1581 when it wasn't given -d.
        let refused = "[Warning] invalid imagetype for this drive type\n\
                       [Fatal] invalid imagetype for this drive type\n";
        assert_eq!(
            failure(IMGCOPY, refused).as_deref(),
            Some("invalid imagetype for this drive type")
        );
        assert_eq!(
            failure(NIBREAD, "Floppy drive initialization failed\n").as_deref(),
            Some("Floppy drive initialization failed")
        );
        assert_eq!(
            failure(NIBWRITE, "Is your X-cable properly configured?\n").as_deref(),
            Some("Is your X-cable properly configured")
        );
        // What nibread said on a 1541 with no parallel cable.
        let no_cable = "Testing communication...done.\nFailed port transfer test. \
                        Check cabling.\nFloppy drive initialization failed\n";
        assert!(failure(NIBREAD, no_cable).unwrap().contains("XP1541"));
        assert_eq!(failure(NIBREAD, "17.0: (1:3 ...\n"), None);
        assert_eq!(failure(CBMCTRL, " 8: 1541\n"), None);
    }

    #[test]
    fn the_drives_last_status_is_found_and_errors_told_apart() {
        // As the JiffyDOS 1541 gave them.
        let dir = "0 .\"test            \" 01 2a\n664 blocks free.             \n00, ok,00,00\n";
        assert_eq!(drive_status(dir), Some((0, "00, ok,00,00".into())));
        assert_eq!(
            drive_status("74,drive not ready,00,00\n"),
            Some((74, "74,drive not ready,00,00".into()))
        );
        assert_eq!(
            drive_status("21,read error,18,00"),
            Some((21, "21,read error,18,00".into()))
        );
        assert_eq!(drive_status(" 8: JiffyDOS 1541\n"), None);
        assert_eq!(drive_status("2    \"   directory   \"  seq\n"), None);
        assert!(is_drive_error(74) && is_drive_error(21) && is_drive_error(31));
        assert!(!is_drive_error(0) && !is_drive_error(1) && !is_drive_error(73));
        assert!(dir_steps(8)[0].drive_error_fails);
        assert!(!status_steps(8)[0].drive_error_fails);
        let c = command_steps(8, "i0");
        assert!(!c[0].drive_error_fails && c[1].drive_error_fails);
    }

    #[test]
    fn nibtools_progress_counts_the_tracks_it_goes_through() {
        let mut g64 = b"GCR-1541\x00\x54".to_vec();
        assert_eq!(nib_tracks(true, &g64), 42.0);
        g64[9] = 70;
        assert_eq!(nib_tracks(true, &g64), 35.0);
        assert_eq!(nib_tracks(true, b""), 42.0);
        assert_eq!(nib_tracks(false, &g64), 41.0);
    }

    #[test]
    fn tools_are_found_in_the_chosen_folder_or_its_bin() {
        let d = crate::test_temp::dir("s64-drive-find");
        let bin = d.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join(format!("nibconv{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&exe, b"").unwrap();
        assert_eq!(find_tool("nibconv", &d.display().to_string()), Some(exe));
        assert_eq!(
            find_tool("no-such-tool-s64", &d.display().to_string()),
            None
        );
        std::fs::remove_dir_all(&d).unwrap();
    }
}
