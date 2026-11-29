//! The tools' `--json` output, run as the real binaries and read back with
//! a small JSON reader (the crate has no dependencies, so no serde): it
//! must be well-formed JSON and say what the text output says.

use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::{Disk, FileType};

/// A JSON value, read back.
#[derive(Debug, Clone, PartialEq)]
enum V {
    Null,
    Bool(bool),
    Num(i64),
    Str(String),
    Arr(Vec<V>),
    Obj(Vec<(String, V)>),
}

impl V {
    fn get(&self, key: &str) -> &V {
        match self {
            V::Obj(items) => {
                &items
                    .iter()
                    .find(|(k, _)| k == key)
                    .unwrap_or_else(|| panic!("no {key:?}"))
                    .1
            }
            _ => panic!("not an object: {self:?}"),
        }
    }
    fn at(&self, i: usize) -> &V {
        match self {
            V::Arr(items) => &items[i],
            _ => panic!("not an array: {self:?}"),
        }
    }
    fn len(&self) -> usize {
        match self {
            V::Arr(items) => items.len(),
            _ => panic!("not an array: {self:?}"),
        }
    }
    fn num(&self) -> i64 {
        match self {
            V::Num(n) => *n,
            _ => panic!("not a number: {self:?}"),
        }
    }
    fn s(&self) -> &str {
        match self {
            V::Str(s) => s,
            _ => panic!("not a string: {self:?}"),
        }
    }
}

/// A strict reader for the JSON the tools write: whole input, nothing left.
fn parse(text: &str) -> V {
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    let v = value(&chars, &mut at);
    skip_ws(&chars, &mut at);
    assert_eq!(at, chars.len(), "text after the JSON value");
    v
}

fn skip_ws(c: &[char], at: &mut usize) {
    while *at < c.len() && c[*at].is_whitespace() {
        *at += 1;
    }
}

fn expect(c: &[char], at: &mut usize, want: char) {
    skip_ws(c, at);
    assert_eq!(c.get(*at), Some(&want), "at {}", *at);
    *at += 1;
}

fn value(c: &[char], at: &mut usize) -> V {
    skip_ws(c, at);
    match c[*at] {
        '{' => {
            *at += 1;
            let mut items = Vec::new();
            skip_ws(c, at);
            if c[*at] == '}' {
                *at += 1;
                return V::Obj(items);
            }
            loop {
                skip_ws(c, at);
                let V::Str(k) = string(c, at) else {
                    unreachable!()
                };
                expect(c, at, ':');
                items.push((k, value(c, at)));
                skip_ws(c, at);
                *at += 1;
                match c[*at - 1] {
                    ',' => continue,
                    '}' => return V::Obj(items),
                    x => panic!("unexpected {x:?} in an object"),
                }
            }
        }
        '[' => {
            *at += 1;
            let mut items = Vec::new();
            skip_ws(c, at);
            if c[*at] == ']' {
                *at += 1;
                return V::Arr(items);
            }
            loop {
                items.push(value(c, at));
                skip_ws(c, at);
                *at += 1;
                match c[*at - 1] {
                    ',' => continue,
                    ']' => return V::Arr(items),
                    x => panic!("unexpected {x:?} in an array"),
                }
            }
        }
        '"' => string(c, at),
        't' | 'f' | 'n' => {
            for (word, v) in [
                ("true", V::Bool(true)),
                ("false", V::Bool(false)),
                ("null", V::Null),
            ] {
                let w: Vec<char> = word.chars().collect();
                if c[*at..].starts_with(&w) {
                    *at += w.len();
                    return v;
                }
            }
            panic!("bad literal at {}", *at)
        }
        _ => {
            let start = *at;
            while *at < c.len() && (c[*at] == '-' || c[*at].is_ascii_digit()) {
                *at += 1;
            }
            let n: String = c[start..*at].iter().collect();
            V::Num(n.parse().unwrap_or_else(|_| panic!("bad number {n:?}")))
        }
    }
}

fn string(c: &[char], at: &mut usize) -> V {
    assert_eq!(c[*at], '"');
    *at += 1;
    let mut s = String::new();
    loop {
        let ch = c[*at];
        *at += 1;
        match ch {
            '"' => return V::Str(s),
            '\\' => {
                let e = c[*at];
                *at += 1;
                match e {
                    '"' => s.push('"'),
                    '\\' => s.push('\\'),
                    'n' => s.push('\n'),
                    'r' => s.push('\r'),
                    't' => s.push('\t'),
                    'u' => {
                        let h: String = c[*at..*at + 4].iter().collect();
                        *at += 4;
                        s.push(char::from_u32(u32::from_str_radix(&h, 16).unwrap()).unwrap());
                    }
                    x => panic!("bad escape \\{x}"),
                }
            }
            c if (c as u32) < 0x20 => panic!("raw control character in a string"),
            c => s.push(c),
        }
    }
}

fn run(exe: &str, args: &[&str]) -> (Option<i32>, V) {
    let o = Command::new(exe).args(args).output().unwrap();
    let text = String::from_utf8(o.stdout).unwrap();
    (o.status.code(), parse(&text))
}

