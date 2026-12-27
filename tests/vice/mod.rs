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
    machine: Machine,
    /// Commands sent so far: each is followed by a marker of its own.
    sent: u16,
}

/// One of VICE's machines: its program, and where it keeps the screen, the
/// keyboard buffer and the count of keys waiting in it.
#[derive(Clone, Copy)]
pub struct Machine {
    pub program: &'static str,
    screen: u16,
    keys: u16,
    waiting: u16,
}

pub const C64: Machine = Machine {
    program: "x64sc",
    screen: 0x0400,
    keys: 0x0277,
    waiting: 0x00C6,
};

/// A C128, on its 40-column screen.
pub const C128: Machine = Machine {
    program: "x128",
    screen: 0x0400,
    keys: 0x034A,
    waiting: 0x00D0,
};

pub const PLUS4: Machine = Machine {
    program: "xplus4",
    screen: 0x0C00,
    keys: 0x0527,
    waiting: 0x00EF,
};

impl Drop for Vice {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Vice {
    /// Start it with `args`, its settings in `cfg`.
    pub fn start<S: AsRef<OsStr>>(args: &[S], cfg: &Path) -> Vice {
        Vice::start_machine(C64, args, cfg)
    }

    /// Start another of VICE's machines.
    pub fn start_machine<S: AsRef<OsStr>>(machine: Machine, args: &[S], cfg: &Path) -> Vice {
        let port = monitor_port();
        let mut child = Command::new(machine.program)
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
        let mut vice = Vice {
            child,
            mon,
            machine,
            sent: 0,
        };
        // Past the prompt VICE prints as the monitor opens. Otherwise the
        // first command's reply ends there, before the command has run.
        vice.mark(&mut Vec::new());
        vice
    }

    /// A monitor command's reply. VICE prints a prompt when the monitor
    /// opens, and when a command stops the machine, as well as after each
    /// command, so a prompt doesn't say a reply is complete: a second
    /// command, a `print` of a number of its own, marks where it ends. It
    /// has to be sent on its own: VICE takes one command from each packet.
    ///
    /// Every command sent this way must be safe to send twice.
    pub fn cmd(&mut self, c: &str) -> String {
        self.mon.write_all(format!("{c}\n").as_bytes()).unwrap();
        let mut data = Vec::new();
        // Give it time to answer: VICE drops a command that arrives while
        // it's busy with the one before.
        self.read_until(&mut data, Duration::from_secs(2), |text| {
            let tail = text.rsplit('\n').next().unwrap_or("");
            tail.starts_with("(C:$") && tail.ends_with(") ")
        });
        let end = self.mark(&mut data);
        String::from_utf8_lossy(&data[..end]).into_owned()
    }

    /// Send a `print` of a number not used before and read up to its answer
    /// and the prompt after it; returns where in `data` the answer starts.
    /// A dropped one is sent again.
    fn mark(&mut self, data: &mut Vec<u8>) -> usize {
        self.sent = self.sent % 10_000 + 1;
        let id = 20_000 + self.sent;
        let answer = format!("\t{id}\n");
        for _ in 0..15 {
            self.mon
                .write_all(format!("print ${id:x}\n").as_bytes())
                .unwrap();
            let done = self.read_until(data, Duration::from_secs(2), |text| {
                let tail = text.rsplit('\n').next().unwrap_or("");
                text.contains(&answer) && tail.starts_with("(C:$") && tail.ends_with(") ")
            });
            if done {
                let text = String::from_utf8_lossy(data);
                return text.find(&answer).unwrap();
            }
        }
        panic!(
            "VICE's monitor stopped answering; it had sent {:?}",
            String::from_utf8_lossy(&data[data.len().saturating_sub(300)..])
        );
    }

    /// Read into `data` until `done` says so (true) or nothing has come for
    /// `quiet` (false).
    fn read_until(
        &mut self,
        data: &mut Vec<u8>,
        quiet: Duration,
        done: impl Fn(&str) -> bool,
    ) -> bool {
        self.mon.set_read_timeout(Some(quiet)).unwrap();
        let mut buf = [0u8; 65536];
        loop {
            match self.mon.read(&mut buf) {
                Ok(0) | Err(_) => return false,
                Ok(n) => data.extend_from_slice(&buf[..n]),
            }
            if done(&String::from_utf8_lossy(data)) {
                return true;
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
        // Again if the command was dropped (see `cmd`).
        for _ in 0..5 {
            out.clear();
            for line in self.cmd(&format!("m {from:04x} {to:04x}")).lines() {
                // The first line follows the last command's prompt.
                let Some(at) = line.find(&format!(">C:{:04x}", usize::from(from) + out.len()))
                else {
                    continue;
                };
                let row = (want - out.len()).min(16);
                out.extend(
                    line[at + 7..]
                        .split_whitespace()
                        .take(row)
                        .map_while(|b| u8::from_str_radix(b, 16).ok()),
                );
            }
            if out.len() == want {
                return out;
            }
        }
        panic!(
            "memory ${from:04X}-${to:04X}: {} of {want} bytes",
            out.len()
        );
    }

    /// The screen as 25 lines of text; what isn't a letter, digit or
    /// punctuation is a `.`.
    pub fn screen(&mut self) -> String {
        let text: String = self
            .memory(self.machine.screen, self.machine.screen + 999)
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
        let Machine {
            keys: at, waiting, ..
        } = self.machine;
        let line = [keys, &[0x0D]].concat();
        self.poke(at, &line);
        self.poke(waiting, &[line.len() as u8]);
    }

    /// Write `bytes` to memory at `at`, and see that they're there.
    pub fn poke(&mut self, at: u16, bytes: &[u8]) {
        let hex: String = bytes.iter().map(|b| format!(" {b:02x}")).collect();
        for _ in 0..5 {
            self.cmd(&format!("> {at:04x}{hex}"));
            if self.memory(at, at + bytes.len() as u16 - 1) == bytes {
                return;
            }
        }
        panic!("VICE's monitor never wrote ${at:04X}");
    }

    /// Type a line of any length and RETURN: a buffer's worth at a time,
    /// running until the machine has taken each. Leaves the machine halted
    /// with the RETURN waiting.
    pub fn type_long(&mut self, keys: &[u8]) {
        let Machine {
            keys: at, waiting, ..
        } = self.machine;
        let (first, last) = keys.split_at(keys.len() / 9 * 9);
        for chunk in first.chunks(9) {
            self.poke(at, chunk);
            self.poke(waiting, &[chunk.len() as u8]);
            let deadline = Instant::now() + Duration::from_secs(30);
            while self.memory(waiting, waiting)[0] != 0 {
                assert!(Instant::now() < deadline, "the keys were never taken");
                self.run();
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        self.type_line(last);
    }
}
