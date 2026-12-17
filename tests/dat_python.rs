//! DATs and checksums against Python's `hashlib`, `zlib` and `xml`, an
//! independent implementation: Python hashes files of every length around
//! the block size, writes them up as a Logiqx and a ClrMamePro DAT (and one
//! file into a ZIP), and `s64val --dat` must know every one by its own name.
//! Skipped (not failed) when `python3` isn't on `PATH`.

use std::path::{Path, PathBuf};
use std::process::Command;

const MAKE: &str = r#"
import hashlib, os, random, sys, zipfile, zlib
from xml.sax.saxutils import quoteattr
out = sys.argv[1]
random.seed(64)
xml = ['<?xml version="1.0" encoding="UTF-8"?>', '<datafile><header><name>From &lt;Python&gt;</name></header>']
txt = ['clrmamepro (\n\tname "Python text"\n)\n']
os.makedirs(out + '/files')
for i, n in enumerate(list(range(0, 130)) + [174848, 1000003]):
    data = random.randbytes(n)
    name = f"Game & 'Co' {i} ({n}).prg"
    open(f'{out}/files/{name}', 'wb').write(data)
    crc, md5, sha = '%08x' % zlib.crc32(data), hashlib.md5(data).hexdigest(), hashlib.sha1(data).hexdigest()
    if i % 2:
        xml.append(f'<game name={quoteattr(name[:-4])}><rom name={quoteattr(name)} size="{n}" crc="{crc.upper()}" md5="{md5}" sha1="{sha}"/></game>')
    else:
        txt.append(f'game (\n\tname "{name[:-4]}"\n\trom ( name "{name}" size {n} crc {crc} md5 {md5} sha1 {sha} )\n)\n')
xml.append('</datafile>')
os.makedirs(out + '/dats/more')
open(out + '/dats/one.xml', 'w').write('\n'.join(xml))
open(out + '/dats/more/two.dat', 'w').write('\n'.join(txt))
open(out + '/dats/readme.txt', 'w').write('not a DAT')
with zipfile.ZipFile(out + '/packed.zip', 'w', zipfile.ZIP_DEFLATED) as z:
    z.write(f"{out}/files/Game & 'Co' 100 (100).prg", 'inside.prg')
"#;

fn made(name: &str) -> Option<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let made = Command::new("python3")
        .args(["-I", "-c", MAKE])
        .arg(&dir)
        .status();
    match made {
        Ok(s) => {
            assert!(s.success(), "python failed");
            Some(dir)
        }
        Err(_) => {
            eprintln!("skipping: python3 not on PATH");
            None
        }
    }
}

fn s64val(args: &[&Path]) -> (Option<i32>, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_s64val"))
        .args(args)
        .output()
        .unwrap();
    (
        o.status.code(),
        String::from_utf8(o.stdout).unwrap(),
        String::from_utf8(o.stderr).unwrap(),
    )
}

#[test]
fn every_file_is_known_by_its_name() {
    let Some(dir) = made("dat_python") else {
        return;
    };
    let (flag, dats, files) = (Path::new("--dat"), dir.join("dats"), dir.join("files"));
    let (code, stdout, stderr) = s64val(&[flag, &dats, &files]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 132 * 2);
    for pair in lines.chunks(2) {
        let name = Path::new(pair[0]).file_name().unwrap().to_str().unwrap();
        let known = pair[1].trim();
        assert!(known.starts_with(name), "{name}: {known}");
        assert!(
            known.ends_with("(From <Python>)") || known.ends_with("(Python text)"),
            "{known}"
        );
    }

    // A ZIP is known by the file in it.
    let zip = dir.join("packed.zip");
    let (code, stdout, _) = s64val(&[flag, &dats, &zip]);
    assert_eq!(code, Some(0));
    assert!(stdout.contains("packed.zip > inside.prg\n  Game & 'Co' 100 (100).prg (Python text)"));

    // One byte different, it isn't known, and its checksums are shown.
    let changed = dir.join("changed.prg");
    let mut data = std::fs::read(files.join("Game & 'Co' 130 (174848).prg")).unwrap();
    data[100_000] ^= 1;
    std::fs::write(&changed, &data).unwrap();
    let (code, stdout, _) = s64val(&[flag, &dats, &changed]);
    assert_eq!(code, Some(1));
    assert!(
        stdout.contains("not in the DAT") && stdout.contains("  sha1  "),
        "{stdout}"
    );
    let (code, stdout, _) = s64val(&[flag, &dats, Path::new("--json"), &changed, &zip]);
    assert_eq!(code, Some(1));
    assert!(
        stdout.contains(r#""member":"inside.prg""#) || stdout.contains(r#""member": "inside.prg""#),
        "{stdout}"
    );

    // What can't be used as a DAT is trouble, not an unknown file.
    for bad in [dir.join("dats/readme.txt"), files, dir.join("none.dat")] {
        let (code, _, stderr) = s64val(&[flag, &bad, &changed]);
        assert_eq!(code, Some(2), "{stderr}");
    }
    assert_eq!(
        s64val(&[flag, &dats, Path::new("--repair"), &changed]).0,
        Some(2)
    );
}
