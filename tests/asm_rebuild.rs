//! Exported assembler source builds back to the same bytes.
//!
//! `sector64::asm::source` writes a PRG as source; 64tass and ACME (each
//! skipped if it isn't on the PATH) assemble it, and the result must be the
//! PRG byte for byte. The PRGs: every opcode with random operands at awkward
//! load addresses, random bytes, a BASIC line with a SYS, and VICE's BASIC and
//! KERNAL ROMs (when installed) as real code.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use sector64::asm::{source, Assembler};

fn available(asm: Assembler) -> bool {
    let program = match asm {
        Assembler::Tass => "64tass",
        Assembler::Acme => "acme",
    };
    let found = Command::new(program)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok();
    if !found {
        eprintln!("skipping: {program} not found on PATH");
    }
    found
}

struct Rng(u32);

impl Rng {
    fn byte(&mut self) -> u8 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 24) as u8
    }
}

fn prg(load: u16, body: &[u8]) -> Vec<u8> {
    let mut p = load.to_le_bytes().to_vec();
    p.extend(body);
    p
}

/// The PRGs to try, with names.
fn samples() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut rng = Rng(7);
    // Every opcode, three times, with random operands.
    for (i, load) in [0x0002u16, 0x00F0, 0x0801, 0xC000, 0xFD00]
        .into_iter()
        .enumerate()
    {
        let mut body = Vec::new();
        for _ in 0..3 {
            for op in 0..=255u8 {
                body.extend([op, rng.byte(), rng.byte()]);
            }
        }
        let room = 0x10000 - usize::from(load);
        body.truncate(room);
        out.push((format!("opcodes{i}"), prg(load, &body)));
    }
    // Operands that point into the program and just outside it.
    let mut body = Vec::new();
    for i in 0..600u16 {
        let to = 0x1000u16
            .wrapping_add(i.wrapping_mul(7) % 1900)
            .wrapping_sub(50);
        let op = [0x20, 0x4C, 0xAD, 0x8D, 0xBD, 0x6C][usize::from(i % 6)];
        body.extend([op, to as u8, (to >> 8) as u8]);
        body.extend([0xD0, rng.byte()]);
    }
    out.push(("labels".into(), prg(0x1000, &body)));
    for seed in 0..40 {
        let mut rng = Rng(seed);
        let len = 1 + usize::from(rng.byte()) * 16;
        let body: Vec<u8> = (0..len).map(|_| rng.byte()).collect();
        let load = u16::from_le_bytes([rng.byte(), rng.byte()]).min((0x10000 - len) as u16);
        out.push((format!("random{seed}"), prg(load, &body)));
    }
    // Every address with a name, read or called, from code outside them.
    let mut body = Vec::new();
    for addr in (0..=0xFFFFu16).filter(|&a| sector64::names::named(a).is_some()) {
        let op = if addr >= 0xFF00 { 0x20 } else { 0xAD };
        body.extend([op, addr as u8, (addr >> 8) as u8]);
    }
    out.push(("names".into(), prg(0x1000, &body)));
    // 10 SYS2061 and some code.
    let mut basic = vec![0x0B, 0x08, 0x0A, 0x00, 0x9E];
    basic.extend(b"2061\0\0\0");
    basic.extend([
        0xA9, 0x93, 0x20, 0xD2, 0xFF, 0xEE, 0x20, 0xD0, 0x4C, 0x12, 0x08,
    ]);
    out.push(("basic".into(), prg(0x0801, &basic)));
    for (rom, load) in [
        ("basic-901226-01.bin", 0xA000),
        ("kernal-901227-03.bin", 0xE000),
    ] {
        match std::fs::read(Path::new("/usr/share/vice/C64").join(rom)) {
            Ok(bytes) => out.push((rom.into(), prg(load, &bytes))),
            Err(_) => eprintln!("skipping the ROM {rom}: VICE's ROMs not found"),
        }
    }
    out
}

fn rebuilt(asm: Assembler, dir: &Path, name: &str, prg: &[u8]) -> Vec<u8> {
    let src = source(prg, name, asm).unwrap_or_else(|e| panic!("{name}: {e}"));
    let (asm_file, out) = (
        dir.join(format!("{name}.asm")),
        dir.join(format!("{name}.prg")),
    );
    std::fs::write(&asm_file, &src).unwrap();
    let run = match asm {
        Assembler::Tass => Command::new("64tass")
            .args(["-q", "-o"])
            .arg(&out)
            .arg(&asm_file)
            .output(),
        Assembler::Acme => Command::new("acme")
            .args(["-f", "cbm", "-o"])
            .arg(&out)
            .arg(&asm_file)
            .output(),
    }
    .unwrap();
    assert!(
        run.status.success(),
        "{} refused {name}:\n{}{}",
        asm.name(),
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    std::fs::read(&out).unwrap()
}

fn check(asm: Assembler) {
    if !available(asm) {
        return;
    }
    let dir: PathBuf =
        std::env::temp_dir().join(format!("s64-asm-{}-{}", asm.name(), std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let samples = samples();
    assert!(samples.len() > 40);
    std::thread::scope(|s| {
        for part in samples.chunks(samples.len().div_ceil(4)) {
            let dir = &dir;
            s.spawn(move || {
                for (name, prg) in part {
                    let back = rebuilt(asm, dir, name, prg);
                    let first = prg.iter().zip(&back).position(|(a, b)| a != b);
                    assert!(
                        back == *prg,
                        "{} built {name} differently: {} bytes for {}, first difference at {first:?}",
                        asm.name(),
                        back.len(),
                        prg.len()
                    );
                }
            });
        }
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tass_builds_the_same_bytes() {
    check(Assembler::Tass);
}

#[test]
fn acme_builds_the_same_bytes() {
    check(Assembler::Acme);
}
