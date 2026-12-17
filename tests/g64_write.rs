//! The G64s Sector64 writes, read by others: nibtools' `nibconv` back into
//! a D64 with its error table, VICE's `c1541` file by file, and the 1541's
//! own ROM, in VICE's emulated drive, asked for each bad sector. Each part
//! is skipped (not failed) without its tool.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use sector64::basic::Dialect;
use sector64::tokenize::tokenize;
use sector64::{g64, Disk, FileType};

const BLOCKS: usize = 683;

fn installed(tool: &str) -> bool {
    let found = Command::new(tool)
        .arg("-help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok();
    if !found {
        eprintln!("skipping: {tool} not on PATH");
    }
    found
}

fn workdir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A disk with most blocks in use.
fn full_disk() -> Disk {
    let mut disk = Disk::format("G64 TEST", "GT");
    let mut x = 1u32;
    for n in 0..8 {
        let data: Vec<u8> = (0..20_000)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 24) as u8
            })
            .collect();
        disk.write_file(&format!("FILE{n}"), FileType::Prg, &data)
            .unwrap();
    }
    disk
}

/// The block number of a track and sector.
fn block(track: u8, sector: u8) -> usize {
    let geometry = Disk::format("X", "01").geometry();
    (1..track)
        .map(|t| geometry.sector_count(t).unwrap() as usize)
        .sum::<usize>()
        + usize::from(sector)
}

/// `disk` with these error codes in its error table.
fn with_errors(disk: &Disk, errors: &[(usize, u8)]) -> Disk {
    let mut bytes = disk.as_bytes().to_vec();
    let mut table = vec![1u8; BLOCKS];
    for &(i, code) in errors {
        table[i] = code;
    }
    bytes.extend(table);
    Disk::load(bytes).unwrap()
}

#[test]
fn nibconv_reads_back_the_d64_and_its_errors() {
    if !installed("nibconv") {
        return;
    }
    let dir = workdir("g64_write_nibconv");
    let (made, back) = (dir.join("made.g64"), dir.join("back.d64"));
    let read_back = |disk: &Disk| {
        let _ = std::fs::remove_file(&back);
        std::fs::write(&made, g64::from_disk(disk).unwrap()).unwrap();
        let _ = Command::new("nibconv").arg(&made).arg(&back).output();
        std::fs::read(&back).expect("nibconv wrote a D64")
    };
    let good = full_disk();
    let d64 = read_back(&good);
    assert!(d64[..BLOCKS * 256] == good.as_bytes()[..]);

    let errors = [
        (block(2, 5), 2),
        (block(9, 0), 4),
        (block(20, 18), 5),
        (block(35, 16), 9),
    ];
    let bad = with_errors(&good, &errors);
    let d64 = read_back(&bad);
    assert_eq!(d64.len(), BLOCKS * 257, "it has an error table");
    for i in 0..BLOCKS {
        let expect = errors.iter().find(|e| e.0 == i);
        let got = d64[BLOCKS * 256 + i];
        assert_eq!(got != 1, expect.is_some(), "block {i}: nibconv says {got}");
        if expect.is_none() {
            let at = i * 256..(i + 1) * 256;
            assert!(d64[at.clone()] == good.as_bytes()[at], "block {i}");
        }
    }
}

#[test]
fn c1541_reads_every_file() {
    if !installed("c1541") {
        return;
    }
    let dir = workdir("g64_write_c1541");
    let made = dir.join("made.g64");
    let disk = full_disk();
    std::fs::write(&made, g64::from_disk(&disk).unwrap()).unwrap();
    let entries = disk.directory().unwrap();
    assert_eq!(entries.len(), 8);
    for e in &entries {
        let out = dir.join("out.prg");
        let _ = std::fs::remove_file(&out);
        Command::new("c1541")
            .arg(&made)
            .args(["-read", &e.name.to_lowercase()])
            .arg(&out)
            .output()
            .unwrap();
        let theirs = std::fs::read(&out).expect("c1541 read the file");
        assert!(
            theirs == disk.read_file(e.first_track, e.first_sector).unwrap(),
            "{}",
            e.name
        );
    }
}

/// VICE, stopped when dropped.
struct Vice(Child);

