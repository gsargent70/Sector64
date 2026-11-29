//! The boot menu run on a C64 in VICE (`x64sc`, no window, no sound).
//!
//! Builds a disk with a BASIC program and a machine-code one, adds a boot
//! menu, autostarts the disk, and drives the C64 through VICE's remote
//! monitor (one connection, as VICE prefers): wait for the menu's WHICH
//! prompt in screen RAM, put a number and RETURN in the keyboard buffer,
//! then wait for the chosen program's own output. Skipped (not failed)
//! when `x64sc` isn't on `PATH`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use sector64::basic::Dialect;
use sector64::tokenize::tokenize;
use sector64::{Disk, FileType};

fn x64sc_available() -> bool {
    Command::new("x64sc")
        .arg("-help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

/// VICE running a disk, stopped when dropped.
struct Vice(Child);

impl Drop for Vice {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(disk: &Path, port: u16, cfg: &Path) -> Vice {
    Vice(
        Command::new("x64sc")
            .args(["-default", "-console", "-sounddev", "dummy", "-warp"])
            .args(["-remotemonitor", "-remotemonitoraddress"])
            .arg(format!("ip4://127.0.0.1:{port}"))
            .arg("-autostart")
            .arg(disk)
            .env("XDG_CONFIG_HOME", cfg)
            .env("HOME", cfg)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    )
}

/// A monitor command's reply, up to the next `(C:$xxxx) ` prompt.
fn cmd(mon: &mut TcpStream, c: &str) -> String {
    mon.write_all(format!("{c}\n").as_bytes()).unwrap();
    let mut data = Vec::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = mon.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        let text = String::from_utf8_lossy(&data);
        let tail = text.rsplit('\n').next().unwrap_or("");
        if tail.starts_with("(C:$") && tail.ends_with(") ") {
            break;
        }
    }
    String::from_utf8_lossy(&data).into_owned()
}

/// The screen as text: screen codes at $0400 turned into letters, digits
/// and punctuation (anything else as `.`).
fn screen(mon: &mut TcpStream) -> String {
    let mut codes = Vec::new();
    for line in cmd(mon, "m 0400 07e7").lines() {
        // The first line follows the last command's prompt on the same line.
        let Some(at) = line.find(">C:") else {
            continue;
        };
        let rest = &line[at + 3..];
        let addr = usize::from_str_radix(&rest[..4], 16).unwrap();
        let want = 16.min(0x7E8 - addr);
        codes.extend(
            rest[4..]
                .split_whitespace()
                .take(want)
                .filter_map(|b| u8::from_str_radix(b, 16).ok()),
        );
    }
    let text: String = codes
        .iter()
        .take(1000)
        .map(|&c| match c & 0x7F {
            0 => '@',
            c @ 1..=26 => char::from(b'A' + c - 1),
            c @ 32..=63 => char::from(c),
            _ => '.',
        })
        .collect();
    text.as_bytes()
        .chunks(40)
        .map(|r| String::from_utf8_lossy(r).into_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Look at the screen every half second until `text` is on it.
fn wait_for(mon: &mut TcpStream, text: &str) -> Result<String, String> {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut last = String::new();
    while Instant::now() < deadline {
        last = screen(mon);
        if last.contains(text) {
            return Ok(last);
        }
        mon.write_all(b"x\n").unwrap(); // carry on running
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(last)
}

fn pick(disk: &Path, choice: &str, expect: &str, port: u16, cfg: &Path) -> Result<String, String> {
    let _vice = start(disk, port, cfg);
    let mut mon = (0..100)
        .find_map(|_| {
            std::thread::sleep(Duration::from_millis(200));
            TcpStream::connect(("127.0.0.1", port)).ok()
        })
        .expect("VICE's monitor");
    mon.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    wait_for(&mut mon, "WHICH").map_err(|s| format!("no WHICH prompt:\n{s}"))?;
    let keys: String = choice.bytes().map(|b| format!(" {b:02x}")).collect();
    cmd(&mut mon, &format!("> 0277{keys} 0d"));
    cmd(&mut mon, &format!("> 00c6 {:02x}", choice.len() + 1));
    mon.write_all(b"x\n").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let shown = wait_for(&mut mon, expect);
    let _ = mon.write_all(b"x\n");
    shown
}

#[test]
fn the_boot_menu_loads_and_starts_the_program_picked() {
    if !x64sc_available() {
        eprintln!("skipping: x64sc (VICE) not found on PATH");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("vice_bootmenu");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cfg")).unwrap();

    let basic = tokenize("10 PRINT \"PICKED GAME ONE\"\n", Dialect::V2, Some(0x0801))
        .unwrap()
        .prg;
    // At $C000: write "ML" to screen row 10, then RTS.
    let ml = [
        0x00, 0xC0, 0xA9, 0x0D, 0x8D, 0x90, 0x05, 0xA9, 0x0C, 0x8D, 0x91, 0x05, 0x60,
    ];
    let mut d = Disk::format("MY GAMES", "G1");
    d.write_file("GAME ONE", FileType::Prg, &basic).unwrap();
    d.write_file("NOTES", FileType::Seq, b"not listed").unwrap();
    d.write_file("ML TOOL", FileType::Prg, &ml).unwrap();
    assert_eq!(d.add_boot_menu("MENU").unwrap(), 2);
    let disk = dir.join("menu.d64");
    std::fs::write(&disk, d.as_bytes()).unwrap();

    let port = 6500 + (std::process::id() % 400) as u16;
    // 1: a BASIC program, started with RUN.
    let s = pick(&disk, "1", "PICKED GAME ONE", port, &dir.join("cfg"))
        .unwrap_or_else(|s| panic!("{s}"));
    assert!(
        s.contains("LOAD\"GAME ONE\",8,1") && s.contains("\nRUN"),
        "{s}"
    );
    // 2: machine code at $C000, started with SYS.
    let s = pick(&disk, "2", "\nML", port + 1, &dir.join("cfg")).unwrap_or_else(|s| panic!("{s}"));
    assert!(s.contains("SYS 49152"), "{s}");
}
