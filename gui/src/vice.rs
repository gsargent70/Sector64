//! Run in VICE: what to start, where VICE is, and the line to a VICE that's
//! already open.

use crate::*;
use std::io::ErrorKind;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

/// What Run in VICE starts.
pub(crate) struct VicePlan {
    /// The file written to the temporary folder ("games.d64", "name.prg"):
    /// the disk, or else the selected program.
    pub(crate) file_name: String,
    /// The program to load from a disk, as VICE's `-autostart image:name`
    /// takes it.
    pub(crate) program: Option<String>,
    /// Run it on a C128 (it loads where C128 BASIC starts).
    pub(crate) c128: bool,
    /// It's a SID tune: play it in VICE's `vsid` music player.
    pub(crate) sid: bool,
    /// The program, for the status line.
    pub(crate) what: String,
}

impl VicePlan {
    /// The status line for it: what's running, and where.
    pub(crate) fn running(&self, place: &str) -> String {
        if self.sid {
            return format!("Playing {} in VICE's SID player", self.what);
        }
        let machine = if self.c128 { "C128" } else { "C64" };
        format!("Running {} {place} ({machine})", self.what)
    }
}

/// Whether a program loads where a C128 keeps BASIC ($1C01, or $4001 with a
/// graphics screen), so it should run on a C128.
pub(crate) fn is_c128_load(data: &[u8]) -> bool {
    matches!(data, [0x01, 0x1C, ..] | [0x01, 0x40, ..])
}

/// A directory name as VICE's autostart takes it. VICE types
/// `LOAD"name",8,1` with lowercase ASCII becoming PETSCII capitals, so
/// letters go in lowercase and plain characters as they are. Anything that
/// can't be typed, or that would end the name early (`"`, `,`, `:`), becomes
/// the `?` wildcard, which matches any one character.
pub(crate) fn vice_load_name(raw: &[u8; 16]) -> String {
    let name: String = raw
        .iter()
        .take_while(|&&b| b != 0xA0)
        .map(|&b| match b {
            b'A'..=b'Z' => b.to_ascii_lowercase() as char,
            b'"' | b',' | b':' => '?',
            0x20..=0x40 => b as char,
            _ => '?',
        })
        .collect();
    if name.is_empty() {
        "*".into()
    } else {
        name
    }
}

/// A listed name made safe as a file name (the emulator shows it).
pub(crate) fn safe_file_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " -_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = s.trim().trim_matches('.').to_string();
    if s.is_empty() {
        "program".into()
    } else {
        s
    }
}

/// The VICE programs to try for a plan, best first: its SID player, or a
/// C128 or C64 emulator.
pub(crate) fn vice_names(plan: &VicePlan) -> &'static [&'static str] {
    if plan.sid {
        &["vsid"]
    } else if plan.c128 {
        &["x128"]
    } else {
        &["x64sc", "x64"]
    }
}

