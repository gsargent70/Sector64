//! Identify a file by its checksums against DAT files: lists of known dumps
//! with each one's size, CRC-32, MD5 and SHA-1, as TOSEC and No-Intro
//! publish them. Both common kinds are read: Logiqx XML and ClrMamePro
//! text. The user supplies the DAT; nothing is fetched.

use std::collections::HashMap;
use std::path::Path;

use crate::inflate::crc32;
use crate::zip;

/// A file's checksums.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sums {
    pub size: u64,
    pub crc32: u32,
    pub md5: [u8; 16],
    pub sha1: [u8; 20],
}

impl Sums {
    pub fn of(bytes: &[u8]) -> Sums {
        Sums {
            size: bytes.len() as u64,
            crc32: crc32(bytes),
            md5: md5(bytes),
            sha1: sha1(bytes),
        }
    }

    pub fn crc32_hex(&self) -> String {
        format!("{:08x}", self.crc32)
    }

    pub fn md5_hex(&self) -> String {
        hex(&self.md5)
    }

    pub fn sha1_hex(&self) -> String {
        hex(&self.sha1)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// One known dump in a DAT.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    /// The set it belongs to, usually the program's name.
    pub set: String,
    /// The file's own name.
    pub name: String,
    pub size: Option<u64>,
    pub crc32: Option<u32>,
    pub md5: Option<[u8; 16]>,
    pub sha1: Option<[u8; 20]>,
    /// The DAT says this dump is bad.
    pub bad: bool,
}

impl Known {
    /// Whether everything the DAT gives for this dump matches. A size alone
    /// says nothing.
    fn matches(&self, s: &Sums) -> bool {
        (self.crc32.is_some() || self.md5.is_some() || self.sha1.is_some())
            && self.size.is_none_or(|n| n == s.size)
            && self.crc32.is_none_or(|c| c == s.crc32)
            && self.md5.is_none_or(|m| m == s.md5)
            && self.sha1.is_none_or(|h| h == s.sha1)
    }

    /// Set one of the attributes both kinds of DAT share.
    fn set_field(&mut self, key: &str, value: &str) {
        match key {
            "name" => self.name = value.to_string(),
            "size" => self.size = value.trim().parse().ok(),
            "crc" | "crc32" => self.crc32 = u32::from_str_radix(value.trim(), 16).ok(),
            "md5" => self.md5 = unhex(value),
            "sha1" => self.sha1 = unhex(value),
            "status" | "flags" => self.bad = value.eq_ignore_ascii_case("baddump"),
            _ => {}
        }
    }
}

fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let t = text.trim().as_bytes();
    if t.len() != N * 2 {
        return None;
    }
    let mut out = [0; N];
    for (o, pair) in out.iter_mut().zip(t.chunks(2)) {
        let digit = |b: u8| (b as char).to_digit(16);
        *o = (digit(pair[0])? * 16 + digit(pair[1])?) as u8;
    }
    Some(out)
}

/// A DAT file, ready to look files up in.
#[derive(Debug, Clone, Default)]
pub struct Dat {
    /// The name in its header.
    pub name: String,
    known: Vec<Known>,
    by_crc: HashMap<u32, Vec<usize>>,
    /// The few without a CRC-32.
    no_crc: Vec<usize>,
}

impl Dat {
    /// Read a DAT of either kind. `None` when it isn't one, or lists no
    /// files with checksums.
    pub fn parse(bytes: &[u8]) -> Option<Dat> {
        // Most are UTF-8; old ones are Latin-1.
        let text = match std::str::from_utf8(bytes) {
            Ok(t) => t.to_string(),
            Err(_) => bytes.iter().map(|&b| b as char).collect(),
        };
        let text = text.trim_start_matches('\u{feff}');
        let mut dat = if text.trim_start().starts_with('<') {
            parse_xml(text)
        } else {
            parse_text(text)
        };
        dat.known
            .retain(|k| k.crc32.is_some() || k.md5.is_some() || k.sha1.is_some());
        for (i, k) in dat.known.iter().enumerate() {
            match k.crc32 {
                Some(c) => dat.by_crc.entry(c).or_default().push(i),
                None => dat.no_crc.push(i),
            }
        }
        (!dat.known.is_empty()).then_some(dat)
    }

    /// How many files it lists.
    pub fn len(&self) -> usize {
        self.known.len()
    }

    pub fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    /// Every entry that is this file: a DAT can list one file twice.
    pub fn find(&self, sums: &Sums) -> Vec<&Known> {
        let crc = self.by_crc.get(&sums.crc32).into_iter().flatten();
        crc.chain(&self.no_crc)
            .map(|&i| &self.known[i])
            .filter(|k| k.matches(sums))
            .collect()
    }
}