impl Drop for Vice {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A monitor command's reply, up to the next `(C:$xxxx) ` prompt.
fn monitor(mon: &mut TcpStream, command: &str) -> String {
    mon.write_all(format!("{command}\n").as_bytes()).unwrap();
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = mon.read(&mut buf).unwrap();
        data.extend_from_slice(&buf[..n]);
        let text = String::from_utf8_lossy(&data);
        let last = text.rsplit('\n').next().unwrap_or("");
        if n == 0 || (last.starts_with("(C:$") && last.ends_with(") ")) {
            return text.into_owned();
        }
    }
}

/// What the 1541's DOS says of each track and sector on the G64, whose
/// program `ASK` puts the answers at $C001 on and their count at $C000.
fn ask_the_drive(g64: &Path, count: usize, port: u16, cfg: &Path) -> Vec<u8> {
    let _vice = Vice(
        Command::new("x64sc")
            .args(["-default", "-console", "-sounddev", "dummy", "-warp"])
            .args([
                "-drive8truedrive",
                "-remotemonitor",
                "-remotemonitoraddress",
            ])
            .arg(format!("ip4://127.0.0.1:{port}"))
            .arg("-autostart")
            .arg(g64)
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
    mon.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let until = Instant::now() + Duration::from_secs(90);
    loop {
        let dump = monitor(&mut mon, "m c000 c00f");
        let bytes: Vec<u8> = dump
            .split(">C:c000")
            .nth(1)
            .unwrap_or_default()
            .split_whitespace()
            .take(16)
            .filter_map(|b| u8::from_str_radix(b, 16).ok())
            .collect();
        // $FF marks the end, so nothing left in RAM is taken for it.
        if bytes.len() == 16 && bytes[0] as usize == count && bytes[count + 1] == 0xFF {
            return bytes[1..=count].to_vec();
        }
        assert!(Instant::now() < until, "the program never finished: {dump}");
        // Connecting during the autostart can leave VICE at normal speed.
        monitor(&mut mon, "warp on");
        mon.write_all(b"x\n").unwrap();
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// The DOS gives the error the D64's table had (23 for a 24). It checks the first header
/// it meets on a track before it looks for the one it wants, so a whole
/// track has the errors found there.
#[test]
fn a_1541_gives_the_same_errors() {
    if !installed("x64sc") {
        return;
    }
    let dir = workdir("g64_write_1541");
    // (track, sector, the table's code, whole track, the DOS's error)
    let asked: [(u8, u8, u8, bool, u8); 9] = [
        (1, 3, 1, false, 0),
        (2, 3, 2, false, 20),
        (3, 3, 3, true, 21),
        (4, 3, 4, false, 22),
        (5, 3, 5, false, 23),
        (6, 3, 9, true, 27),
        (7, 3, 0x0B, true, 29),
        // A 1541 never says 24: it doesn't check that data is GCR.
        (8, 3, 6, false, 23),
        (35, 16, 1, false, 0),
    ];
    let spots: Vec<String> = asked.iter().map(|a| format!("{},{}", a.0, a.1)).collect();
    let n = asked.len();
    let program = format!(
        "10 OPEN15,8,15:OPEN2,8,2,\"#\"\n\
         20 FORI=1TO{n}:READT,S:PRINT#15,\"U1 2 0\";T;S:INPUT#15,E:POKE49152+I,E:NEXT\n\
         30 POKE49153+{n},255:POKE49152,{n}\n\
         40 DATA {}\n",
        spots.join(",")
    );
    let mut disk = Disk::format("ASK", "AK");
    disk.write_file(
        "ASK",
        FileType::Prg,
        &tokenize(&program, Dialect::V2, None).unwrap().prg,
    )
    .unwrap();
    let mut errors = Vec::new();
    for &(track, sector, code, whole, _) in &asked {
        if whole {
            let sectors = disk.geometry().sector_count(track).unwrap() as u8;
            errors.extend((0..sectors).map(|s| (block(track, s), code)));
        } else {
            errors.push((block(track, sector), code));
        }
    }
    let path = dir.join("ask.g64");
    std::fs::write(&path, g64::from_disk(&with_errors(&disk, &errors)).unwrap()).unwrap();
    let said = ask_the_drive(&path, n, 6571, &dir);
    let expect: Vec<u8> = asked.iter().map(|a| a.4).collect();
    assert_eq!(said, expect);
}