/// Find a VICE emulator: in the chosen folder (or its `bin`, as VICE's
/// Windows and macOS downloads have it), then on the PATH, then (macOS) in
/// the usual places.
pub(crate) fn find_vice(names: &[&str], dir: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if !dir.is_empty() {
        dirs.push(PathBuf::from(dir));
        dirs.push(Path::new(dir).join("bin"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    #[cfg(target_os = "macos")]
    dirs.extend(mac::vice_dirs());
    let ext = std::env::consts::EXE_SUFFIX;
    names.iter().find_map(|n| {
        dirs.iter()
            .map(|d| d.join(format!("{n}{ext}")))
            .find(|p| p.is_file())
    })
}

/// A VICE that Run in VICE started.
pub(crate) struct ViceRun {
    pub(crate) child: std::process::Child,
    /// The emulator, so a C128 program isn't sent to a C64.
    pub(crate) exe: PathBuf,
    /// The temporary folders of what it has run, removed once it closes.
    pub(crate) dirs: Vec<PathBuf>,
    /// How to give it another program to run, if it can take one.
    pub(crate) line: Option<ViceLine>,
}

impl ViceRun {
    /// Whether it's still open.
    pub(crate) fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub(crate) fn remove_dirs(&self) {
        for dir in &self.dirs {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Something sent to a VICE that's open, until it says it's running it.
pub(crate) struct ViceAsk {
    answer: Receiver<bool>,
    /// The process it was sent to.
    pub(crate) to: u32,
    pub(crate) start: Box<ViceStart>,
}

/// All it takes to start something in VICE.
pub(crate) struct ViceStart {
    pub(crate) plan: VicePlan,
    pub(crate) exe: PathBuf,
    /// The temporary folder the disk or program was written to.
    pub(crate) dir: PathBuf,
    /// The file, and the program in it, as `-autostart` takes them.
    pub(crate) target: std::ffi::OsString,
}

impl ViceAsk {
    /// Whether VICE took it, once that's known.
    pub(crate) fn poll(&self) -> Option<bool> {
        match self.answer.try_recv() {
            Ok(took) => Some(took),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(false),
        }
    }
}

/// A line to a running VICE, through its remote monitor.
///
/// That monitor listens on a port of this computer and takes orders from
/// whoever connects, a web page included, so the port must not stay open.
/// VICE is started with it, Sector64 connects, and the first thing it says
/// is to close the port: the line already made goes on working, and nobody
/// else can connect. It also means VICE has no open port to keep if it saves
/// its settings. All of it happens on a thread of its own.
pub(crate) struct ViceLine {
    asks: Sender<(String, Sender<bool>)>,
}

impl ViceLine {
    /// The options to start VICE with, and the line to it.
    pub(crate) fn open() -> Option<([String; 3], ViceLine)> {
        // A port that's free now. Should something else take it first, VICE
        // starts all the same, and the next program starts another.
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))
            .and_then(|l| l.local_addr())
            .ok()?
            .port();
        let (asks, asked) = std::sync::mpsc::channel::<(String, Sender<bool>)>();
        std::thread::spawn(move || {
            let mut line = match Monitor::connect(port) {
                Ok(line) => line,
                // Dropping `asked` answers no to anything sent.
                Err(_) => return,
            };
            for (target, answer) in asked {
                let took = line.autostart(&target).is_ok();
                let _ = answer.send(took);
                if !took {
                    return;
                }
            }
        });
        let options = [
            "-remotemonitor".to_string(),
            "-remotemonitoraddress".into(),
            format!("ip4://127.0.0.1:{port}"),
        ];
        Some((options, ViceLine { asks }))
    }

    /// A line whose far end is the test's.
    #[cfg(all(test, unix))]
    pub(crate) fn fake() -> (ViceLine, Receiver<(String, Sender<bool>)>) {
        let (asks, asked) = std::sync::mpsc::channel();
        (ViceLine { asks }, asked)
    }

    /// Ask VICE (process `to`) to start something. `Err` gives it back when the line can't
    /// carry it.
    pub(crate) fn ask(&self, to: u32, start: Box<ViceStart>) -> Result<ViceAsk, Box<ViceStart>> {
        // The monitor's command is one line with the name in quotes.
        let target = match start.target.to_str() {
            Some(t) if !t.contains(['"', '\n', '\r']) => t.to_string(),
            _ => return Err(start),
        };
        let (tx, answer) = std::sync::mpsc::channel();
        match self.asks.send((target, tx)) {
            Ok(()) => Ok(ViceAsk { answer, to, start }),
            Err(_) => Err(start),
        }
    }
}

/// The far end of a [`ViceLine`]: VICE's remote monitor. It stops the
/// emulated machine at each command, until `x`, and takes one command from
/// each packet, so each waits for the reply to the last.
struct Monitor(std::net::TcpStream);

impl Monitor {
    /// Connect to a VICE that's starting, and have it close the port.
    fn connect(port: u16) -> std::io::Result<Monitor> {
        let until = Instant::now() + Duration::from_secs(15);
        let stream = loop {
            match std::net::TcpStream::connect(("127.0.0.1", port)) {
                Ok(s) => break s,
                Err(e) if Instant::now() > until => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        };
        let mut line = Monitor(stream);
        // The answer is the prompt, after the one the monitor opens with.
        line.command("resourceset \"MonitorServer\" \"0\"", until, |r| {
            r.matches("(C:$").count() >= 2
        })?;
        line.resume()?;
        Ok(line)
    }

    /// Reset the machine, attach `target` and run it.
    fn autostart(&mut self, target: &str) -> std::io::Result<()> {
        let until = Instant::now() + Duration::from_secs(5);
        self.command(&format!("autostart \"{target}\""), until, |r| {
            r.contains("autostarting") && r.contains('\n')
        })?;
        self.resume()
    }

    /// Send a command until `done` says its reply is all there. VICE drops
    /// what arrives while it's starting, or right behind another command, so
    /// one that isn't answered within a second is sent again.
    fn command(
        &mut self,
        command: &str,
        until: Instant,
        done: impl Fn(&str) -> bool,
    ) -> std::io::Result<()> {
        use std::io::{Read as _, Write as _};
        let (mut reply, mut buf) = (String::new(), [0; 4096]);
        self.0.set_read_timeout(Some(Duration::from_secs(1)))?;
        while Instant::now() < until {
            self.0.write_all(format!("{command}\n").as_bytes())?;
            loop {
                match self.0.read(&mut buf) {
                    Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                    Ok(n) => reply.push_str(&String::from_utf8_lossy(&buf[..n])),
                    // Unix says the first, Windows the second.
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                        break
                    }
                    Err(e) => return Err(e),
                }
                if done(&reply) {
                    return Ok(());
                }
            }
        }
        Err(ErrorKind::TimedOut.into())
    }

    /// Let the machine go on. There's no reply to wait for, so this gives
    /// VICE time to read it (it looks once a frame) before anything else is
    /// sent.
    fn resume(&mut self) -> std::io::Result<()> {
        use std::io::Write as _;
        self.0.write_all(b"x\n")?;
        std::thread::sleep(Duration::from_millis(200));
        Ok(())
    }
}