/// The DAT at `path`, or every one in that folder and the folders in it
/// (`.dat` and `.xml`; other files there are passed over).
pub fn load(path: &Path) -> Result<Vec<Dat>, String> {
    let read = |p: &Path| {
        std::fs::read(p)
            .map(|b| Dat::parse(&b))
            .map_err(|e| format!("cannot read {}: {e}", p.display()))
    };
    if !path.is_dir() {
        return read(path)?.map(|d| vec![d]).ok_or_else(|| {
            format!(
                "{} isn't a DAT file (Logiqx XML or ClrMamePro text)",
                path.display()
            )
        });
    }
    let (mut folders, mut files) = (vec![path.to_path_buf()], Vec::new());
    while let Some(folder) = folders.pop() {
        let entries = std::fs::read_dir(&folder)
            .map_err(|e| format!("cannot read {}: {e}", folder.display()))?;
        for entry in entries.flatten() {
            let p = entry.path();
            // A link to a folder isn't followed: it could lead back here.
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                folders.push(p);
            } else if p
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("dat") || x.eq_ignore_ascii_case("xml"))
            {
                files.push(p);
            }
        }
    }
    files.sort();
    let mut dats = Vec::new();
    for p in &files {
        dats.extend(read(p)?);
    }
    if dats.is_empty() {
        return Err(format!("no DAT files in {}", path.display()));
    }
    Ok(dats)
}

/// What a file, or one of the files in a ZIP, turned out to be.
#[derive(Debug, Clone)]
pub struct Identified {
    /// Its name in the ZIP; `None` for the file itself.
    pub member: Option<String>,
    /// Its checksums, or why a file in a ZIP can't be read.
    pub sums: Result<Sums, String>,
    /// What it's known as, with the name of the DAT that says so.
    pub known: Vec<(String, Known)>,
}

/// Look a file up in the DATs. A ZIP is known by the files in it, since most
/// DATs list what's in the ZIPs they're kept in, unless one lists the ZIP.
pub fn identify(bytes: &[u8], dats: &[Dat]) -> Vec<Identified> {
    let look_up = |member, sums: Result<Sums, String>| Identified {
        member,
        known: sums
            .iter()
            .flat_map(|s| dats.iter().map(move |d| (d, s)))
            .flat_map(|(d, s)| d.find(s).into_iter().map(|k| (d.name.clone(), k.clone())))
            .collect(),
        sums,
    };
    let whole = look_up(None, Ok(Sums::of(bytes)));
    if whole.known.is_empty() && zip::is_zip(bytes) {
        let members: Vec<_> = zip::parse_zip(bytes)
            .unwrap_or_default()
            .into_iter()
            .map(|m| look_up(Some(m.name), m.data.map(|d| Sums::of(&d))))
            .collect();
        if !members.is_empty() {
            return members;
        }
    }
    vec![whole]
}

/// The tags of an XML file, in order: each name (a closing one starts with
/// `/`), its attributes, and the text after it.
fn parse_xml(text: &str) -> Dat {
    let mut dat = Dat::default();
    let mut set = String::new();
    let mut in_header = false;
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = comment.find("-->").map_or("", |e| &comment[e + 3..]);
            continue;
        }
        let end = tag_end(rest);
        let (tag, after) = (&rest[..end], rest.get(end + 1..).unwrap_or(""));
        rest = after;
        let name_end = tag
            .find(|c: char| c.is_whitespace())
            .unwrap_or(tag.trim_end_matches('/').len());
        match &tag[..name_end] {
            "header" => in_header = true,
            "/header" => in_header = false,
            "name" if in_header && dat.name.is_empty() => {
                dat.name = unescape(after.split('<').next().unwrap_or("").trim());
            }
            "game" | "machine" | "software" => {
                set = attributes(&tag[name_end..])
                    .into_iter()
                    .find(|(k, _)| k == "name")
                    .map(|(_, v)| v)
                    .unwrap_or_default();
            }
            "rom" => {
                let mut k = Known {
                    set: set.clone(),
                    ..Known::default()
                };
                for (key, value) in attributes(&tag[name_end..]) {
                    k.set_field(&key, &value);
                }
                dat.known.push(k);
            }
            _ => {}
        }
    }
    dat
}

/// Where a tag's `>` is: one inside quotes doesn't count.
fn tag_end(tag: &str) -> usize {
    let mut quote = None;
    for (i, c) in tag.char_indices() {
        match (quote, c) {
            (None, '>') => return i,
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            _ => {}
        }
    }
    tag.len()
}

