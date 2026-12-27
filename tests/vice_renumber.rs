//! Renumbering (`sector64::renumber`) against the machines' own `RENUMBER`:
//! a C128 (BASIC 7.0) and a Plus/4 (BASIC 3.5) in VICE load a program from a
//! disk, renumber it, and their memory is compared with ours byte for byte.
//! Skipped (not failed) when `x128` or `xplus4` isn't on `PATH`.

mod vice;

use std::path::PathBuf;

use sector64::renumber::renumber;
use sector64::tokenize::tokenize;
use sector64::{BasicDialect, Disk, FileType};

/// Statements every BASIC has that take line numbers, and things that look
/// like them.
const V2: &str = r#"1 GOSUB 500:GOTO7
7 IF A THEN 1
8 IF A THEN GOTO 7
9 IFATHENGOSUB500:GOTO1
12 ON A GOTO 1, 7 ,500:ON A GOSUB 7,8
20 GO TO 500
21 GO  TO 8
30 RUN 1
40 PRINT "GOTO 1":A=1:POKE 1,1:LIST 1-7
50 REM GOTO 1
60 DATA GOTO 1,1:GOTO 1
70 FOR I=1 TO 500:NEXT:RESTORE
80 GOTO1:GOTO 8 :GOTO   500
500 RETURN
60000 END
"#;

/// What BASIC 3.5 and 7.0 add.
const V35: &str = r#"3 TRAP 60000:RESTORE 60
4 IF A THEN 1:ELSE 7
5 IF A THEN GOTO 1:ELSE GOSUB500
6 DO:LOOP UNTIL A=1:RESUME 8
"#;

/// What only BASIC 7.0 has. (After a `COLLISION` with no line, which
/// switches one off, the C128 leaves the next line number it meets as it
/// was, even on the following program line; we don't, so there's none here.)
const V7: &str = r#"2 COLLISION 1,500:COLLISION 3,7:GOTO 7
13 COLLISION 1 , 7
10 SLEEP 1:BANK 15:SPRITE 1,1,7
11 IF A THEN BEGIN:GOTO 1:BEND:ELSE GOSUB500
"#;

/// Lines in the order of their numbers.
fn sorted(parts: &[&str]) -> String {
    let mut lines: Vec<&str> = parts.iter().flat_map(|p| p.lines()).collect();
    let number = |l: &str| l.split(' ').next().unwrap().parse::<u32>().unwrap();
    lines.sort_by_key(|l| number(l));
    lines.join("\n")
}

/// Have `machine` load `text` (tokenized as `dialect`, where the machine
/// keeps BASIC) and renumber it, and compare.
fn check(machine: vice::Machine, text: &str, dialect: BasicDialect, load: u16, name: &str) {
    if !vice::available(machine.program) {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("vice_renumber_{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cfg")).unwrap();
    let t = tokenize(text, dialect, Some(load)).unwrap();
    assert!(t.warnings.is_empty(), "{:?}", t.warnings);
    let mut d = Disk::format("RENUMBER", "RN");
    d.write_file("P", FileType::Prg, &t.prg).unwrap();
    let image = dir.join("p.d64");
    std::fs::write(&image, d.as_bytes()).unwrap();

    let mut m = vice::Vice::start_machine(
        machine,
        &["-8".as_ref(), image.as_os_str()],
        &dir.join("cfg"),
    );
    m.wait_for("READY.").unwrap();
    m.type_line(b"\x93DLOAD\"P\"");
    m.run();
    let until = |m: &mut vice::Vice, text| {
        m.wait_for(text)
            .unwrap_or_else(|s| panic!("{name}: no {text}:\n{s}"))
    };
    until(&mut m, "LOADING");
    until(&mut m, "READY.");
    let end = load + t.prg.len() as u16 - 3;
    assert_eq!(m.memory(load, end), t.prg[2..], "{name}: as loaded");

    for (start, step) in [(100u16, 5u16), (1, 1), (5000, 1000)] {
        let ours = renumber(&t.prg, dialect, start, step).unwrap();
        assert!(ours.unresolved.is_empty(), "{:?}", ours.unresolved);
        // Always from the program as it was: RENUMBER, then DLOAD again.
        // Clear the screen first, so READY. is this command's.
        let command = format!("RENUMBER {start},{step}");
        m.type_long(&[b"\x93", command.as_bytes()].concat());
        m.run();
        let shown = until(&mut m, "READY.");
        assert!(!shown.contains("ERROR"), "{name}:\n{shown}");
        let end = load + ours.prg.len() as u16 - 3;
        let theirs = m.memory(load, end);
        let wrong = (0..theirs.len()).find(|&i| theirs[i] != ours.prg[i + 2]);
        if let Some(i) = wrong {
            let listed = |p: &[u8]| sector64::detokenize_basic_as(p, dialect).map(|l| l.text);
            let mut mem = load.to_le_bytes().to_vec();
            mem.extend_from_slice(&theirs);
            panic!(
                "{name}: RENUMBER {start},{step} differs at byte {i}\nthe machine's:\n{}\nours:\n{}",
                listed(&mem).unwrap_or_default(),
                listed(&ours.prg).unwrap_or_default()
            );
        }
        m.type_line(b"\x93DLOAD\"P\"");
        m.run();
        until(&mut m, "LOADING");
        until(&mut m, "READY.");
    }
}

#[test]
fn a_c128_renumbers_a_basic_7_program_the_same_way() {
    let text = sorted(&[V2, V35, V7]);
    check(vice::C128, &text, BasicDialect::V7, 0x1C01, "c128");
}

#[test]
fn a_c128_renumbers_a_basic_v2_program_the_same_way() {
    check(vice::C128, V2, BasicDialect::V2, 0x1C01, "c128_v2");
}

#[test]
fn a_plus_4_renumbers_a_basic_3_5_program_the_same_way() {
    // Where a space follows a line number that gets longer, the Plus/4
    // writes the new one over it and the digit before ("7 ," becomes
    // "1 25,"; BASIC reads that as 125). The C128 doesn't, and nor do we.
    let text = sorted(&[V2, V35])
        .replace(" 7 ,", " 7,")
        .replace("GOTO 8 :", "GOTO 8:");
    check(vice::PLUS4, &text, BasicDialect::V35, 0x1001, "plus4");
}
