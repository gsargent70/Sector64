//! `s64basic`, run as the real binary, and back through `s64extract --list`.

use std::process::Command;

use sector64::{detokenize_basic, Disk, FileType};

#[test]
fn text_to_prg_and_back() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cli_basic");
    std::fs::create_dir_all(&dir).unwrap();
    let (txt, prg) = (dir.join("p.txt"), dir.join("p.prg"));
    let _ = std::fs::remove_file(&prg);
    let run = |args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_s64basic"))
            .args(args)
            .arg(&txt)
            .arg(&prg)
            .output()
            .unwrap();
        (
            o.status.code(),
            String::from_utf8(o.stdout).unwrap(),
            String::from_utf8(o.stderr).unwrap(),
        )
    };
    let text = "10 PRINT \"{CLR}HI\"\n20 GOTO 10\n";
    std::fs::write(&txt, text).unwrap();
    let (code, out, err) = run(&[]);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert!(
        out.ends_with("(2 lines, 25 bytes, BASIC V2, loads at $0801)\n"),
        "{out}"
    );
    let bytes = std::fs::read(&prg).unwrap();
    assert_eq!(detokenize_basic(&bytes).unwrap().text, text);

    // Onto a disk, listed by the other tool.
    let mut disk = Disk::format("B", "B1");
    disk.write_file("P", FileType::Prg, &bytes).unwrap();
    let img = dir.join("p.d64");
    std::fs::write(&img, disk.as_bytes()).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_s64extract"))
        .args(["--list", img.to_str().unwrap(), "P"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(o.stdout).unwrap(), text);

    let (code, out, _) = run(&["--dialect=7.0"]);
    assert_eq!(code, Some(0));
    assert!(out.contains("BASIC 7.0, loads at $1C01"), "{out}");
    let (_, out, _) = run(&["--load=$1001"]);
    assert!(out.contains("loads at $1001"), "{out}");
    for bad in ["--dialect=c65", "--load=xyz", "--lod=1"] {
        assert_eq!(run(&[bad]).0, Some(2), "{bad}");
    }

    // Every problem is listed, and the output is left alone.
    let before = std::fs::read(&prg).unwrap();
    std::fs::write(&txt, "10 PRINT\nOOPS\n20 {NOPE}\n").unwrap();
    let (code, out, err) = run(&[]);
    assert_eq!((code, out.as_str()), (Some(1), ""));
    assert_eq!(err.lines().count(), 2, "{err}");
    assert!(err.contains("text line 2: there's no line number"));
    assert_eq!(std::fs::read(&prg).unwrap(), before);
    // Bad UTF-8 is a problem on its line, not a crash.
    std::fs::write(&txt, b"10 PRINT \"\xff\"\n").unwrap();
    assert_eq!(run(&[]).0, Some(1));
}

#[test]
fn renumber_and_keep_the_code_after_the_basic() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cli_basic_renumber");
    std::fs::create_dir_all(&dir).unwrap();
    let (txt, prg, old) = (dir.join("p.txt"), dir.join("p.prg"), dir.join("old.prg"));
    let run = |args: &[&str]| {
        let _ = std::fs::remove_file(&prg);
        let o = Command::new(env!("CARGO_BIN_EXE_s64basic"))
            .args(args)
            .arg(&txt)
            .arg(&prg)
            .output()
            .unwrap();
        (
            o.status.code(),
            String::from_utf8(o.stdout).unwrap(),
            String::from_utf8(o.stderr).unwrap(),
        )
    };
    let listed = || detokenize_basic(&std::fs::read(&prg).unwrap()).unwrap();
    std::fs::write(&txt, "1 GOSUB 7:GOTO 99\n7 RETURN\n").unwrap();
    let (code, out, err) = run(&["--renumber=10"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.contains("renumbered from 10 in steps of 10"), "{out}");
    assert!(err.contains("line 10 (was 1) jumps to 99"), "{err}");
    assert_eq!(listed().text, "10 GOSUB 20:GOTO 99\n20 RETURN\n");
    run(&["--renumber=100,5"]);
    assert_eq!(listed().text, "100 GOSUB 105:GOTO 99\n105 RETURN\n");
    run(&["--renumber=7"]);
    assert_eq!(listed().text, "7 GOSUB 17:GOTO 99\n17 RETURN\n");
    for bad in [
        "--renumber",
        "--renumber=x",
        "--renumber=1,",
        "--renumber=70000",
    ] {
        assert_eq!(run(&[bad]).0, Some(2), "{bad}");
    }
    let (code, _, err) = run(&["--renumber=63999,1"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("the last line would be 64000"), "{err}");
    assert!(!prg.exists());

    // A SYS line with machine code after it: the code stays where it was.
    let stub = [
        0x01, 0x08, 0x0B, 0x08, 0x0A, 0x00, 0x9E, b'2', b'0', b'6', b'4', 0, 0, 0,
    ];
    let code_at = 0x0801 + stub.len() - 2 + 3;
    assert_eq!(code_at, 2064);
    let whole = [&stub[..], &[0xEA; 3], &[0xA9, 0x07, 0x60]].concat();
    std::fs::write(&old, &whole).unwrap();
    let keep = old.to_str().unwrap();
    std::fs::write(&txt, "10 SYS2064\n").unwrap();
    let (code, out, err) = run(&["--keep-code", keep]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.contains("with 6 bytes from"), "{out}");
    assert!(out.contains("at $080D"), "{out}");
    assert_eq!(std::fs::read(&prg).unwrap(), whole);
    // Shorter: the gap is zeros, and the code hasn't moved.
    std::fs::write(&txt, "10 SYS2064\n".replace("SYS2064", "END")).unwrap();
    assert_eq!(run(&["--keep-code", keep]).0, Some(0));
    let made = std::fs::read(&prg).unwrap();
    assert_eq!(made.len(), whole.len());
    assert_eq!(made[made.len() - 6..], whole[whole.len() - 6..]);
    assert_eq!(listed().trailing_bytes, 6 + 4);
    // Longer: refused.
    std::fs::write(&txt, "10 SYS2064:REM X\n").unwrap();
    let (code, _, err) = run(&["--keep-code", keep]);
    assert_eq!(code, Some(1));
    assert!(err.contains("the BASIC is 4 bytes too long"), "{err}");
    assert!(err.contains("$080D"), "{err}");
    // Nothing to keep.
    std::fs::write(&old, stub).unwrap();
    let (code, _, err) = run(&["--keep-code", keep]);
    assert_eq!(code, Some(1));
    assert!(err.contains("has nothing after its BASIC to keep"), "{err}");
}