fn attributes(tag: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = tag;
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].trim().to_ascii_lowercase();
        let value = rest[eq + 1..].trim_start();
        let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            break;
        };
        let value = &value[1..];
        let Some(end) = value.find(quote) else {
            break;
        };
        out.push((key, unescape(&value[..end])));
        rest = &value[end + 1..];
    }
    out
}

/// XML's `&amp;` and the like.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = rest.find(';').and_then(|end| {
            let c = match &rest[1..end] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                n => {
                    let n = n.strip_prefix('#')?;
                    let code = match n.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16).ok()?,
                        None => n.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end + 1))
        });
        let (c, used) = decoded.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[used..];
    }
    out.push_str(rest);
    out
}

/// ClrMamePro's: `game ( name "X" rom ( name "X.d64" size 174848 crc … ) )`.
fn parse_text(text: &str) -> Dat {
    let mut dat = Dat::default();
    // The blocks we're in, by name, and the set's name.
    let mut inside: Vec<&str> = Vec::new();
    let mut set = String::new();
    let mut rom = Known::default();
    let mut tokens = words(text);
    while let Some(word) = tokens.next() {
        match word {
            Word::Close => {
                if inside.pop() == Some("rom") {
                    rom.set.clone_from(&set);
                    dat.known.push(std::mem::take(&mut rom));
                }
            }
            Word::Open => inside.push(""),
            Word::Text(key) => match tokens.next() {
                Some(Word::Open) => {
                    if key != "rom" {
                        set.clear();
                    }
                    inside.push(key);
                }
                Some(Word::Close) => {
                    inside.pop();
                }
                Some(Word::Text(value)) => match inside.last().copied() {
                    Some("clrmamepro") if key == "name" => dat.name = value.to_string(),
                    Some("rom") => rom.set_field(&key.to_ascii_lowercase(), value),
                    Some(_) if key == "name" => set = value.to_string(),
                    _ => {}
                },
                None => break,
            },
        }
    }
    dat
}

enum Word<'a> {
    Open,
    Close,
    Text(&'a str),
}

/// The words of a ClrMamePro DAT: brackets, quoted text, and the rest up to
/// white space.
fn words(text: &str) -> impl Iterator<Item = Word<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        rest = rest.trim_start();
        let first = rest.chars().next()?;
        let (word, used) = match first {
            '(' => (Word::Open, 1),
            ')' => (Word::Close, 1),
            '"' => {
                let end = rest[1..].find('"').map_or(rest.len(), |e| e + 1);
                (Word::Text(&rest[1..end]), (end + 1).min(rest.len()))
            }
            _ => {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                (Word::Text(&rest[..end]), end)
            }
        };
        rest = &rest[used..];
        Some(word)
    })
}

/// The message as MD5 and SHA-1 take it: a 1 bit, zeros, and its length in
/// bits, to a whole number of 64-byte blocks.
fn padded_tail(bytes: &[u8], length: [u8; 8]) -> Vec<u8> {
    let mut tail = bytes[bytes.len() / 64 * 64..].to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    tail.extend(length);
    tail
}

/// MD5 (RFC 1321).
fn md5(bytes: &[u8]) -> [u8; 16] {
    const SHIFTS: [[u32; 4]; 4] = [
        [7, 12, 17, 22],
        [5, 9, 14, 20],
        [4, 11, 16, 23],
        [6, 10, 15, 21],
    ];
    // The RFC gives the constants as the sines of 1 to 64.
    let sines: [u32; 64] =
        std::array::from_fn(|i| (((i + 1) as f64).sin().abs() * 4_294_967_296.0) as u32);
    let mut h = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    let tail = padded_tail(bytes, (bytes.len() as u64 * 8).to_le_bytes());
    for block in bytes.chunks_exact(64).chain(tail.chunks_exact(64)) {
        let m: [u32; 16] = std::array::from_fn(|i| {
            u32::from_le_bytes(block[i * 4..i * 4 + 4].try_into().unwrap())
        });
        let [mut a, mut b, mut c, mut d] = h;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let sum = a.wrapping_add(f).wrapping_add(sines[i]).wrapping_add(m[g]);
            (a, d, c) = (d, c, b);
            b = b.wrapping_add(sum.rotate_left(SHIFTS[i / 16][i % 4]));
        }
        for (h, v) in h.iter_mut().zip([a, b, c, d]) {
            *h = h.wrapping_add(v);
        }
    }
    let mut out = [0; 16];
    for (o, v) in out.chunks_exact_mut(4).zip(h) {
        o.copy_from_slice(&v.to_le_bytes());
    }
    out
}

