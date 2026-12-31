//! ZIP files, the way most C64 disk images and archives are downloaded.
//!
//! Written from the published ZIP layout: an end-of-central-directory
//! record at the end of the file points at the central directory, which has
//! an entry per member (name, method, sizes, CRC-32, and where the member's
//! local header is). Members are stored (method 0) or deflated (method 8,
//! [`crate::inflate`]); each is checked against its CRC-32. ZIP64,
//! encrypted members and other methods are reported per member, not fatal.

use crate::error::{Error, Result};
use crate::inflate::{crc32, inflate};

/// The most one member may expand to (a few bytes of DEFLATE can claim to
/// make gigabytes).
const MEMBER_LIMIT: usize = 64 * 1024 * 1024;
/// The most all of them can unpack to, when all are read.
const TOTAL_LIMIT: usize = 1024 * 1024 * 1024;

/// One member of a ZIP file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipMember {
    /// Its path in the ZIP, folders included (`games/elite.d64`).
    pub name: String,
    /// Its bytes, or why they can't be had.
    pub data: std::result::Result<Vec<u8>, String>,
}

impl ZipMember {
    /// The name without any folders.
    pub fn file_name(&self) -> &str {
        self.name.rsplit('/').next().unwrap_or(&self.name)
    }
}

fn u16_at(b: &[u8], at: usize) -> Result<u16> {
    let s = b.get(at..at + 2).ok_or(Error::InvalidContainer)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(b: &[u8], at: usize) -> Result<u32> {
    let s = b.get(at..at + 4).ok_or(Error::InvalidContainer)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Whether `bytes` start like a ZIP file (a local header, or an empty
/// ZIP's end record).
pub fn is_zip(bytes: &[u8]) -> bool {
    matches!(bytes.get(..4), Some(b"PK\x03\x04" | b"PK\x05\x06"))
}

/// Read every member of a ZIP file, folders left out, in directory order.
pub fn parse_zip(bytes: &[u8]) -> Result<Vec<ZipMember>> {
    let mut room = TOTAL_LIMIT;
    Ok(directory(bytes)?
        .into_iter()
        .map(|e| {
            let data = if e.size > room {
                Err("this ZIP holds more than 1 GB; unpack it first".into())
            } else {
                e.data(bytes)
            };
            room -= data.as_ref().map_or(0, Vec::len);
            ZipMember { data, name: e.name }
        })
        .collect())
}

/// The one member of a ZIP whose name `wanted` accepts, read, when exactly
/// one is; None when none or several are (or the ZIP is broken). Only that
/// member is decompressed.
pub fn only_member(bytes: &[u8], wanted: impl Fn(&str) -> bool) -> Option<ZipMember> {
    let entries = directory(bytes).ok()?;
    let mut matching = entries.into_iter().filter(|e| wanted(&e.name));
    let only = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    Some(ZipMember {
        data: only.data(bytes),
        name: only.name,
    })
}

/// A member as the central directory describes it, not yet read.
struct Entry {
    name: String,
    flags: u16,
    method: u16,
    crc: u32,
    packed: usize,
    size: usize,
    local: usize,
    /// It starts inside a member before it in the file.
    overlaps: bool,
}

impl Entry {
    fn data(&self, bytes: &[u8]) -> std::result::Result<Vec<u8>, String> {
        if self.overlaps {
            return Err("it overlaps another file in the ZIP".into());
        }
        member_data(
            bytes,
            self.flags,
            self.method,
            self.crc,
            self.packed,
            self.size,
            self.local,
        )
    }
}

/// The central directory: every member but folders, in order.
fn directory(bytes: &[u8]) -> Result<Vec<Entry>> {
    // The end record is the last 22 bytes, unless a comment (up to 64 KB)
    // follows it.
    let lowest = bytes.len().saturating_sub(22 + 0xFFFF);
    let eocd = (lowest..=bytes.len().saturating_sub(22))
        .rev()
        .find(|&i| bytes[i..].starts_with(b"PK\x05\x06"))
        .ok_or(Error::InvalidContainer)?;
    let count = usize::from(u16_at(bytes, eocd + 10)?);
    let mut at = u32_at(bytes, eocd + 16)? as usize;
    if count == 0xFFFF || at == 0xFFFF_FFFF {
        return Err(Error::InvalidContainer); // ZIP64
    }
    let mut members = Vec::with_capacity(count);
    for _ in 0..count {
        if bytes.get(at..at + 4) != Some(b"PK\x01\x02") {
            return Err(Error::InvalidContainer);
        }
        let flags = u16_at(bytes, at + 8)?;
        let method = u16_at(bytes, at + 10)?;
        let crc = u32_at(bytes, at + 16)?;
        let packed = u32_at(bytes, at + 20)? as usize;
        let size = u32_at(bytes, at + 24)? as usize;
        let name_len = usize::from(u16_at(bytes, at + 28)?);
        let extra_len = usize::from(u16_at(bytes, at + 30)?);
        let comment_len = usize::from(u16_at(bytes, at + 32)?);
        let local = u32_at(bytes, at + 42)? as usize;
        let name_bytes = bytes
            .get(at + 46..at + 46 + name_len)
            .ok_or(Error::InvalidContainer)?;
        // UTF-8 when flag bit 11 says so; else the old PC code page, which
        // for the plain ASCII names disk images have is the same.
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        at += 46 + name_len + extra_len + comment_len;
        if name.ends_with('/') {
            continue; // a folder
        }
        members.push(Entry {
            name,
            flags,
            method,
            crc,
            packed,
            size,
            local,
            overlaps: false,
        });
    }
    // Members that share their data make a small file huge when read; no
    // real ZIP has them. The first at a place keeps it.
    let mut order: Vec<usize> = (0..members.len()).collect();
    order.sort_by_key(|&i| members[i].local);
    let mut end = 0;
    for i in order {
        let m = &mut members[i];
        m.overlaps = m.local < end;
        if !m.overlaps {
            end = m.local.saturating_add(30).saturating_add(m.packed);
        }
    }
    Ok(members)
}

/// One member's bytes from its local header on, checked against its CRC.
fn member_data(
    bytes: &[u8],
    flags: u16,
    method: u16,
    crc: u32,
    packed: usize,
    size: usize,
    local: usize,
) -> std::result::Result<Vec<u8>, String> {
    if flags & 1 != 0 {
        return Err("it's encrypted".into());
    }
    if packed == 0xFFFF_FFFF || size == 0xFFFF_FFFF || size > MEMBER_LIMIT {
        return Err("it's too big (ZIP64 or over 64 MB)".into());
    }
    let header_ok = bytes.get(local..local + 4) == Some(b"PK\x03\x04");
    let (Ok(name_len), Ok(extra_len), true) = (
        u16_at(bytes, local + 26),
        u16_at(bytes, local + 28),
        header_ok,
    ) else {
        return Err("its header is missing".into());
    };
    let start = local + 30 + usize::from(name_len) + usize::from(extra_len);
    let raw = bytes
        .get(start..start + packed)
        .ok_or_else(|| "the ZIP file is cut short".to_string())?;
    let data = match method {
        0 => raw.to_vec(),
        8 => inflate(raw, size).map_err(|_| "its compressed data is damaged".to_string())?,
        m => {
            return Err(format!(
                "it uses compression method {m}, which isn't supported"
            ))
        }
    };
    if data.len() != size || crc32(&data) != crc {
        return Err("it fails its CRC check".into());
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ZIP built by hand from the layout: stored members, then the
    /// central directory and end record.
    pub(crate) fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut out, mut central) = (Vec::new(), Vec::new());
        for (name, data) in files {
            let local = out.len() as u32;
            let crc = crc32(data);
            let mut h = b"PK\x03\x04".to_vec();
            h.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            h.extend(crc.to_le_bytes());
            h.extend((data.len() as u32).to_le_bytes());
            h.extend((data.len() as u32).to_le_bytes());
            h.extend((name.len() as u16).to_le_bytes());
            h.extend([0, 0]);
            out.extend(&h);
            out.extend(name.as_bytes());
            out.extend(*data);
            let mut c = b"PK\x01\x02".to_vec();
            c.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            c.extend(crc.to_le_bytes());
            c.extend((data.len() as u32).to_le_bytes());
            c.extend((data.len() as u32).to_le_bytes());
            c.extend((name.len() as u16).to_le_bytes());
            c.extend([0; 12]);
            c.extend(local.to_le_bytes());
            c.extend(name.as_bytes());
            central.extend(c);
        }
        let cd_at = out.len() as u32;
        let n = files.len() as u16;
        out.extend(&central);
        out.extend(b"PK\x05\x06\x00\x00\x00\x00");
        out.extend(n.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend((central.len() as u32).to_le_bytes());
        out.extend(cd_at.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    #[test]
    fn stored_members_and_folders() {
        let z = stored_zip(&[
            ("games/", b""),
            ("games/a.prg", b"\x01\x08hi"),
            ("b.txt", b"x"),
        ]);
        assert!(is_zip(&z));
        let m = parse_zip(&z).unwrap();
        assert_eq!(m.len(), 2, "the folder isn't a member");
        assert_eq!(
            (m[0].name.as_str(), m[0].file_name()),
            ("games/a.prg", "a.prg")
        );
        assert_eq!(m[0].data.as_deref(), Ok(&b"\x01\x08hi"[..]));
    }

    #[test]
    fn a_bad_member_is_reported_and_the_rest_still_read() {
        let mut z = stored_zip(&[("one", b"first"), ("two", b"second")]);
        // Damage "first" (its CRC no longer matches).
        let at = z.windows(5).position(|w| w == b"first").unwrap();
        z[at] = b'F';
        let m = parse_zip(&z).unwrap();
        assert_eq!(m[0].data, Err("it fails its CRC check".to_string()));
        assert_eq!(m[1].data.as_deref(), Ok(&b"second"[..]));
    }

    #[test]
    fn not_a_zip_or_cut_short() {
        assert!(parse_zip(b"not a zip at all").is_err());
        let z = stored_zip(&[("a", b"abc")]);
        assert!(parse_zip(&z[..z.len() - 5]).is_err());
        let mut x = 0x9E37_79B9u32;
        for n in 0..500 {
            let mut fuzzed = z.clone();
            for _ in 0..(n % 8) + 1 {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                let i = x as usize % fuzzed.len();
                fuzzed[i] = (x >> 8) as u8;
            }
            let _ = parse_zip(&fuzzed);
        }
    }
}
