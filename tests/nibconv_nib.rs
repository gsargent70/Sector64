//! NIB and NBZ images against nibtools' **`nibconv`**, an independent
//! implementation: it makes a NIB and an NBZ of a D64 and of the sample
//! G64s, and Sector64 must read from them what it reads from the original,
//! and what `nibconv` reads back from its own NIB. `nibconv`'s help doesn't
//! list those as outputs, but it writes them. Skipped without `nibconv`
//! (the G64 part also without the samples).

use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::{Disk, FileType};

fn nibconv(from: &Path, to: &Path) -> bool {
    let _ = std::fs::remove_file(to);
    // It reports success and failure alike with 0: the file says which.
    Command::new("nibconv").arg(from).arg(to).output().is_ok() && to.exists()
}

fn workdir(name: &str) -> Option<PathBuf> {
    if Command::new("nibconv").output().is_err() {
        eprintln!("skipping: nibconv not on PATH");
        return None;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Some(dir)
}

fn load(path: &Path) -> Disk {
    Disk::load(std::fs::read(path).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn a_d64_comes_back_from_nibconvs_nib_and_nbz() {
    let Some(dir) = workdir("nibconv_d64") else {
        return;
    };
    let mut disk = Disk::format("NIB TEST", "NT");
    // Every byte value, runs, and nearly the whole disk.
    let mut x = 1u32;
    for n in 0..8 {
        let data: Vec<u8> = (0..20_000u32)
            .map(|i| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                match n % 3 {
                    0 => (x >> 24) as u8,
                    1 => (i / 300) as u8,
                    _ => 0xFF,
                }
            })
            .collect();
        disk.write_file(&format!("FILE {n}"), FileType::Prg, &data)
            .unwrap();
    }
    let d64 = dir.join("disk.d64");
    std::fs::write(&d64, disk.as_bytes()).unwrap();
    for ext in ["nib", "nbz"] {
        let made = dir.join(format!("disk.{ext}"));
        assert!(nibconv(&d64, &made), "nibconv made no {ext}");
        let read = load(&made);
        assert!(read.error_table().is_none(), "{ext}: every sector reads");
        assert!(read.as_bytes() == disk.as_bytes(), "{ext}");
        assert_eq!(read.raw_format(), Some("NIB"));
        assert!(read.g64_extras().unwrap().is_empty(), "{ext}");
    }
}

/// A disk with read errors: `nibconv` writes the bad sectors as a D64's
/// error table gives them.
#[test]
fn read_errors_come_through_a_nib() {
    let Some(dir) = workdir("nibconv_errors") else {
        return;
    };
    let mut bytes = Disk::format("ERRORS", "ER").as_bytes().to_vec();
    let mut table = vec![1u8; 683];
    // Track 1 sector 5: a bad data checksum (23). Track 3 sector 7: no data
    // block (22).
    table[5] = 5;
    table[2 * 21 + 7] = 4;
    bytes.extend(&table);
    let d64 = dir.join("errors.d64");
    std::fs::write(&d64, &bytes).unwrap();
    let nib = dir.join("errors.nib");
    assert!(nibconv(&d64, &nib));
    let read = load(&nib);
    let got = read.error_table().expect("it has errors");
    let bad: Vec<usize> = (0..683).filter(|&i| got[i] != 1).collect();
    assert_eq!(bad, [5, 2 * 21 + 7]);
}

#[test]
fn sample_g64s_read_the_same_as_their_nibs() {
    let Some(dir) = workdir("nibconv_g64") else {
        return;
    };
    let samples = std::env::var("SECTOR64_SAMPLES").map_or_else(
        |_| {
            PathBuf::from(std::env::var("HOME").unwrap_or_default())
                .join("Downloads/Sector64 Test Files")
        },
        PathBuf::from,
    );
    let Ok(entries) = std::fs::read_dir(&samples) else {
        eprintln!("skipping: no samples directory");
        return;
    };
    for g64 in entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("g64")))
    {
        let original = load(&g64);
        for ext in ["nib", "nbz"] {
            let made = dir.join(format!("sample.{ext}"));
            assert!(nibconv(&g64, &made), "{}", g64.display());
            let read = load(&made);
            let name = format!("{} as {ext}", g64.display());
            assert_eq!(read.error_table(), original.error_table(), "{name}");
            assert!(read.as_bytes() == original.as_bytes(), "{name}");
            assert_eq!(read.g64_extras(), original.g64_extras(), "{name}");
        }
    }
}
