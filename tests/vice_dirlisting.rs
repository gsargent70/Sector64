//! The directory as a C64 lists it (VIEW-17), against a C64 in VICE: after
//! `LOAD"$",8`, the drive's listing is in memory as BASIC lines, each line
//! number a block count and each line's text what `LIST` prints after it.
//! Sector64's PETSCII listing has the same lines, byte for byte, on a 1541
//! and a 1581 disk. Skipped (not failed) when `x64sc` isn't on `PATH`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use sector64::dirlisting::{c64_listing, to_petscii};
use sector64::{Disk, FileType};

struct Vice(Child);

impl Drop for Vice {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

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

/// Memory from `from` to `to`, read through the monitor.
fn memory(mon: &mut TcpStream, from: u16, to: u16) -> Vec<u8> {
    let mut out = Vec::new();
    for line in cmd(mon, &format!("m {from:04x} {to:04x}")).lines() {
        let Some(at) = line.find(">C:") else { continue };
        let rest = &line[at + 3..];
        let addr = usize::from_str_radix(&rest[..4], 16).unwrap();
        let want = 16.min(to as usize + 1 - addr);
        out.extend(
            rest[4..]
                .split_whitespace()
                .take(want)
                .filter_map(|b| u8::from_str_radix(b, 16).ok()),
        );
    }
    out
}

/// The lines a C64 lists after loading `$` from `img` in drive 8 (a
/// `drive`: 1541 or 1581).
fn c64_lines(img: &Path, drive: &str, port: u16, cfg: &Path) -> Vec<Vec<u8>> {
    let _vice = Vice(
        Command::new("x64sc")
            .args(["-default", "-console", "-sounddev", "dummy", "-warp"])
            .args(["-remotemonitor", "-remotemonitoraddress"])
            .arg(format!("ip4://127.0.0.1:{port}"))
            .args(["-initbreak", "ready", "-drive8type", drive, "-8"])
            .arg(img)
            .env("XDG_CONFIG_HOME", cfg)
            .env("HOME", cfg)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut mon = (0..100)
        .find_map(|_| {
            std::thread::sleep(Duration::from_millis(200));
            TcpStream::connect(("127.0.0.1", port)).ok()
        })
        .expect("VICE's monitor");
    mon.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    cmd(&mut mon, "");
    let keys = b"LOAD\"$\",8\r";
    let typed: String = keys.iter().map(|b| format!(" {b:02x}")).collect();
    cmd(&mut mon, &format!("> 0277{typed}"));
    cmd(&mut mon, &format!("> 00c6 {:02x}", keys.len()));
    cmd(&mut mon, "break a474");
    // Run on to each READY. until LOADING has been and gone.
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        assert!(Instant::now() < deadline, "the load didn't finish");
        cmd(&mut mon, "x");
        let screen = memory(&mut mon, 0x0400, 0x07E7);
        // "LOADING" in screen codes, then READY. after it.
        let loading = [12, 15, 1, 4, 9, 14, 7];
        if let Some(at) = screen.windows(7).position(|w| w == loading) {
            if screen[at..].windows(6).any(|w| w == [18, 5, 1, 4, 25, 46]) {
                break;
            }
        }
    }
    let mem = memory(&mut mon, 0x0801, 0x1FFF);
    let mut lines = Vec::new();
    let mut p = 0usize;
    loop {
        let link = usize::from(mem[p]) | usize::from(mem[p + 1]) << 8;
        if link == 0 {
            break;
        }
        let num = u16::from(mem[p + 2]) | u16::from(mem[p + 3]) << 8;
        let end = p + 4 + mem[p + 4..].iter().position(|&b| b == 0).unwrap();
        let mut line = format!("{num} ").into_bytes();
        line.extend_from_slice(&mem[p + 4..end]);
        lines.push(line);
        p = link - 0x0801;
    }
    lines
}

#[test]
fn the_listing_is_what_a_c64_lists() {
    if Command::new("x64sc")
        .arg("-help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_err()
    {
        eprintln!("skipping: x64sc not found");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("vice_dirlisting");
    let _ = std::fs::remove_dir_all(&dir);
    let cfg = dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();

    let mut d64 = Disk::format("TEST DISK", "01");
    d64.write_file("HELLO", FileType::Prg, &[1; 3000]).unwrap();
    d64.write_file("BIG ONE", FileType::Prg, &[2; 30000])
        .unwrap();
    d64.write_file("NOTES", FileType::Seq, &[3; 100]).unwrap();
    d64.set_locked(2, true).unwrap();
    let mut d81 = Disk::format_d81("MY GAME", "G1");
    d81.write_file("INTRO", FileType::Prg, &[4; 200]).unwrap();
    d81.add_separator(sector64::diredit::SEPARATOR, Some(0))
        .unwrap();
    d81.write_file("READ ME", FileType::Seq, &[5; 20]).unwrap();
    d81.set_locked(0, true).unwrap();

    for (i, (disk, name, drive)) in [(d64, "t.d64", "1541"), (d81, "t.d81", "1581")]
        .into_iter()
        .enumerate()
    {
        let img = dir.join(name);
        std::fs::write(&img, disk.as_bytes()).unwrap();
        let theirs = c64_lines(&img, drive, 6720 + i as u16, &cfg);
        let ours: Vec<Vec<u8>> = to_petscii(&c64_listing(&disk).unwrap())
            .split(|&b| b == 0x0D)
            .filter(|l| !l.is_empty())
            .map(<[u8]>::to_vec)
            .collect();
        assert_eq!(
            ours,
            theirs,
            "{name}: ours {:?}",
            ours.iter()
                .map(|l| String::from_utf8_lossy(l))
                .collect::<Vec<_>>()
        );
    }
}
