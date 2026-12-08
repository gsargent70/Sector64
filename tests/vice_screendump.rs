//! Screen dumps as PETSCII (VIEW-12), against a C64 in VICE: a short
//! routine prints Sector64's PETSCII for a dump with CHROUT, and the
//! screen and colour RAM must then hold the dump's screen codes and
//! colours, cell for cell (all but the last, which printing would scroll).
//! Both character sets are tried. Skipped (not failed) when `x64sc` isn't
//! on `PATH`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use sector64::screendump::{ScreenDump, CELLS};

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

fn poke(mon: &mut TcpStream, at: u16, bytes: &[u8]) {
    for (i, chunk) in bytes.chunks(32).enumerate() {
        let hex: String = chunk.iter().map(|b| format!(" {b:02x}")).collect();
        cmd(mon, &format!("> {:04x}{hex}", at as usize + i * 32));
    }
}

/// Print `petscii` on a C64 and return its screen and colour RAM.
fn printed(petscii: &[u8], port: u16, cfg: &std::path::Path) -> (Vec<u8>, Vec<u8>) {
    let _vice = Vice(
        Command::new("x64sc")
            .args(["-default", "-console", "-sounddev", "dummy", "-warp"])
            .args(["-remotemonitor", "-remotemonitoraddress"])
            .arg(format!("ip4://127.0.0.1:{port}"))
            .args(["-initbreak", "ready"])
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
    // The bytes at $3000, ended by a 0, and at $C000:
    //   LDA #$00 / STA $FB / LDA #$30 / STA $FC
    //   loop: LDY #0 / LDA ($FB),Y / BEQ done / JSR $FFD2
    //         INC $FB / BNE loop / INC $FC / JMP loop
    //   done: JMP done
    let mut data = petscii.to_vec();
    data.push(0);
    poke(&mut mon, 0x3000, &data);
    let code = [
        0xA9, 0x00, 0x85, 0xFB, 0xA9, 0x30, 0x85, 0xFC, // set the pointer
        0xA0, 0x00, 0xB1, 0xFB, 0xF0, 0x0C, 0x20, 0xD2, 0xFF, // C008 loop
        0xE6, 0xFB, 0xD0, 0xF3, 0xE6, 0xFC, 0x4C, 0x08, 0xC0, // next
        0x4C, 0x1A, 0xC0, // C01A done
    ];
    poke(&mut mon, 0xC000, &code);
    let keys = b"SYS49152\r";
    let typed: String = keys.iter().map(|b| format!(" {b:02x}")).collect();
    cmd(&mut mon, &format!("> 0277{typed}"));
    cmd(&mut mon, &format!("> 00c6 {:02x}", keys.len()));
    // Run until the routine reaches its end loop. One `x`, then read until
    // the monitor stops there: a stray prompt from an earlier command can
    // come first, and sending `x` again for it would run the C64 on past
    // the stop, leaving that second stop to be read as the memory dump.
    cmd(&mut mon, "break c01a");
    mon.write_all(b"x\n").unwrap();
    mon.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let mut seen = Vec::new();
    let mut buf = [0u8; 4096];
    while !String::from_utf8_lossy(&seen).contains("(C:$c01a) ") {
        let n = mon.read(&mut buf).expect("the printing didn't finish");
        assert!(n > 0, "VICE closed the monitor");
        seen.extend_from_slice(&buf[..n]);
    }
    mon.set_read_timeout(None).unwrap();
    let p = memory(&mut mon, 0x00FB, 0x00FC);
    assert_eq!(
        usize::from(p[0]) | usize::from(p[1]) << 8,
        0x3000 + petscii.len()
    );
    let screen = memory(&mut mon, 0x0400, 0x07E7);
    let colour = memory(&mut mon, 0xD800, 0xDBE7)
        .iter()
        .map(|b| b & 15)
        .collect();
    (screen, colour)
}

#[test]
fn a_c64_prints_the_dump_as_it_is() {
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
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("vice_screendump");
    let _ = std::fs::remove_dir_all(&dir);
    let cfg = dir.join("cfg");
    std::fs::create_dir_all(&cfg).unwrap();

    // Every screen code, normal and reversed, in every colour, with runs
    // of reverse crossing the ends of rows.
    let mut chars = Vec::with_capacity(CELLS);
    let mut colours = Vec::with_capacity(CELLS);
    let mut seed = 0x1234_5678u32;
    for i in 0..CELLS {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        chars.push(if i < 256 { i as u8 } else { (seed >> 16) as u8 });
        colours.push(((seed >> 8) & 15) as u8);
    }
    let dump = ScreenDump {
        chars,
        colours: Some(colours),
        border: None,
        background: None,
        load_address: None,
    };
    let port = 6600 + (std::process::id() % 500) as u16;
    for (k, lower) in [false, true].into_iter().enumerate() {
        let (screen, colour) = printed(&dump.to_petscii(lower), port + k as u16, &cfg);
        for i in 0..CELLS - 1 {
            assert_eq!(
                (screen[i], colour[i]),
                (dump.chars[i], dump.colours.as_ref().unwrap()[i]),
                "cell {i} (row {}, column {}), lower case {lower}",
                i / 40,
                i % 40
            );
        }
    }
}
