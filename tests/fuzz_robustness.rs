//! Robustness fuzzing: no parser may panic on arbitrary or corrupted input.
//!
//! This is a dependency-free, deterministic fuzzer that runs as part of
//! `cargo test`. It throws random byte buffers — including ones at the exact
//! sizes that pass image detection, and valid disks with random bytes flipped —
//! at every parser and reader, and asserts none of them panic (a panic aborts
//! the closure, which the test catches and reports with the failing seed).
//!
//! For coverage-guided fuzzing with libFuzzer, see `fuzz/` (needs nightly).

use std::panic;

use sector64::{parse_arc, parse_lbr, parse_lnx, parse_t64, parse_zipcode, Disk, FileType};

/// Tiny deterministic PRNG (SplitMix64-ish) so failures are reproducible.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn fill(&mut self, buf: &mut [u8]) {
        for b in buf {
            *b = self.next() as u8;
        }
    }
    fn range(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Image sizes that pass `Disk::load`'s detection (so the content, not the
/// length, is what gets fuzzed).
const VALID_SIZES: [usize; 10] = [
    174848, 175531, 196608, 197376, 349696, 351062, 819200, 822400, 533248, 535331,
];

/// Run every read path on an image. Results are discarded; the point is that
/// nothing panics.
fn exercise(bytes: Vec<u8>) {
    let Ok(disk) = Disk::load(bytes) else {
        return;
    };
    let _ = disk.header();
    let _ = disk.blocks_free();
    let _ = disk.validate();
    let _ = disk.block_map();
    if let Ok(dir) = disk.directory() {
        for entry in dir.iter().take(48) {
            let _ = disk.read_entry(entry);
            let _ = disk.read_whole(entry);
            let _ = disk.file_block_chain(entry.first_track, entry.first_sector);
            let _ = disk.side_sector_chain(entry);
            let _ = disk.read_rel(entry);
        }
    }
}

/// A valid disk of one of the three families, with some files written.
fn base_disk(rng: &mut Rng) -> Vec<u8> {
    let mut disk = match rng.range(12) {
        0..=3 => Disk::format("fuzz", "fz"),
        4..=6 => Disk::format_d71("fuzz", "fz"),
        7..=9 => Disk::format_d81("fuzz", "fz"),
        10 => Disk::format_d80("fuzz", "fz"),
        _ => Disk::format_d82("fuzz", "fz"),
    };
    for _ in 0..rng.range(4) {
        let len = rng.range(2000);
        let mut data = vec![0u8; len];
        rng.fill(&mut data);
        let ty = [FileType::Prg, FileType::Seq, FileType::Usr][rng.range(3)];
        let name = format!("f{}", rng.next() % 1000);
        let _ = disk.write_file(&name, ty, &data);
    }
    // Now and then behind an X64 file's header.
    if rng.range(6) == 0 {
        let mut x64 = vec![0x43, 0x15, 0x41, 0x64, 1, 2];
        x64.resize(64, 0);
        x64.extend_from_slice(disk.as_bytes());
        return x64;
    }
    disk.as_bytes().to_vec()
}

#[test]
fn no_panics_on_arbitrary_input() {
    // Silence the panic hook so a (hypothetical) failure doesn't flood output;
    // catch_unwind still reports it.
    let prev = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));

    let result = panic::catch_unwind(|| {
        let mut rng = Rng(0xD64_F0FF_1234_5678);
        for _ in 0..1500 {
            // 1. A valid-size image full of random bytes.
            let size = VALID_SIZES[rng.range(VALID_SIZES.len())];
            let mut img = vec![0u8; size];
            rng.fill(&mut img);
            exercise(img);

            // 2. A real disk with a handful of random bytes corrupted.
            let mut disk = base_disk(&mut rng);
            for _ in 0..rng.range(96) {
                let i = rng.range(disk.len());
                disk[i] = rng.next() as u8;
            }
            exercise(disk);

            // 3. Random buffers of arbitrary (usually wrong) length.
            let n = rng.range(4096);
            let mut buf = vec![0u8; n];
            rng.fill(&mut buf);
            let _ = Disk::load(buf.clone());
            let _ = parse_t64(&buf);
            let _ = parse_lnx(&buf);
            let _ = parse_lbr(&buf);
            let _ = sector64::parse_p00(&buf);
            let _ = sector64::parse_cvt(&buf);
            let _ = sector64::dat::Dat::parse(&buf);
            // ...and as text that starts like each kind of DAT.
            for start in ["<datafile><rom crc=\"", "game ( rom ( crc "] {
                let text = String::from_utf8_lossy(&buf);
                let _ = sector64::dat::Dat::parse(format!("{start}{text}").as_bytes());
            }
            // ...and as a tape's pulses, through the KERNAL-format reader.
            let mut tap = b"C64-TAPE-RAW\x01\0\0\0".to_vec();
            tap.extend((buf.len() as u32).to_le_bytes());
            tap.extend_from_slice(&buf);
            if let Ok(t) = sector64::tap::parse_tap(&tap) {
                let _ = sector64::tapdecode::tape_files(&t);
            }
            let _ = sector64::inflate::inflate(&buf, 1 << 20);
            let _ = sector64::zip::parse_zip(&buf);
            // ...and behind a ZIP end record pointing at them, so the
            // directory walk gets going.
            let mut zip = buf.clone();
            zip.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
            zip.extend((buf.len() as u32).to_le_bytes());
            zip.extend([0, 0, 0, 0, 0, 0]);
            let _ = sector64::zip::parse_zip(&zip);
            let _ = sector64::listing::zip_inner(&zip);
            // ...and behind a SID magic and version, so the header parser
            // gets past its first checks.
            for (magic, version) in [(b"PSID", 1u8), (b"RSID", 2), (b"PSID", 3), (b"PSID", 4)] {
                let mut sid = magic.to_vec();
                sid.extend([0, version]);
                sid.extend_from_slice(&buf);
                if let Ok(info) = sector64::sid::parse_sid(&sid) {
                    let _ = sector64::sid::describe(&info);
                }
            }
            let _ = sector64::detokenize_basic(&buf);
            // ...and the same bytes behind a C64 BASIC load address.
            let mut prg = vec![0x01, 0x08];
            prg.extend_from_slice(&buf);
            let _ = sector64::detokenize_basic(&prg);
            for (dialect, _) in sector64::BasicDialect::ALL {
                let _ = sector64::detokenize_basic_as(&prg, dialect);
            }
            for kind in [sector64::GfxKind::Sprites, sector64::GfxKind::Chars] {
                let load = (buf.len() >= 2).then(|| u16::from_le_bytes([buf[0], buf[1]]));
                for start in [0, sector64::gfx::first_cell(load, kind), buf.len() + 3] {
                    let s = sector64::gfx::render(
                        &buf,
                        kind,
                        buf.len().is_multiple_of(2),
                        start,
                        7,
                        500,
                    );
                    assert_eq!(s.pixels.len(), s.width * s.height);
                }
            }
            // Disassembly from wherever the code seems to start, and of every
            // byte (each one lands in exactly one line).
            let _ = sector64::sys_address(&prg);
            for p in [&buf, &prg] {
                if let Some(s) = sector64::disasm::code_start(p) {
                    let _ = sector64::disasm::disassemble(&p[s.offset..], s.addr, 1000);
                }
            }
            // As source (the two assemblers differ only in a word), from a
            // slice: whole files make this test twice as slow.
            for asm in sector64::asm::Assembler::ALL {
                let _ = sector64::asm::source(&prg[..prg.len().min(600)], "FUZZ", asm);
            }
            let lines = sector64::disasm::disassemble(&buf, 0xFFF0, usize::MAX);
            let _ = sector64::disasm::with_labels(lines.clone());
            assert_eq!(
                lines.iter().map(|l| l.bytes.len()).sum::<usize>(),
                buf.len()
            );
            // Pictures, detected and forced, behind each format's address.
            for f in sector64::PicFormat::ALL {
                let mut pic = f.load_address().to_le_bytes().to_vec();
                pic.extend_from_slice(&buf);
                for p in [&buf, &pic] {
                    let _ = sector64::picture::decode(p);
                    if let Some(d) = sector64::picture::decode_as(p, f) {
                        assert_eq!(d.pixels.len(), 320 * 200);
                        assert!(d.pixels.iter().all(|&c| c < 16));
                    }
                }
            }
            let _ = sector64::parse_tap(&buf);
            let _ = sector64::parse_wr3(&buf);
            let _ = parse_zipcode([&buf, &buf, &buf, &buf]);
            // Exercise the G64 GCR decoder with a valid magic so the decode
            // path runs on fuzzed track tables and bitstreams.
            let mut g64 = b"GCR-1541".to_vec();
            g64.extend_from_slice(&buf);
            let _ = Disk::load(g64.clone());
            let _ = sector64::g64_to_d64(&g64);
            // The same for a NIB, plain and packed.
            let mut nib = b"MNIB-1541-RAW\x03\x00\x01\x02\x03\x03\x03".to_vec();
            nib.resize(0x100, 0);
            nib.extend(
                buf.iter()
                    .cycle()
                    .take(if buf.is_empty() { 0 } else { 0x4000 }),
            );
            let _ = Disk::load(nib);
            let mut nbz = b"\x60MNIB-1541-RAW".to_vec();
            nbz.extend_from_slice(&buf);
            let _ = Disk::load(nbz);
            if let Ok(entries) = parse_arc(&buf) {
                for e in entries {
                    let _ = e.decode();
                }
            }
            let _ = sector64::parse_sda(&buf);
            if let Ok(entries) = sector64::parse_lha(&buf) {
                for e in entries {
                    let _ = e.decode();
                }
            }
        }
    });

    panic::set_hook(prev);
    assert!(result.is_ok(), "a parser panicked on fuzzed input");
}
