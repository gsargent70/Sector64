//! Mended REL files (DISK-07) on a 1541's own DOS, in VICE's `x64sc` with
//! true drive emulation: a BASIC program positions to records by number,
//! which the drive finds through the side sectors, and prints what it reads.
//! One file had its side sectors wiped and written again; the other had its
//! chain broken and linked again from its side sectors. Skipped without
//! `x64sc`.

mod vice;

use std::path::PathBuf;

use sector64::tokenize::tokenize;
use sector64::{BasicDialect, Disk, FileType};

const READER: &str = r#"10 OPEN15,8,15:OPEN2,8,2,"A"
20 FORI=1TO6:READR:GOSUB100:NEXT
30 CLOSE2:OPEN2,8,2,"B"
40 RESTORE:FORI=1TO6:READR:GOSUB100:NEXT
50 CLOSE2:INPUT#15,E,E$:PRINT"DONE";E:CLOSE15:END
100 H=INT(R/256):PRINT#15,"P"CHR$(98)CHR$(R-H*256)CHR$(H)CHR$(1)
110 A$="":FORJ=1TO6:GET#2,C$:A$=A$+C$:NEXT:PRINTA$:RETURN
200 DATA1,2,250,306,399,400
"#;

/// 400 records of 100 bytes, each starting with its letter and number: two
/// side sectors' worth.
fn records(letter: char) -> Vec<u8> {
    (1..=400)
        .flat_map(|n| {
            let mut r = format!("{letter}{n:05}").into_bytes();
            r.resize(100, b'.');
            r
        })
        .collect()
}

#[test]
fn a_1541_finds_records_in_mended_rel_files() {
    if !vice::available("x64sc") {
        eprintln!("skipping: x64sc not found");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("vice_rel_repair");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cfg")).unwrap();

    let mut d = Disk::format("REL REPAIR", "RR");
    let t = tokenize(READER, BasicDialect::V2, None).unwrap();
    assert!(t.warnings.is_empty(), "{:?}", t.warnings);
    d.write_file("T", FileType::Prg, &t.prg).unwrap();
    d.write_rel("A", 100, &records('A')).unwrap();
    d.write_rel("B", 100, &records('B')).unwrap();

    // A: both side sectors wiped.
    let a = d.find_entry("A").unwrap().unwrap();
    for (t, s) in d.file_block_chain(a.side_track, a.side_sector).unwrap() {
        d.block_mut(t, s).unwrap().fill(0);
    }
    // B: its chain broken a third of the way along.
    let b = d.find_entry("B").unwrap().unwrap();
    let chain = d.file_block_chain(b.first_track, b.first_sector).unwrap();
    let (t, s) = chain[chain.len() / 3];
    d.block_mut(t, s).unwrap()[..2].copy_from_slice(&[77, 0]);

    let plan = d.repair_plan();
    let fixes: Vec<String> = plan.choices.iter().map(|c| c.fix.to_string()).collect();
    assert!(
        fixes[0].starts_with("\"A\": write its side sectors again")
            && fixes[1].starts_with("\"B\": link 105 blocks back in"),
        "{fixes:?}"
    );
    d.repair(&plan).unwrap();
    assert!(d.repair_plan().choices.is_empty());
    let image = dir.join("rel.d64");
    std::fs::write(&image, d.as_bytes()).unwrap();

    let mut m = vice::Vice::start(
        &[
            "-drive8truedrive".as_ref(),
            "-8".as_ref(),
            image.as_os_str(),
        ],
        &dir.join("cfg"),
    );
    m.wait_for("READY.").unwrap();
    m.type_long(b"\x93LOAD\"T\",8");
    m.run();
    m.wait_for("READY.")
        .unwrap_or_else(|s| panic!("never loaded:\n{s}"));
    m.type_line(b"\x93RUN");
    m.run();
    let shown = m
        .wait_for("DONE")
        .unwrap_or_else(|s| panic!("never finished:\n{s}"));
    let read: Vec<&str> = shown
        .lines()
        .map(str::trim)
        .filter(|l| l.len() == 6 && (l.starts_with('A') || l.starts_with('B')))
        .collect();
    let want: Vec<String> = ["A", "B"]
        .iter()
        .flat_map(|f| [1, 2, 250, 306, 399, 400].map(|n| format!("{f}{n:05}")))
        .collect();
    assert_eq!(read, want, "\n{shown}");
    assert!(shown.contains("DONE 0"), "the drive's status:\n{shown}");
}
