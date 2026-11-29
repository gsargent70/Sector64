//! TAP checks against a real datasette image.
//!
//! The container: the header parse, and that the pulse decode tiles the
//! declared data exactly. The files: the KERNAL-format program on the tape,
//! whose checksums were written when it was mastered (each block recorded
//! twice), so a wrong decode would have to get past both; by hand, VICE
//! loading the same tape gave byte-identical memory, apart from one byte the
//! program changes once it runs. The sample is not
//! committed; point `SECTOR64_SAMPLES` at a directory holding it (or use
//! `~/Downloads/Sector64 Test Files`). Skips cleanly when absent.

use std::path::PathBuf;

use sector64::parse_tap;

fn samples_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("SECTOR64_SAMPLES") {
        let p = PathBuf::from(p);
        return p.is_dir().then_some(p);
    }
    let home = std::env::var("HOME").ok()?;
    let p = PathBuf::from(home).join("Downloads/Sector64 Test Files");
    p.is_dir().then_some(p)
}

#[test]
fn azimuth_tap() {
    let Some(dir) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    let Ok(bytes) = std::fs::read(dir.join("Azimuth 3000 (1984)(Interceptor).tap")) else {
        eprintln!("skipping: Azimuth 3000 .tap not present");
        return;
    };
    let tap = parse_tap(&bytes).unwrap_or_else(|e| panic!("parse_tap: {e}"));
    assert_eq!(tap.version, 1);
    assert_eq!(tap.platform, 0); // C64
    assert_eq!(tap.video, 0); // PAL
    assert_eq!(tap.pulses.len(), 588_144);
    // Every pulse is positive (no v0 overflow markers in this v1 image).
    assert!(tap.pulses.iter().all(|&c| c > 0));
    // ~236 seconds of tape at the PAL clock.
    let secs = tap.duration_secs();
    assert!(
        (230.0..240.0).contains(&secs),
        "duration {secs} s out of range"
    );
    eprintln!(
        "ok: Azimuth 3000 ({} pulses, {secs:.1} s)",
        tap.pulses.len()
    );
}

#[test]
fn the_azimuth_tapes_basic_program_comes_off_it() {
    let Some(path) = samples_dir()
        .map(|d| d.join("Azimuth 3000 (1984)(Interceptor).tap"))
        .filter(|p| p.exists())
    else {
        eprintln!("skipping: Azimuth 3000 TAP sample not found");
        return;
    };
    let bytes = std::fs::read(&path).unwrap();
    let tap = sector64::tap::parse_tap(&bytes).unwrap();
    let found = sector64::tapdecode::tape_files(&tap);
    assert_eq!(found.files.len(), 1);
    let f = &found.files[0];
    assert_eq!(
        (f.name.as_str(), f.kind, f.start, f.end),
        ("AZIMUTH", 1, 0x0801, 0x0C12)
    );
    let prg = f.data.as_ref().unwrap();
    assert_eq!(prg.len(), 2 + 0x0C12 - 0x0801);
    let listing = sector64::detokenize_basic(prg)
        .expect("a BASIC program")
        .text;
    assert!(
        listing.starts_with("9 POKE53280,9:POKE53281,11\n"),
        "{listing}"
    );
    assert!(listing.contains("AZIMUTH ADJUSTMENT CASSETTE"), "{listing}");
    // Most of the tape is test tone, not files.
    assert!(found.other_pulses > 400_000);

    // As a listing (what the GUI, s64ls and s64conv see).
    let archive = sector64::listing::read_archive("tap", &bytes)
        .unwrap()
        .unwrap();
    assert_eq!(archive.label, "TAP tape image");
    let names: Vec<&str> = archive.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["AZIMUTH", "(the rest of the tape)"]);
    assert!(archive.files[1].data.is_err());
}