/// SHA-1 (RFC 3174).
pub(crate) fn sha1(bytes: &[u8]) -> [u8; 20] {
    let mut h = [
        0x6745_2301u32,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];
    let tail = padded_tail(bytes, (bytes.len() as u64 * 8).to_be_bytes());
    for block in bytes.chunks_exact(64).chain(tail.chunks_exact(64)) {
        let mut w = [0u32; 80];
        for (w, b) in w.iter_mut().zip(block.chunks_exact(4)) {
            *w = u32::from_be_bytes(b.try_into().unwrap());
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, w) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => ((b & c) | (!b & d), 0x5a82_7999),
                1 => (b ^ c ^ d, 0x6ed9_eba1),
                2 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6u32),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*w);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (h, v) in h.iter_mut().zip([a, b, c, d, e]) {
            *h = h.wrapping_add(v);
        }
    }
    let mut out = [0; 20];
    for (o, v) in out.chunks_exact_mut(4).zip(h) {
        o.copy_from_slice(&v.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_standards_own_check_values() {
        assert_eq!(hex(&md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(
            hex(&md5(b"message digest")),
            "f96b697d7cb7938d525a2f31aaf161d0"
        );
        assert_eq!(
            hex(&sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            hex(&sha1(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
    }

    /// Both kinds, for a file of `abc`.
    const XML: &str = r#"<?xml version="1.0"?>
<!-- <rom name="not this" crc="352441c2"/> -->
<datafile><header><name>Commodore C64 - Games &amp; More</name></header>
<game name="It&apos;s &quot;A&quot; &#62; B (1985)"><description>x</description>
  <rom name="A > B.d64" size="3" crc="352441C2" md5="900150983cd24fb0d6963f7d28e17f72"
       sha1='a9993e364706816aba3e25717850c26c9cd0d89d'/>
  <rom name="size only.d64" size="3"/>
</game>
<machine name="Other"><rom name="o.d64" size="4" crc="352441c2" status="baddump"/>
<rom name="sha.d64" sha1="a9993e364706816aba3e25717850c26c9cd0d89d" status="baddump"/></machine>
</datafile>"#;
    const TEXT: &str = r#"clrmamepro (
	name "Commodore C64"
	version 2026
)

game (
	name "A Game (1985)"
	description "A Game (with brackets)"
	rom ( name "A Game (1985).d64" size 3 crc 352441c2 md5 900150983CD24FB0D6963F7D28E17F72 )
	rom ( name short.prg size 3 crc 00000000 )
)
"#;

    #[test]
    fn reads_both_kinds_of_dat() {
        let abc = Sums::of(b"abc");
        let dat = Dat::parse(XML.as_bytes()).unwrap();
        assert_eq!(dat.name, "Commodore C64 - Games & More");
        assert_eq!(dat.len(), 3, "one had no checksum, one was a comment");
        let found = dat.find(&abc);
        let shown: Vec<_> = found
            .iter()
            .map(|k| (k.set.as_str(), k.name.as_str(), k.bad))
            .collect();
        assert_eq!(
            shown,
            [
                ("It's \"A\" > B (1985)", "A > B.d64", false),
                ("Other", "sha.d64", true)
            ]
        );
        assert!(dat.find(&Sums::of(b"abd")).is_empty());

        let dat = Dat::parse(TEXT.as_bytes()).unwrap();
        assert_eq!((dat.name.as_str(), dat.len()), ("Commodore C64", 2));
        let found = dat.find(&abc);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].set, "A Game (1985)");
        assert_eq!(found[0].name, "A Game (1985).d64");
        // Latin-1, as old DATs are.
        let latin = TEXT.replace("A Game (1985)\"", "Spaß\"");
        let latin: Vec<u8> = latin.chars().map(|c| c as u8).collect();
        assert_eq!(Dat::parse(&latin).unwrap().find(&abc)[0].set, "Spaß");
    }

    #[test]
    fn what_isnt_a_dat_is_refused() {
        for not in [
            &b""[..],
            b"hello ( world",
            b"<html><body>no</body></html>",
            b"rom ( size 3 )",
            b"<rom name=\"x",
            &[0xFF; 300],
        ] {
            assert!(Dat::parse(not).is_none(), "{not:?}");
        }
        // Cut anywhere, it doesn't panic.
        for text in [XML, TEXT] {
            for n in (0..text.len()).filter(|&n| text.is_char_boundary(n)) {
                let _ = Dat::parse(&text.as_bytes()[..n]);
            }
        }
    }
}
