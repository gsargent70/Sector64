//! A C64 in VICE (`x64sc`, no window, no sound) driven through its remote
//! monitor, for the tests that check what a real machine does.
#![allow(dead_code)]

use std::ffi::OsStr;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub fn available(program: &str) -> bool {
    let found = Command::new(program)
        .arg("-help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok();
    if !found {
        eprintln!("skipping: {program} (VICE) not found on PATH");
    }
    found
}

/// A port nothing is listening on.
pub fn free_port() -> u16 {
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .unwrap()
        .port()
}

/// A port for a VICE monitor. `free_port`'s can be handed to another test
/// before VICE binds it (the system picks them at random from the same
/// range), and then two tests share a C64. These come from a block of 40
/// below that range for this process, in turn, skipping any in use.
fn monitor_port() -> u16 {
    use std::sync::atomic::{AtomicU16, Ordering};
    static NEXT: AtomicU16 = AtomicU16::new(0);
    let base = 20_000 + (std::process::id() % 300) as u16 * 40;
    (0..40)
        .map(|_| base + NEXT.fetch_add(1, Ordering::Relaxed) % 40)
        .find(|&p| std::net::TcpListener::bind(("127.0.0.1", p)).is_ok())
        .unwrap_or_else(free_port)
}

/// A running C64, stopped when dropped. The machine is halted while the
/// monitor has it; [`Vice::run`] lets it carry on.
pub struct Vice {
    child: Child,
    mon: TcpStream,
}

impl Drop for Vice {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Vice {
    /// Start it with `args`, its settings in `cfg`.
    pub fn start<S: AsRef<OsStr>>(args: &[S], cfg: &Path) -> Vice {
        let port = monitor_port();
        let mut child = Command::new("x64sc")
            .args(["-default", "-console", "-sounddev", "dummy", "-warp"])
            .args(["-remotemonitor", "-remotemonitoraddress"])
            .arg(format!("ip4://127.0.0.1:{port}"))
            .args(args)
            .env("XDG_CONFIG_HOME", cfg)
            .env("HOME", cfg)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mon = (0..100).find_map(|_| {
            std::thread::sleep(Duration::from_millis(100));
            TcpStream::connect(("127.0.0.1", port)).ok()
        });
        let Some(mon) = mon else {
            let _ = child.kill();
            panic!("VICE's monitor never answered");
        };
        mon.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut vice = Vice { child, mon };
        // Past the prompt VICE prints as the monitor opens. Otherwise the
        // first command's reply ends there, before the command has run, and
        // the next command can reach VICE while it's still busy and be lost.
        vice.send("print $abcd", "\t43981");
        vice
    }

    /// A monitor command's reply. VICE prints a prompt when the monitor
    /// opens as well as after each command, so a second command marks where
    /// the first one's reply ends. It has to be sent on its own: VICE takes
    /// one command from each packet.
    pub fn cmd(&mut self, c: &str) -> String {
        let reply = self.send(c, "");
        reply + &self.send("print $abcd", "\t43981")
    }

    /// Send a command and read up to a prompt with `mark` before it.
    fn send(&mut self, c: &str, mark: &str) -> String {
        self.mon.write_all(format!("{c}\n").as_bytes()).unwrap();
        let mut data = Vec::new();
        let mut buf = [0u8; 65536];
        loop {
            let n = self.mon.read(&mut buf).unwrap_or_else(|e| {
                panic!(
                    "VICE's monitor: no answer to {c:?} ({e}); it had sent {:?}",
                    String::from_utf8_lossy(&data)
                )
            });
            data.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&data);
            let tail = text.rsplit('\n').next().unwrap_or("");
            let prompt = tail.starts_with("(C:$") && tail.ends_with(") ");
            if n == 0 || prompt && text.contains(mark) {
                return text.into_owned();
            }
        }
    }

    /// Carry on running.
    pub fn run(&mut self) {
        self.mon.write_all(b"x\n").unwrap();
    }

    /// The bytes the processor sees from `from` to `to`, both included.
    pub fn memory(&mut self, from: u16, to: u16) -> Vec<u8> {
        let want = usize::from(to - from) + 1;
        let mut out = Vec::new();
        for line in self.cmd(&format!("m {from:04x} {to:04x}")).lines() {
            // The first line follows the last command's prompt.
            let Some(at) = line.find(">C:") else { continue };
            let row = (want - out.len()).min(16);
            out.extend(
                line[at + 7..]
                    .split_whitespace()
                    .take(row)
                    .map_while(|b| u8::from_str_radix(b, 16).ok()),
            );
        }
        assert_eq!(out.len(), want, "memory ${from:04X}-${to:04X}");
        out
    }

    /// The screen as 25 lines of text; what isn't a letter, digit or
    /// punctuation is a `.`.
    pub fn screen(&mut self) -> String {
        let text: String = self
            .memory(0x0400, 0x07E7)
            .iter()
            .map(|&c| match c & 0x7F {
                0 => '@',
                c @ 1..=26 => char::from(b'A' + c - 1),
                c @ 32..=63 => char::from(c),
                _ => '.',
            })
            .collect();
        let rows: Vec<&str> = (0..25).map(|r| &text[r * 40..][..40]).collect();
        rows.join("\n")
    }

    /// Run until `text` is on the screen (or a minute has passed: then what
    /// is there instead). Leaves the machine halted.
    pub fn wait_for(&mut self, text: &str) -> Result<String, String> {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let shown = self.screen();
            if shown.contains(text) {
                return Ok(shown);
            }
            if Instant::now() > deadline {
                return Err(shown);
            }
            self.run();
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    /// Type `keys` (at most 9, in PETSCII) and RETURN.
    pub fn type_line(&mut self, keys: &[u8]) {
        assert!(keys.len() < 10);
        let hex: String = keys.iter().map(|b| format!(" {b:02x}")).collect();
        self.cmd(&format!("> 0277{hex} 0d"));
        self.cmd(&format!("> 00c6 {:02x}", keys.len() + 1));
    }
}
