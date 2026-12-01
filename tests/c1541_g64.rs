//! G64 read errors against VICE's `c1541`: it reads a G64's blocks one at a
//! time (`-bread`) through its own GCR decoder. Every block it reads, the
//! decoded D64 has the same bytes, and its error table says read; every
//! block it can't, the table holds an error. Uses the G64s in the samples
//! directory (`$SECTOR64_SAMPLES`, default `~/Downloads/Sector64 Test
//! Files`). Skipped without `c1541` or the samples.

use std::path::PathBuf;
use std::process::Command;

use sector64::health::{read_error, Level};
use sector64::Disk;

fn c1541_available() -> bool {
    Command::new("c1541")
        .arg("-help")
        .output()
        .map(|o| o.status.success() || !o.stdout.is_empty() || !o.stderr.is_empty())
        .unwrap_or(false)
}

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
fn g64_read_errors_match_c1541() {
    if !c1541_available() {
        eprintln!("skipping: c1541 not on PATH");
        return;
    }
    let Some(samples) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    let mut g64s: Vec<PathBuf> = std::fs::read_dir(&samples)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("g64")))
        .collect();
    g64s.sort();
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("c1541_g64");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("block.bin");
    for g64 in &g64s {
        let disk = Disk::load(std::fs::read(g64).unwrap()).unwrap();
        let table = disk.error_table();
        let mut bad = 0;
        let mut i = 0;
        for t in 1..=35u8 {
            for s in 0..disk.geometry().sector_count(t).unwrap() as u8 {
                let code = table.map_or(1, |e| e[i]);
                i += 1;
                let _ = std::fs::remove_file(&out);
                let r = Command::new("c1541")
                    .arg(g64)
                    .args([
                        "-bread",
                        out.to_str().unwrap(),
                        &t.to_string(),
                        &s.to_string(),
                    ])
                    .output()
                    .unwrap();
                let text = String::from_utf8_lossy(&r.stdout) + String::from_utf8_lossy(&r.stderr);
                let theirs_ok = !text.contains("cannot read") && out.is_file();
                assert_eq!(
                    read_error(code).is_none(),
                    theirs_ok,
                    "{}: {t}/{s}: ours {code:#04x}, c1541: {text}",
                    g64.display()
                );
                if theirs_ok {
                    // Including a sector a track holds twice (track 13 of
                    // the Epyx sample): the first copy is the one read.
                    assert_eq!(
                        disk.block(t, s).unwrap(),
                        &std::fs::read(&out).unwrap()[..],
                        "{}: {t}/{s}",
                        g64.display()
                    );
                } else {
                    bad += 1;
                }
            }
        }
        let report = disk.health();
        assert_eq!(report.worst() == Level::Warning, bad > 0);
        eprintln!("{}: {bad} unreadable\n{}", g64.display(), report.to_text());
    }
    eprintln!("checked {} G64(s) against c1541", g64s.len());
}

/// The Epyx sample's protection, as the health report sees it (DISK-12):
/// track 13 holds sector 3 twice, and track 36 is written but holds no
/// sector a drive reads. (`c1541` reads neither: it takes the first copy,
/// and stops at track 35.)
#[test]
fn the_epyx_g64_holds_a_sector_twice_and_writes_track_36() {
    let Some(img) = samples_dir()
        .map(|d| d.join("9 to 5 Typing (1984)(Epyx).g64"))
        .and_then(|p| std::fs::read(p).ok())
    else {
        eprintln!("skipping: the Epyx G64 isn't in the samples");
        return;
    };
    let d = sector64::Disk::load(img).unwrap();
    let x = d.g64_extras().unwrap();
    assert_eq!(x.duplicates, [(13, 3, 2)]);
    assert_eq!(x.extra_tracks, [(36, 0)]);
    assert!(x.half_tracks.is_empty());
}