/// A fresh folder for one test (they run in parallel).
fn dir(tag: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("cli_json")
        .join(tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn save(at: &Path, name: &str, disk: &Disk) -> String {
    let p = at.join(name);
    std::fs::write(&p, disk.as_bytes()).unwrap();
    p.to_str().unwrap().to_string()
}

fn sample() -> Disk {
    let mut d = Disk::format("JSON DISK", "J1");
    d.write_file("HELLO", FileType::Prg, &[1, 8, 0x60]).unwrap();
    // A name with a quote in it, which the JSON must escape.
    d.write_file("SAY \"HI\"", FileType::Seq, b"hi there")
        .unwrap();
    d.set_locked(1, true).unwrap();
    d
}

#[test]
fn the_reader_rejects_what_isnt_json() {
    assert_eq!(
        parse(r#"{"a": [1, -2, "x\"y", null, true]}"#)
            .get("a")
            .len(),
        5
    );
    for bad in [r#"{"a": 1"#, "[1,]x", r#""raw"x"#] {
        assert!(std::panic::catch_unwind(|| parse(bad)).is_err(), "{bad}");
    }
}

#[test]
fn s64ls_json_lists_the_header_and_every_entry() {
    let at = dir("ls");
    let img = save(&at, "ls.d64", &sample());
    let (code, v) = run(env!("CARGO_BIN_EXE_s64ls"), &["--json", &img]);
    assert_eq!(code, Some(0));
    assert_eq!(v.get("name").s(), "JSON DISK");
    assert_eq!(v.get("id").s(), "J1");
    assert_eq!(v.get("blocks_free").num(), 662);
    let files = v.get("files");
    assert_eq!(files.len(), 2);
    let quoted = files.at(1);
    assert_eq!(quoted.get("name").s(), "SAY \"HI\"");
    assert_eq!(quoted.get("index").num(), 2);
    assert_eq!(quoted.get("type").s(), "seq");
    assert_eq!(quoted.get("locked"), &V::Bool(true));
    assert_eq!(quoted.get("size").num(), 8);
    assert!(quoted.get("name_hex").s().starts_with("5341592022484922A0"));
    let hello = sample().find_entry("HELLO").unwrap().unwrap();
    assert_eq!(
        (
            files.at(0).get("track").num(),
            files.at(0).get("sector").num()
        ),
        (i64::from(hello.first_track), i64::from(hello.first_sector))
    );
}

#[test]
fn s64val_json_reports_problems_and_keeps_the_exit_status() {
    let at = dir("val");
    let mut d = sample();
    let clean = save(&at, "clean.d64", &d);
    let (code, v) = run(env!("CARGO_BIN_EXE_s64val"), &["--json", &clean]);
    assert_eq!((code, v.get("clean")), (Some(0), &V::Bool(true)));
    assert_eq!(v.get("cross_linked").len(), 0);

    // Mark HELLO's block free in the BAM: a file block the BAM says is free.
    let e = d.find_entry("HELLO").unwrap().unwrap();
    let (t, s) = (e.first_track as usize, e.first_sector as usize);
    let bam = d.block_mut(18, 0).unwrap();
    bam[4 * t] += 1;
    bam[4 * t + 1 + s / 8] |= 1 << (s % 8);
    let broken = save(&at, "broken.d64", &d);
    let (code, v) = run(env!("CARGO_BIN_EXE_s64val"), &["--json", &broken]);
    assert_eq!(code, Some(1));
    assert_eq!(v.get("clean"), &V::Bool(false));
    let ubf = v.get("used_but_free");
    assert_eq!(ubf.len(), 1);
    assert_eq!(
        (ubf.at(0).get("track").num(), ubf.at(0).get("sector").num()),
        (t as i64, s as i64)
    );

    // --map draws a picture: no JSON form.
    let o = Command::new(env!("CARGO_BIN_EXE_s64val"))
        .args(["--map", "--json", &clean])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn s64cmp_and_s64find_json() {
    let at = dir("cmp");
    let left = save(&at, "left.d64", &sample());
    let mut d = sample();
    d.scratch("HELLO").unwrap();
    d.write_file("HELLO", FileType::Prg, &[1, 8, 0xEA]).unwrap();
    d.write_file("EXTRA", FileType::Prg, &[1, 8]).unwrap();
    let right = save(&at, "right.d64", &d);

    let (code, v) = run(env!("CARGO_BIN_EXE_s64cmp"), &["--json", &left, &right]);
    assert_eq!(code, Some(1));
    assert_eq!(v.get("identical"), &V::Bool(false));
    let counts = v.get("counts");
    assert_eq!(
        (
            counts.get("same").num(),
            counts.get("differ").num(),
            counts.get("only_right").num()
        ),
        (1, 1, 1)
    );
    let files = v.get("files");
    let hello = (0..files.len())
        .map(|i| files.at(i))
        .find(|f| f.get("name").s() == "HELLO")
        .unwrap();
    assert_eq!(hello.get("status").s(), "differs");
    assert_eq!(hello.get("first_difference").num(), 2);
    assert_eq!(hello.get("left").get("size").num(), 3);
    let extra = (0..files.len())
        .map(|i| files.at(i))
        .find(|f| f.get("name").s() == "EXTRA")
        .unwrap();
    assert_eq!(
        (extra.get("status").s(), extra.get("left")),
        ("only_right", &V::Null)
    );

    let (code, v) = run(env!("CARGO_BIN_EXE_s64find"), &["--json", "hi", &left]);
    assert_eq!(code, Some(0));
    assert_eq!(
        (v.get("pattern").s(), v.get("hex")),
        ("hi", &V::Bool(false))
    );
    let hit = v.get("files").at(0);
    assert_eq!(hit.get("name").s(), "SAY \"HI\"");
    assert_eq!(hit.get("in_name"), &V::Bool(true));
    assert_eq!(hit.get("matches").num(), 1);
    assert_eq!(hit.get("offsets").at(0).num(), 0);
    let b = hit.get("first_block");
    assert_eq!(b.get("byte").num(), 2, "the first data byte of its block");

    // Nothing found: still JSON, an empty list, status 1.
    let (code, v) = run(env!("CARGO_BIN_EXE_s64find"), &["--json", "zzzz", &left]);
    assert_eq!((code, v.get("files").len()), (Some(1), 0));
}
