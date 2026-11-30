//! CRT cartridge images against VICE's `cartconv`.
//!
//! For each of a range of cartridge types, `cartconv` builds a CRT from
//! random bytes. Sector64's reading of it must agree with `cartconv -f`
//! (hardware ID, EXROM and GAME, name, and every CHIP packet's type, bank,
//! load address and size), and the chips' bytes, in order, must be what
//! `cartconv` gives back when it turns the CRT into a plain binary (which
//! is the binary it started from). Skipped without `cartconv`.

use std::path::PathBuf;
use std::process::Command;

use sector64::crt::parse_crt;

fn cartconv(args: &[&str]) -> Option<String> {
    let o = Command::new("cartconv").args(args).output().ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// The `(type, bank, start, size)` rows and header fields `cartconv -f`
/// prints.
struct Info {
    hardware: u16,
    exrom: u8,
    game: u8,
    name: String,
    chips: Vec<(String, u16, u16, usize)>,
}

fn info(text: &str) -> Info {
    let field = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .unwrap_or_else(|| panic!("no {key} in {text}"))
            .trim()
            .to_string()
    };
    let hardware = field("Hardware ID:")
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let mode = field("Mode:");
    let num = |k: &str| -> u8 {
        let rest = &mode[mode.find(k).unwrap() + k.len()..];
        rest.split_whitespace().next().unwrap().parse().unwrap()
    };
    let hex = |s: &str| u32::from_str_radix(s.trim_start_matches(['$', '#']), 16).unwrap();
    let chips = text
        .lines()
        .filter(|l| l.contains(" CHIP "))
        .map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            // offset CHIP type #bank $start $size $chunklen
            (
                w[2].to_string(),
                w[3].trim_start_matches('#').parse().unwrap(),
                hex(w[4]) as u16,
                hex(w[5]) as usize,
            )
        })
        .collect();
    Info {
        hardware,
        exrom: num("exrom:"),
        game: num("game:"),
        name: field("Name:"),
        chips,
    }
}

#[test]
fn crt_images_read_as_cartconv_reads_them() {
    // (cartconv exits non-zero even for --version, so only check it runs.)
    if Command::new("cartconv").arg("--version").output().is_err() {
        eprintln!("skipping: cartconv (VICE) not found");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cartconv_crt");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        ("normal", 4),
        ("normal", 8),
        ("normal", 16),
        ("ulti", 8),
        ("ulti", 16),
        ("ocean", 128),
        ("ocean", 512),
        ("easy", 1024),
        ("md", 64),
        ("md16", 64),
        ("simon", 16),
        ("fc3", 64),
        ("ar5", 32),
        ("epyx", 8),
        ("din", 128),
        ("zaxxon", 20),
        ("gs", 512),
        ("rr", 64),
    ];
    let mut x = 0x2545_F491u32;
    let mut checked = 0;
    for (ty, kib) in cases {
        let bin: Vec<u8> = (0..kib * 1024)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            })
            .collect();
        let (input, crt_path, back) = (
            dir.join(format!("{ty}{kib}.bin")),
            dir.join(format!("{ty}{kib}.crt")),
            dir.join(format!("{ty}{kib}_back.bin")),
        );
        std::fs::write(&input, &bin).unwrap();
        let s = |p: &PathBuf| p.to_str().unwrap().to_string();
        let name = format!("TEST {ty}");
        if cartconv(&[
            "-q",
            "-t",
            ty,
            "-n",
            &name,
            "-i",
            &s(&input),
            "-o",
            &s(&crt_path),
        ])
        .is_none()
        {
            eprintln!("cartconv couldn't build {ty} {kib}K; skipped");
            continue;
        }
        let theirs = info(&cartconv(&["-f", &s(&crt_path)]).unwrap());
        let crt = parse_crt(&std::fs::read(&crt_path).unwrap()).unwrap();
        let what = format!("{ty} {kib}K");
        assert_eq!(crt.machine, "C64", "{what}");
        assert_eq!(crt.hardware, theirs.hardware, "{what}");
        assert_ne!(crt.hardware_name(), "unknown", "{what}");
        assert_eq!((crt.exrom, crt.game), (theirs.exrom, theirs.game), "{what}");
        assert_eq!(crt.name, theirs.name, "{what}");
        assert!(crt.notes.is_empty(), "{what}: {:?}", crt.notes);
        let ours: Vec<(String, u16, u16, usize)> = crt
            .chips
            .iter()
            .map(|c| (c.kind_name().to_uppercase(), c.bank, c.load, c.data.len()))
            .collect();
        assert_eq!(ours, theirs.chips, "{what}");

        // The chips' bytes are the binary, as cartconv turns it back.
        cartconv(&["-q", "-i", &s(&crt_path), "-o", &s(&back)]).expect("crt to bin");
        let back = std::fs::read(&back).unwrap();
        let joined: Vec<u8> = crt.chips.iter().flat_map(|c| c.data.clone()).collect();
        assert!(
            joined == back,
            "{what}: chip bytes differ from cartconv's binary"
        );
        assert!(
            back == bin,
            "{what}: cartconv's round trip changed the bytes"
        );
        checked += 1;
    }
    assert!(checked >= 15, "only {checked} cartridge types checked");
    eprintln!("checked {checked} cartridge types against cartconv");
}
