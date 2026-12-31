//! Inflate and ZIP checked against Python's `zlib` and `zipfile`, an
//! independent implementation (zlib itself).
//!
//! Rust writes test data (random, text-like, long runs, past the 32 KB
//! window, empty); Python compresses each with every zlib strategy and
//! several levels, and also packs them into ZIP files; Sector64 must give
//! back exactly the original bytes. Skipped (not failed) when `python3`
//! isn't on `PATH`.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use sector64::inflate::inflate;
use sector64::zip::parse_zip;

fn python() -> bool {
    Command::new("python3")
        .args(["-I", "-c", "import zlib, zipfile"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn samples() -> Vec<(&'static str, Vec<u8>)> {
    let mut x = 0x2545_F491u32;
    let mut rand = |n: usize| -> Vec<u8> {
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            })
            .collect()
    };
    let text: Vec<u8> = b"10 PRINT \"HELLO\"\n20 GOTO 10\n"
        .iter()
        .cycle()
        .take(50_000)
        .copied()
        .collect();
    let mut mixed = rand(40_000);
    mixed.extend(&text[..30_000]);
    mixed.extend(vec![0xA0; 5000]);
    mixed.extend(&mixed.clone()[1000..20_000]); // a copy from far back

    // Short copies that overlap themselves: a pattern of `period` bytes
    // repeated so the copy is `len` long, for every small period and
    // length, each run ended by a byte that breaks it.
    let mut overlaps = Vec::new();
    for period in 1..=8 {
        for len in 3..=20 {
            let pattern = rand(period);
            overlaps.extend(pattern.iter().cycle().take(period + len));
            overlaps.extend(rand(1));
        }
    }
    vec![
        ("empty", Vec::new()),
        ("one", vec![b'x']),
        ("random", rand(70_000)),
        ("text", text),
        ("runs", vec![0; 100_000]),
        ("d64like", {
            let mut d = vec![0u8; 174_848];
            d[91_392..91_392 + 256].copy_from_slice(&rand(256));
            d
        }),
        ("mixed", mixed),
        ("overlaps", overlaps),
    ]
}

#[test]
fn inflate_and_zip_match_python() {
    if !python() {
        eprintln!("skipping: python3 with zlib/zipfile not found");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("zip_python");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("in")).unwrap();
    let samples = samples();
    for (name, data) in &samples {
        fs::write(dir.join("in").join(name), data).unwrap();
    }
    // Raw DEFLATE with each strategy and level, then ZIPs (stored and
    // deflated) of all the samples, with a folder entry.
    let script = r#"
import os, sys, zlib, zipfile
d = sys.argv[1]
names = sorted(os.listdir(os.path.join(d, 'in')))
os.makedirs(os.path.join(d, 'raw'), exist_ok=True)
strategies = {'default': zlib.Z_DEFAULT_STRATEGY, 'filtered': zlib.Z_FILTERED,
              'huffman': zlib.Z_HUFFMAN_ONLY, 'rle': zlib.Z_RLE, 'fixed': zlib.Z_FIXED}
for n in names:
    data = open(os.path.join(d, 'in', n), 'rb').read()
    for sname, s in strategies.items():
        for level in (0, 1, 6, 9):
            c = zlib.compressobj(level, zlib.DEFLATED, -15, 9, s)
            open(os.path.join(d, 'raw', f'{n}.{sname}.{level}'), 'wb').write(c.compress(data) + c.flush())
    # Flushed part way, as programs that write a ZIP as they go do. Pieces
    # that don't compress are then stored straight after compressed ones.
    for fname, f in (('sync', zlib.Z_SYNC_FLUSH), ('full', zlib.Z_FULL_FLUSH)):
        for level in (0, 1, 6, 9):
            c = zlib.compressobj(level, zlib.DEFLATED, -15)
            out = b''
            for i in range(0, len(data), 7001):
                out += c.compress(data[i:i + 7001]) + c.flush(f)
            open(os.path.join(d, 'raw', f'{n}.{fname}.{level}'), 'wb').write(out + c.flush())
for method, tag in ((zipfile.ZIP_STORED, 'stored'), (zipfile.ZIP_DEFLATED, 'deflated')):
    with zipfile.ZipFile(os.path.join(d, f'{tag}.zip'), 'w', method) as z:
        z.writestr('disks/', '')
        for n in names:
            z.write(os.path.join(d, 'in', n), 'disks/' + n)
"#;
    let ok = Command::new("python3")
        .args(["-I", "-c", script])
        .arg(&dir)
        .status()
        .unwrap()
        .success();
    assert!(ok, "python failed");

    let mut checked = 0;
    for (name, data) in &samples {
        for s in [
            "default", "filtered", "huffman", "rle", "fixed", "sync", "full",
        ] {
            for level in [0, 1, 6, 9] {
                let raw = fs::read(dir.join("raw").join(format!("{name}.{s}.{level}"))).unwrap();
                let back = inflate(&raw, data.len())
                    .unwrap_or_else(|e| panic!("{name} {s} level {level}: {e}"));
                assert!(back == *data, "{name} {s} level {level} differs");
                checked += 1;
            }
        }
    }
    assert_eq!(checked, samples.len() * 28);

    for tag in ["stored", "deflated"] {
        let members = parse_zip(&fs::read(dir.join(format!("{tag}.zip"))).unwrap()).unwrap();
        assert_eq!(
            members.len(),
            samples.len(),
            "{tag}: the folder isn't a member"
        );
        for (name, data) in &samples {
            let m = members
                .iter()
                .find(|m| m.name == format!("disks/{name}"))
                .unwrap_or_else(|| panic!("{tag}: no {name}"));
            assert_eq!(
                m.data.as_ref().map(Vec::len),
                Ok(data.len()),
                "{tag} {name}"
            );
            assert!(m.data.as_ref().unwrap() == data, "{tag} {name} differs");
        }
    }
}
