//! The EasyFlash cartridges Sector64 makes (`src/easyflash.rs`): their menu
//! worked by keyboard and joystick on a C64 in VICE (`x64sc`), what it
//! starts compared with the program in memory, the CRT read by `cartconv`,
//! and the menu's code assembled again from its source by `64tass`. Each is
//! skipped (not failed) without its program.

mod vice;

use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

use sector64::basic::Dialect;
use sector64::easyflash::make;
use sector64::tokenize::tokenize;

fn dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("vice_easyflash")
        .join(tag);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cfg")).unwrap();
    dir
}

type Programs = Vec<(String, Vec<u8>)>;

/// A C64 switched on with a cartridge of `programs`, at its menu.
fn boot(tag: &str, programs: &Programs, more: &[String]) -> vice::Vice {
    let dir = dir(tag);
    let crt = dir.join("test.crt");
    let c = make("TEST MENU", programs).unwrap();
    assert!(c.skipped.is_empty(), "{:?}", c.skipped);
    std::fs::write(&crt, &c.crt).unwrap();
    // Without +easyflashcrtwrite VICE writes the CRT again as it quits.
    let mut args = vec![
        "+easyflashcrtwrite".to_string(),
        "-cartcrt".to_string(),
        crt.display().to_string(),
    ];
    args.extend_from_slice(more);
    let mut c64 = vice::Vice::start(&args, &dir.join("cfg"));
    expect(&mut c64, "FOR BASIC");
    c64
}

fn expect(c64: &mut vice::Vice, text: &str) -> String {
    c64.wait_for(text)
        .unwrap_or_else(|s| panic!("no {text}:\n{s}"))
}

fn basic(text: &str) -> Vec<u8> {
    tokenize(text, Dialect::V2, Some(0x0801)).unwrap().prg
}

/// Machine code that prints `text` through the KERNAL and returns.
fn printer(at: u16, text: &str) -> Vec<u8> {
    let [lo, hi] = (at + 14).to_le_bytes();
    let mut code = at.to_le_bytes().to_vec();
    code.extend([
        0xA2, 0, 0xBD, lo, hi, 0xF0, 6, 0x20, 0xD2, 0xFF, 0xE8, 0xD0, 0xF5, 0x60,
    ]);
    code.extend(text.bytes());
    code.push(0);
    code
}

/// `prg` made `len` bytes long (after its load address) with noise.
fn filled(mut prg: Vec<u8>, len: usize) -> Vec<u8> {
    let mut x = 1u32;
    while prg.len() < len + 2 {
        x = x.wrapping_mul(69069).wrapping_add(1);
        prg.push((x >> 16) as u8);
    }
    prg
}

/// Press keys at the menu, given time to act on them.
fn press(c64: &mut vice::Vice, keys: &[u8]) {
    c64.poke(0x0277, keys);
    c64.poke(0x00C6, &[keys.len() as u8]);
    c64.run();
}

/// Everything from the program's load address on is as in the PRG, read from
/// RAM whatever is mapped over it.
fn in_memory(c64: &mut vice::Vice, prg: &[u8]) {
    c64.cmd("bank ram");
    let from = u16::from_le_bytes([prg[0], prg[1]]);
    let to = (usize::from(from) + prg.len() - 3) as u16;
    let got = c64.memory(from, to);
    let want = &prg[2..];
    let differs = got.iter().zip(want).position(|(a, b)| a != b);
    assert_eq!(differs, None, "first byte that differs, from ${from:04X}");
    assert_eq!(got.len(), want.len());
    c64.cmd("bank cpu");
}

#[test]
fn the_menu_lists_and_starts_programs() {
    if !vice::available("x64sc") {
        return;
    }
    let total = basic(
        "10 DIM A(20):FOR I=0 TO 20:A(I)=I:NEXT\n\
         20 T=T+A(N):N=N+1:IF N<21 GOTO 20\n\
         30 PRINT\"TOTAL\"T:PRINT\"DRIVE\"PEEK(186)\"FREE\"FRE(0)+65536\n",
    );
    let programs = vec![
        ("FIRST".to_string(), basic("10 PRINT\"THE FIRST\"\n")),
        ("TOTAL".to_string(), total.clone()),
        ("AT C000".to_string(), printer(0xC000, "FROM C000")),
    ];
    // Down once, RETURN: the second. BASIC has all its memory, as after a
    // LOAD: 38911 less the program and its variables.
    let mut c64 = boot("basic", &programs, &[]);
    let menu = c64.screen();
    for want in ["TEST MENU", "FIRST", "AT C000", "3 PROGRAMS", "JOYSTICK 2"] {
        assert!(menu.contains(want), "no {want}:\n{menu}");
    }
    c64.run();
    press(&mut c64, b"\x11\r");
    let shown = expect(&mut c64, "READY.");
    assert!(
        shown.contains("TOTAL 210") && shown.contains("DRIVE 8"),
        "{shown}"
    );
    assert!(shown.contains("FREE 38"), "{shown}");
    assert!(!shown.contains("ERROR"), "{shown}");
    in_memory(&mut c64, &total);
    // The cartridge is gone: $8000 is RAM.
    c64.poke(0x8000, &[0x5A]);
    assert_eq!(c64.memory(0x8000, 0x8000), [0x5A]);

    // A letter goes to the program it begins; machine code comes back to
    // BASIC.
    let mut c64 = boot("letter", &programs, &[]);
    press(&mut c64, b"A\r");
    expect(&mut c64, "FROM C000");
    expect(&mut c64, "READY.");

    // RUN/STOP leaves for BASIC.
    let mut c64 = boot("stop", &programs, &[]);
    press(&mut c64, &[3]);
    expect(&mut c64, "38911 BASIC BYTES FREE");
}

/// Big programs across banks, up to all of memory from $0400, land whole:
/// under the ROMs, the chips and the cartridge's own place.
#[test]
fn big_programs_are_copied_whole() {
    if !vice::available("x64sc") {
        return;
    }
    // A SYS line, then code, then noise to the end.
    let mut game = basic("10 SYS 2064\n");
    game.resize(2 + 2064 - 0x0801, 0);
    game.extend(&printer(2064, "BIG GAME")[2..]);
    let to_end = filled(printer(0x0800, "ALL OF IT"), 0x1_0000 - 0x0800);
    let programs = vec![
        ("ODD".to_string(), filled(printer(0x2000, "ODD ONE"), 257)),
        ("GAME".to_string(), filled(game, 0xC800)),
        ("PAGE".to_string(), filled(printer(0x2000, "A PAGE"), 256)),
        ("ENTIRE".to_string(), to_end),
        ("LOW".to_string(), filled(printer(0x0900, "LOW ONE"), 255)),
    ];
    for (i, text) in ["ODD ONE", "BIG GAME", "A PAGE", "ALL OF IT", "LOW ONE"]
        .into_iter()
        .enumerate()
    {
        let mut c64 = boot("big", &programs, &[]);
        let mut keys = vec![0x11; i];
        keys.push(b'\r');
        press(&mut c64, &keys);
        expect(&mut c64, text);
        expect(&mut c64, "READY.");
        in_memory(&mut c64, &programs[i].1);
        if i == 0 || i == 2 {
            let end = 0x2000 + programs[i].1.len() as u16 - 2;
            c64.cmd("bank ram");
            let after = c64.memory(end, end + 7);
            assert!(after != filled(vec![0, 0], 8)[2..], "one too many");
        }
    }
}

/// A long list scrolls and pages, and says when there's more of it.
#[test]
fn a_long_list_scrolls() {
    if !vice::available("x64sc") {
        return;
    }
    let programs: Programs = (1..=255)
        .map(|i| {
            (
                format!("NUMBER {i}"),
                basic(&format!("10 PRINT\"I AM{i}!\"\n")),
            )
        })
        .collect();
    let mut c64 = boot("long", &programs, &[]);
    let more = |s: &str| s.matches("MORE").count();
    let s = c64.screen();
    assert!(s.contains("NUMBER 20 ") && !s.contains("NUMBER 21"), "{s}");
    assert_eq!(more(&s), 1, "{s}");
    c64.run();
    // Two pages on, then three up: number 38.
    press(&mut c64, &[0x1D, 0x1D, 0x91, 0x91, 0x91]);
    let s = expect(&mut c64, "NUMBER 41");
    assert_eq!(more(&s), 2, "{s}");
    press(&mut c64, b"\r");
    expect(&mut c64, "I AM38!");

    let mut c64 = boot("end", &programs, &[]);
    press(&mut c64, &[0x1D; 9]);
    expect(&mut c64, "NUMBER 181");
    press(&mut c64, &[0x1D; 9]);
    let s = expect(&mut c64, "NUMBER 255");
    assert_eq!(more(&s), 1, "{s}");
    press(&mut c64, &[0x11, 0x11, b'\r']);
    expect(&mut c64, "I AM255!");
}

/// The joystick in port 2, moved through VICE's binary monitor.
#[test]
fn the_joystick_picks_and_fire_starts() {
    if !vice::available("x64sc") {
        return;
    }
    let programs: Programs = ["ONE", "TWO", "THREE"]
        .into_iter()
        .map(|n| (n.to_string(), basic(&format!("10 PRINT\"THIS IS {n}\"\n"))))
        .collect();
    let port = vice::free_port();
    // Device 37 is VICE's simulated joystick, moved from the monitor.
    let args = [
        "-binarymonitor".to_string(),
        "-binarymonitoraddress".to_string(),
        format!("ip4://127.0.0.1:{port}"),
        "-controlport2device".to_string(),
        "37".to_string(),
    ];
    let mut c64 = boot("joy", &programs, &args);
    let mut joy = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    // Joyport set ($A2): port 2 counts as 1, and a line pushed reads 0.
    // Then exit ($AA), so the machine carries on. Held this long, at warp
    // speed, a direction repeats to the end of the list.
    let mut push = |lines: u8| {
        let mut p = vec![2, 2, 4, 0, 0, 0, 1, 0, 0, 0, 0xA2, 1, 0, !lines, 0];
        p.extend([2, 2, 0, 0, 0, 0, 2, 0, 0, 0, 0xAA]);
        joy.write_all(&p).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
    };
    push(0);
    c64.run();
    let picked = |c64: &mut vice::Vice| {
        let at = c64.memory(0x03, 0x03)[0];
        c64.run();
        at
    };
    assert_eq!(picked(&mut c64), 0);
    push(2);
    push(0);
    assert_eq!(picked(&mut c64), 2);
    push(1);
    push(0);
    assert_eq!(picked(&mut c64), 0);
    push(8);
    push(0);
    push(16);
    push(0);
    expect(&mut c64, "THIS IS THREE");
}

#[test]
fn cartconv_reads_it() {
    let dir = dir("cartconv");
    let crt = dir.join("c.crt");
    let programs = vec![("A".to_string(), filled(vec![0, 0x20], 20_000))];
    std::fs::write(&crt, make("MY CART", &programs).unwrap().crt).unwrap();
    let Ok(o) = Command::new("cartconv").arg("-f").arg(&crt).output() else {
        eprintln!("skipping: cartconv (VICE) not found on PATH");
        return;
    };
    let text = String::from_utf8_lossy(&o.stdout).to_lowercase();
    assert!(
        text.contains("my cart") && text.contains("easyflash"),
        "{text}"
    );
    assert!(text.contains("exrom: 1 game: 0"), "{text}");
    assert_eq!(text.matches("$2000").count(), 6, "{text}");
}

#[test]
fn the_menu_is_what_its_source_assembles_to() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/easyflash");
    let out = dir("asm").join("menu.bin");
    let Ok(o) = Command::new("64tass")
        .args(["-b", "-q", "-o"])
        .arg(&out)
        .arg(src.join("menu.asm"))
        .output()
    else {
        eprintln!("skipping: 64tass not found on PATH");
        return;
    };
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(
        std::fs::read(out).unwrap() == std::fs::read(src.join("menu.bin")).unwrap(),
        "assemble src/easyflash/menu.asm again"
    );
}
