//! Readers for file-container formats, for importing into a disk image.
//!
//! These parse an archive's bytes into a list of [`ImportFile`]s, each carrying
//! the CBM name and the file's raw bytes (for a PRG, including its two-byte load
//! address — the same representation [`crate::Disk::write_file`] stores and
//! `c1541` reads back). Parsing is bounds-checked and never panics on malformed
//! input.

use crate::directory::FileType;
use crate::error::{Error, Result};
use crate::geometry::Geometry;
use crate::petscii;

/// How a 35-track disk's tracks are split across the four Zip-Code files.
const ZIPCODE_SPLITS: [(u8, u8); 4] = [(1, 8), (9, 16), (17, 25), (26, 35)];

/// One file extracted from a container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportFile {
    pub name: String,
    pub file_type: FileType,
    pub data: Vec<u8>,
    /// A REL file's record length (its records are `data`, one after
    /// another); 0 for any other file.
    pub record_len: u8,
}

/// Decode a fixed field as display text, trimming trailing spaces and NULs
/// (T64 pads names with spaces, not the directory's shifted-space).
fn name_trimmed(field: &[u8]) -> String {
    let end = field
        .iter()
        .rposition(|&b| b != 0x20 && b != 0x00 && b != petscii::PAD)
        .map_or(0, |i| i + 1);
    field[..end].iter().map(|&b| petscii::char_of(b)).collect()
}

/// The most a T64's files can come to: far past any real one (64 MB).
const T64_LIMIT: usize = 64 << 20;
/// The most blocks a Lynx file (or header) can say it has: a full directory
/// entry's worth.
const LNX_BLOCKS: usize = 0xFFFF;

/// Parse a **T64** tape archive.
///
/// The 64-byte header holds the entry count; each 32-byte directory entry gives
/// the load/end addresses, the offset of the file's data, and its name. A PRG is
/// reconstructed as the little-endian load address followed by the data.
pub fn parse_t64(bytes: &[u8]) -> Result<Vec<ImportFile>> {
    if bytes.len() < 0x40 || !bytes[..0x20].starts_with(b"C64") {
        return Err(Error::InvalidContainer);
    }
    let max_entries = u16::from_le_bytes([bytes[0x22], bytes[0x23]]) as usize;

    let mut files = Vec::new();
    let mut total = 0;
    for i in 0..max_entries {
        let eo = 0x40 + i * 0x20;
        let Some(e) = bytes.get(eo..eo + 0x20) else {
            break;
        };
        if e[0] == 0 {
            continue; // free / unused slot
        }
        if e[0] != 1 {
            continue; // not a normal tape file (e.g. a memory snapshot)
        }
        let start = u16::from_le_bytes([e[2], e[3]]);
        let end = u16::from_le_bytes([e[4], e[5]]);
        let data_off = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;

        // Length from the addresses, bounded by the bytes actually present (some
        // T64s store a bogus end address).
        let claimed = end.saturating_sub(start) as usize;
        let avail = bytes.len().saturating_sub(data_off);
        let len = claimed.min(avail);
        // Entries can all name the same data, and there can be 65,535.
        total += len;
        if total > T64_LIMIT {
            return Err(Error::InvalidContainer);
        }
        let data = bytes
            .get(data_off..data_off + len)
            .ok_or(Error::InvalidContainer)?;

        let mut prg = Vec::with_capacity(2 + len);
        prg.extend_from_slice(&start.to_le_bytes());
        prg.extend_from_slice(data);
        files.push(ImportFile {
            name: name_trimmed(&e[0x10..0x20]),
            file_type: FileType::Prg,
            data: prg,
            record_len: 0,
        });
    }
    Ok(files)
}

/// Collected decimal value of all ASCII digits in a segment (ignoring the
/// surrounding spaces Lynx pads its numbers with).
fn parse_uint(seg: &[u8]) -> usize {
    seg.iter()
        .filter(|b| b.is_ascii_digit())
        .fold(0usize, |a, &b| a.saturating_mul(10).saturating_add((b - b'0') as usize))
}

/// Return the bytes up to (not including) the next CR, and the cursor past it.
fn read_line(bytes: &[u8], cur: usize) -> Option<(&[u8], usize)> {
    let rel = bytes.get(cur..)?.iter().position(|&b| b == 0x0D)?;
    Some((&bytes[cur..cur + rel], cur + rel + 1))
}

/// Parse a **Lynx** (`.lnx`) archive.
///
/// After an optional BASIC "un-lynx" loader, the header is PETSCII text: a line
/// carrying the header size in 254-byte blocks and the `*LYNX` signature, then a
/// file count, then per file a 16-byte name, block count, type char and
/// last-block byte count (CR-separated). File data begins at `blocks × 254`,
/// each file stored in whole blocks; a file's real length is
/// `(blocks - 1) × 254 + (last_bytes - 1)`.
pub fn parse_lnx(bytes: &[u8]) -> Result<Vec<ImportFile>> {
    // The signature sits in the first header block; find it and the number that
    // precedes it on the same line (the header size in blocks). The marker is
    // "*LYNX" — the asterisk distinguishes it from the word "LYNX" that appears
    // in the BASIC "USE LYNX TO DISSOLVE" loader string.
    let scan_end = bytes.len().min(512);
    let sig = bytes[..scan_end]
        .windows(5)
        .position(|w| w == b"*LYNX")
        .ok_or(Error::InvalidContainer)?
        + 1; // point at the "L"
    let line_start = bytes[..sig].iter().rposition(|&b| b == 0x0D).map_or(0, |i| i + 1);
    let dir_blocks = parse_uint(&bytes[line_start..sig]);
    if dir_blocks == 0 || dir_blocks > LNX_BLOCKS {
        return Err(Error::InvalidContainer);
    }

    // Skip to just past the signature line, then read the file count.
    let sig_cr = bytes[sig..]
        .iter()
        .position(|&b| b == 0x0D)
        .ok_or(Error::InvalidContainer)?
        + sig;
    let mut cur = sig_cr + 1;
    let (seg, nc) = read_line(bytes, cur).ok_or(Error::InvalidContainer)?;
    cur = nc;
    let num_files = parse_uint(seg);

    let mut files = Vec::new();
    let mut data_off = dir_blocks * 254;
    for _ in 0..num_files {
        let name = bytes.get(cur..cur + 16).ok_or(Error::InvalidContainer)?;
        cur += 16;
        if bytes.get(cur) == Some(&0x0D) {
            cur += 1;
        }
        let (seg, nc) = read_line(bytes, cur).ok_or(Error::InvalidContainer)?;
        cur = nc;
        let blocks = parse_uint(seg);
        if blocks > LNX_BLOCKS {
            return Err(Error::InvalidContainer);
        }
        let (seg, nc) = read_line(bytes, cur).ok_or(Error::InvalidContainer)?;
        cur = nc;
        let type_char = seg.iter().copied().find(|b| !b.is_ascii_whitespace()).unwrap_or(b'P');
        let file_type = match type_char {
            b'S' | b's' => FileType::Seq,
            b'U' | b'u' => FileType::Usr,
            b'R' | b'r' => FileType::Rel,
            _ => FileType::Prg,
        };
        // A REL file's record length comes between its type and the size
        // of its last block.
        let mut record_len = 0;
        if file_type == FileType::Rel {
            let (seg, nc) = read_line(bytes, cur).ok_or(Error::InvalidContainer)?;
            cur = nc;
            record_len = u8::try_from(parse_uint(seg)).unwrap_or(0);
        }
        let (seg, nc) = read_line(bytes, cur).ok_or(Error::InvalidContainer)?;
        cur = nc;
        let last_bytes = parse_uint(seg).min(255);

        // A REL file's side sectors come first, counted in its blocks: one
        // for each 120 blocks of records.
        let data_blocks = if file_type == FileType::Rel {
            // d blocks of records take d / 120 side sectors, rounded up.
            Some(blocks - blocks.div_ceil(121))
                .filter(|&d| d + d.div_ceil(120) == blocks)
                .unwrap_or(blocks)
        } else {
            blocks
        };
        let sides = blocks - data_blocks;
        let length = if data_blocks == 0 {
            0
        } else {
            (data_blocks - 1) * 254 + last_bytes.saturating_sub(1)
        };
        let start = data_off + sides * 254;
        let avail = bytes.len().saturating_sub(start);
        let data = bytes
            .get(start..start + length.min(avail))
            .ok_or(Error::InvalidContainer)?
            .to_vec();
        files.push(ImportFile {
            name: name_trimmed(name),
            file_type,
            data,
            record_len,
        });
        data_off += blocks * 254;
    }
    Ok(files)
}

/// Parse an **LBR** library (`.lbr`) archive.
///
/// The C64 LBR (not the CP/M `.lbr`) is a bare, uncompressed container: a
/// CR-delimited text directory followed by the files' data concatenated in
/// order. The directory opens with a `DWB <count> ` line, then three
/// CR-terminated fields per file — name, one-character type (`P`/`S`/`U`/`R`/
/// `D`), and byte size (decimal, space-padded). File data starts immediately
/// after the directory, each file exactly its stated size (a PRG keeps its
/// two-byte load address).
///
/// Every field read and the per-file slice are bounds-checked; malformed input
/// yields [`Error::InvalidContainer`] rather than a panic.
pub fn parse_lbr(bytes: &[u8]) -> Result<Vec<ImportFile>> {
    if !bytes.starts_with(b"DWB") {
        return Err(Error::InvalidContainer);
    }
    // Header line: "DWB <count> " — the only number on it is the file count.
    let (header, mut cur) = read_line(bytes, 0).ok_or(Error::InvalidContainer)?;
    let count = parse_uint(header);
    // A library has at least one member, and can't hold more entries than the
    // file has bytes (each directory token is at least one byte plus its CR).
    if count == 0 || count > bytes.len() {
        return Err(Error::InvalidContainer);
    }

    // First pass: read the directory (name, type, size) for every member.
    let mut metas: Vec<(String, FileType, usize)> = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let (name_seg, nc) = read_line(bytes, cur).ok_or(Error::InvalidContainer)?;
        cur = nc;
        let (type_seg, nc) = read_line(bytes, cur).ok_or(Error::InvalidContainer)?;
        cur = nc;
        let (size_seg, nc) = read_line(bytes, cur).ok_or(Error::InvalidContainer)?;
        cur = nc;

        let type_char = type_seg.iter().copied().find(|b| !b.is_ascii_whitespace()).unwrap_or(b'P');
        let file_type = match type_char {
            b'S' | b's' => FileType::Seq,
            b'U' | b'u' => FileType::Usr,
            b'R' | b'r' => FileType::Rel,
            b'D' | b'd' => FileType::Del,
            _ => FileType::Prg,
        };
        let name: String = name_seg.iter().map(|&b| petscii::char_of(b)).collect();
        let name = name.trim_end().to_string();
        metas.push((name, file_type, parse_uint(size_seg)));
    }

    // Second pass: carve out each member's data, concatenated after the directory.
    let mut off = cur;
    let mut files = Vec::with_capacity(metas.len());
    for (name, file_type, size) in metas {
        let end = off.checked_add(size).ok_or(Error::InvalidContainer)?;
        let data = bytes.get(off..end).ok_or(Error::InvalidContainer)?.to_vec();
        off = end;
        files.push(ImportFile {
            name,
            file_type,
            data,
            record_len: 0,
        });
    }
    Ok(files)
}

/// Parse a **PC64** single-file container (`.P00`/`.S00`/`.U00`/`.R00`/`.D00`).
///
/// The 26-byte header is `C64File\0`, a 16-byte NUL-padded CBM name, a reserved
/// byte, and a REL record-size byte; the file data (a PRG keeps its two-byte
/// load address) follows. The CBM file *type* is carried by the extension, not
/// the file, so this defaults to PRG — callers that know the extension set the
/// type from its first letter.
pub fn parse_p00(bytes: &[u8]) -> Result<ImportFile> {
    if bytes.len() < 26 || &bytes[..7] != b"C64File" {
        return Err(Error::InvalidContainer);
    }
    Ok(ImportFile {
        name: name_trimmed(&bytes[8..24]),
        file_type: FileType::Prg,
        data: bytes[26..].to_vec(),
        // Only an .R00 has one; it's 0 in the others.
        record_len: bytes[25],
    })
}

/// A PC64 `.R00` file's record length (byte 25 of its header), for writing
/// it as a REL file. `None` for a file without a header, or a length of 0.
pub fn p00_record_length(bytes: &[u8]) -> Option<u8> {
    (bytes.len() >= 26 && &bytes[..7] == b"C64File")
        .then(|| bytes[25])
        .filter(|&n| n != 0)
}

/// The Lynx/LBR/P00 type character for a CBM file type.
fn type_char(ft: FileType) -> u8 {
    match ft {
        FileType::Seq => b'S',
        FileType::Usr => b'U',
        FileType::Rel => b'R',
        FileType::Del => b'D',
        _ => b'P',
    }
}

/// A fixed-width CBM name field, PETSCII-encoded and padded with `pad`.
fn cbm_field(name: &str, width: usize, pad: u8) -> Vec<u8> {
    let mut v: Vec<u8> = name.chars().take(width).map(petscii::encode_char).collect();
    v.resize(width, pad);
    v
}

/// Why `f` can't go in a T64, if it can't: an entry keeps the address after
/// the file's last byte in 16 bits, and readers work its size out from that.
pub fn t64_refusal(f: &ImportFile) -> Option<&'static str> {
    let (load, body) = match f.data.split_first_chunk::<2>() {
        Some((load, body)) => (usize::from(u16::from_le_bytes(*load)), body.len()),
        None => (0, f.data.len()),
    };
    (load + body > 0xFFFF).then_some(
        "it reaches the end of the C64's memory ($FFFF), which a T64 can't record; \
         an LNX or a disk keeps it",
    )
}

/// Write a **T64** tape archive holding `files` (each a PRG: load address then
/// data). The bytes read back identically by [`parse_t64`] and by `c1541`'s
/// `tape` reader. Those [`t64_refusal`] turns down are left out.
pub fn write_t64(files: &[ImportFile]) -> Vec<u8> {
    let files: Vec<&ImportFile> = files.iter().filter(|f| t64_refusal(f).is_none()).collect();
    let n = files.len();
    let mut hdr = b"C64S tape image file\0".to_vec();
    hdr.resize(0x20, 0);
    hdr.extend_from_slice(&0x0101u16.to_le_bytes()); // version
    hdr.extend_from_slice(&(n as u16).to_le_bytes()); // max entries
    hdr.extend_from_slice(&(n as u16).to_le_bytes()); // used entries
    hdr.extend_from_slice(&0u16.to_le_bytes());
    let mut tname = b"SECTOR64 TAPE".to_vec();
    tname.resize(24, b' ');
    hdr.extend_from_slice(&tname);

    let data_off = 0x40 + 0x20 * n;
    let mut dir = Vec::new();
    let mut blob = Vec::new();
    let mut off = data_off;
    for f in files {
        let (load, body): (u16, &[u8]) = if f.data.len() >= 2 {
            (u16::from_le_bytes([f.data[0], f.data[1]]), &f.data[2..])
        } else {
            (0, &f.data)
        };
        let end = load.wrapping_add(body.len() as u16);
        dir.push(1u8); // normal tape file
        dir.push(0x82); // C64 PRG
        dir.extend_from_slice(&load.to_le_bytes());
        dir.extend_from_slice(&end.to_le_bytes());
        dir.extend_from_slice(&0u16.to_le_bytes());
        dir.extend_from_slice(&(off as u32).to_le_bytes());
        dir.extend_from_slice(&0u32.to_le_bytes());
        dir.extend_from_slice(&cbm_field(&f.name, 16, b' '));
        blob.extend_from_slice(body);
        off += body.len();
    }
    [hdr, dir, blob].concat()
}

/// Write a **Lynx** (`.lnx`) archive. Read back identically by [`parse_lnx`] and
/// by `c1541`'s `unlynx`. A REL file with its record length goes in as Lynx
/// keeps one: its side sectors in front of its records, its record length in
/// its directory entry (`c1541`'s `unlynx` doesn't take REL files). One
/// without a record length goes in as a PRG.
pub fn write_lnx(files: &[ImportFile]) -> Vec<u8> {
    let blocks = |l: usize| l.div_ceil(254).max(1);
    let last = |l: usize| l - (blocks(l) - 1) * 254 + 1;
    // A REL file's side sectors, which go in front of its records: one per
    // 120 blocks of records.
    let rel = |f: &ImportFile| f.file_type == FileType::Rel && f.record_len != 0;
    let sides = |f: &ImportFile| {
        if rel(f) {
            blocks(f.data.len()).div_ceil(120)
        } else {
            0
        }
    };
    // A tiny BASIC stub, as real Lynx archives carry.
    let stub: &[u8] = &[0x01, 0x08, 0x09, 0x08, 0x00, 0x00, 0x8F, 0x00, 0x00, 0x00];
    let header = |db: usize| -> Vec<u8> {
        let mut s = stub.to_vec();
        s.extend_from_slice(format!("\r {db}  *LYNX BY SECTOR64\r{}\r", files.len()).as_bytes());
        for f in files {
            s.extend_from_slice(&cbm_field(&f.name, 16, b' '));
            let n = blocks(f.data.len()) + sides(f);
            let last = last(f.data.len());
            if rel(f) {
                // The record length goes between the type and the last
                // block's size.
                s.extend_from_slice(format!("\r{n}\rR\r{}\r{last}\r", f.record_len).as_bytes());
            } else {
                let ty = type_char(f.file_type) as char;
                // A REL file that doesn't say its record length goes as a PRG.
                let ty = if ty == 'R' { 'P' } else { ty };
                s.extend_from_slice(format!("\r{n}\r{ty}\r{last}\r").as_bytes());
            }
        }
        s
    };
    // The header size in blocks is self-referential; iterate to a fixed point.
    let mut db = 1;
    loop {
        let need = blocks(header(db).len());
        if need == db {
            break;
        }
        db = need;
    }
    let mut out = header(db);
    out.resize(db * 254, 0);
    for f in files {
        // Side sectors as Lynx keeps them: past their link, so their number
        // and the record length first; the block pointers are made again
        // when the file is extracted.
        for i in 0..sides(f) {
            let start = out.len();
            out.extend_from_slice(&[(i % 6) as u8, f.record_len]);
            out.resize(start + 254, 0);
        }
        let start = out.len();
        out.extend_from_slice(&f.data);
        out.resize(start + blocks(f.data.len()) * 254, 0);
    }
    out
}

/// Write an **LBR** library. Read back identically by [`parse_lbr`].
pub fn write_lbr(files: &[ImportFile]) -> Vec<u8> {
    let mut dir = format!("DWB {} \r", files.len()).into_bytes();
    for f in files {
        dir.extend(f.name.chars().map(petscii::encode_char));
        dir.push(0x0D);
        dir.push(type_char(f.file_type));
        dir.push(0x0D);
        dir.extend_from_slice(format!(" {} ", f.data.len()).as_bytes());
        dir.push(0x0D);
    }
    let mut out = dir;
    for f in files {
        out.extend_from_slice(&f.data);
    }
    out
}

/// Write a **PC64** (`.P00`) single-file container. Read back by [`parse_p00`].
/// The CBM type is conveyed by the file's extension, not stored here.
pub fn write_p00(file: &ImportFile) -> Vec<u8> {
    let mut out = b"C64File\0".to_vec();
    out.extend_from_slice(&cbm_field(&file.name, 16, 0x00));
    out.push(0x00); // reserved
    out.push(file.record_len); // REL record length (0 for other files)
    out.extend_from_slice(&file.data);
    out
}

/// Decode a **Zip-Code** archive (the four `1!`…`4!` files) into a 35-track D64
/// image (174848 bytes).
///
/// Each sector record is `track_byte, sector` followed by a payload chosen by
/// the top bits of `track_byte`: bit 7 (`0x80`) = RLE, else bit 6 (`0x40`) =
/// fill, else raw 256 bytes — matching `c1541 unzip`. The real track number is
/// `track_byte & 0x3F`. File 1 begins with a 2-byte load address and a 2-byte
/// disk ID; files 2–4 with just the load address.
pub fn parse_zipcode(files: [&[u8]; 4]) -> Result<Vec<u8>> {
    let geom = Geometry::Cbm1541 { tracks: 35 };
    let mut d64 = vec![0u8; 174848];

    for (fi, file) in files.iter().enumerate() {
        let mut cur = 2 + if fi == 0 { 2 } else { 0 }; // load address (+ id in file 1)
        let (t0, t1) = ZIPCODE_SPLITS[fi];
        for track in t0..=t1 {
            let spt = geom.sectors_per_track(track).ok_or(Error::InvalidContainer)?;
            for _ in 0..spt {
                let track_byte = *file.get(cur).ok_or(Error::InvalidContainer)?;
                let rec_sector = *file.get(cur + 1).ok_or(Error::InvalidContainer)?;
                cur += 2;

                let mut sec = [0u8; 256];
                if track_byte & 0x80 != 0 {
                    // RLE: length, escape byte, then packed data.
                    let n = *file.get(cur).ok_or(Error::InvalidContainer)? as usize;
                    let rep = *file.get(cur + 1).ok_or(Error::InvalidContainer)?;
                    cur += 2;
                    let packed = file.get(cur..cur + n).ok_or(Error::InvalidContainer)?;
                    cur += n;
                    let mut out = 0usize;
                    let mut j = 0usize;
                    while out < 256 {
                        let b = *packed.get(j).ok_or(Error::InvalidContainer)?;
                        j += 1;
                        if b == rep {
                            let count = *packed.get(j).ok_or(Error::InvalidContainer)? as usize;
                            let val = *packed.get(j + 1).ok_or(Error::InvalidContainer)?;
                            j += 2;
                            for _ in 0..count {
                                if out >= 256 {
                                    break;
                                }
                                sec[out] = val;
                                out += 1;
                            }
                        } else {
                            sec[out] = b;
                            out += 1;
                        }
                    }
                } else if track_byte & 0x40 != 0 {
                    let val = *file.get(cur).ok_or(Error::InvalidContainer)?;
                    cur += 1;
                    sec = [val; 256];
                } else {
                    let raw = file.get(cur..cur + 256).ok_or(Error::InvalidContainer)?;
                    cur += 256;
                    sec.copy_from_slice(raw);
                }

                // Place by the record's own track/sector (bounds-checked).
                let real_track = track_byte & 0x3F;
                let off = geom
                    .ts_to_offset(real_track, rec_sector)
                    .map_err(|_| Error::InvalidContainer)?;
                d64.get_mut(off..off + 256)
                    .ok_or(Error::InvalidContainer)?
                    .copy_from_slice(&sec);
            }
        }
    }
    Ok(d64)
}

/// Encode a 35-track D64 image into the four Zip-Code files, using fill and RLE
/// where they help (and raw otherwise). The inverse of [`parse_zipcode`].
pub fn write_zipcode(d64: &[u8]) -> Result<[Vec<u8>; 4]> {
    if d64.len() < 174848 {
        return Err(Error::InvalidContainer);
    }
    let geom = Geometry::Cbm1541 { tracks: 35 };
    let disk_id = {
        let off = geom.ts_to_offset(18, 0).unwrap();
        [d64[off + 0xA2], d64[off + 0xA3]]
    };

    let mut out: [Vec<u8>; 4] = Default::default();
    for (fi, file) in out.iter_mut().enumerate() {
        file.extend_from_slice(&[0xFE, 0x03]); // load address $03FE
        if fi == 0 {
            file.extend_from_slice(&disk_id);
        }
        let (t0, t1) = ZIPCODE_SPLITS[fi];
        for track in t0..=t1 {
            let spt = geom.sectors_per_track(track).unwrap();
            for sector in 0..spt {
                let off = geom.ts_to_offset(track, sector).unwrap();
                let sec = &d64[off..off + 256];
                if sec.iter().all(|&b| b == sec[0]) {
                    file.extend_from_slice(&[track | 0x40, sector, sec[0]]);
                } else if let Some((rep, packed)) = rle_pack(sec) {
                    file.extend_from_slice(&[track | 0x80, sector, packed.len() as u8, rep]);
                    file.extend_from_slice(&packed);
                } else {
                    file.extend_from_slice(&[track, sector]);
                    file.extend_from_slice(sec);
                }
            }
        }
    }
    Ok(out)
}

/// RLE-pack a 256-byte sector if it fits in fewer than 254 bytes, returning the
/// escape byte and the packed data. Runs of 3+ (and any literal equal to the
/// escape) become `rep, count, value`.
fn rle_pack(sec: &[u8]) -> Option<(u8, Vec<u8>)> {
    let rep = (0u16..=255).map(|b| b as u8).find(|b| !sec.contains(b))?;
    let mut out = Vec::new();
    let mut i = 0;
    while i < 256 {
        let v = sec[i];
        let mut run = 1;
        while i + run < 256 && sec[i + run] == v && run < 255 {
            run += 1;
        }
        if run >= 3 || v == rep {
            out.extend_from_slice(&[rep, run as u8, v]);
            i += run;
        } else {
            out.push(v);
            i += 1;
        }
    }
    (out.len() < 254).then_some((rep, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_t64(entries: &[(&str, u16, &[u8])]) -> Vec<u8> {
        let n = entries.len();
        let mut hdr = b"C64S tape image file\0".to_vec();
        hdr.resize(0x20, 0);
        hdr.extend_from_slice(&0x0101u16.to_le_bytes());
        hdr.extend_from_slice(&(n as u16).to_le_bytes()); // max entries
        hdr.extend_from_slice(&(n as u16).to_le_bytes()); // used
        hdr.extend_from_slice(&0u16.to_le_bytes());
        let mut name = b"TEST TAPE".to_vec();
        name.resize(24, b' ');
        hdr.extend_from_slice(&name);

        let data_off = 0x40 + 0x20 * n;
        let mut dir = Vec::new();
        let mut blob = Vec::new();
        let mut off = data_off;
        for (nm, load, data) in entries {
            dir.push(1u8); // entry used
            dir.push(0x82); // PRG
            dir.extend_from_slice(&load.to_le_bytes());
            dir.extend_from_slice(&(load + data.len() as u16).to_le_bytes());
            dir.extend_from_slice(&0u16.to_le_bytes());
            dir.extend_from_slice(&(off as u32).to_le_bytes());
            dir.extend_from_slice(&0u32.to_le_bytes());
            let mut f = nm.as_bytes().to_vec();
            f.resize(16, b' ');
            dir.extend_from_slice(&f);
            blob.extend_from_slice(data);
            off += data.len();
        }
        [hdr, dir, blob].concat()
    }

    #[test]
    fn parses_two_file_t64() {
        let f1: Vec<u8> = (0..200u32).map(|x| x as u8).collect();
        let f2 = vec![0xAAu8; 50];
        let img = build_t64(&[("HELLO", 0x0801, &f1), ("WORLD", 0x1000, &f2)]);
        let files = parse_t64(&img).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].name, "HELLO");
        assert_eq!(files[0].data, [&0x0801u16.to_le_bytes()[..], &f1].concat());
        assert_eq!(files[1].name, "WORLD");
        assert_eq!(files[1].data, [&0x1000u16.to_le_bytes()[..], &f2].concat());
    }

    #[test]
    fn rejects_non_t64() {
        assert_eq!(parse_t64(b"not a tape at all..............").err(), Some(Error::InvalidContainer));
        assert_eq!(parse_t64(&[]).err(), Some(Error::InvalidContainer));
    }

    /// Build a minimal Lynx archive (self-made BASIC stub + text directory).
    pub(crate) fn build_lnx(files: &[(&str, char, Vec<u8>)]) -> Vec<u8> {
        let blocks = |l: usize| l.div_ceil(254).max(1);
        let last = |l: usize| l - (blocks(l) - 1) * 254 + 1;
        // Minimal BASIC stub: load address + one "0 REM" line, program-terminated.
        let stub: &[u8] = &[0x01, 0x08, 0x09, 0x08, 0x00, 0x00, 0x8F, 0x00, 0x00, 0x00];
        let header = |db: usize| -> Vec<u8> {
            let mut s = stub.to_vec();
            s.extend_from_slice(format!("\r {db}  *LYNX TEST\r{}\r", files.len()).as_bytes());
            for (name, ty, data) in files {
                let mut nm = name.as_bytes().to_vec();
                nm.resize(16, b' ');
                s.extend_from_slice(&nm);
                s.extend_from_slice(
                    format!("\r{}\r{}\r{}\r", blocks(data.len()), ty, last(data.len())).as_bytes(),
                );
            }
            s
        };
        let mut db = 1;
        loop {
            let need = blocks(header(db).len());
            if need == db {
                break;
            }
            db = need;
        }
        let mut out = header(db);
        out.resize(db * 254, 0);
        for (_, _, data) in files {
            let start = out.len();
            out.extend_from_slice(data);
            out.resize(start + blocks(data.len()) * 254, 0);
        }
        out
    }

    #[test]
    fn parses_a_lynx_archive() {
        let f1 = vec![0x11u8; 100];
        let f2: Vec<u8> = (0..300u32).map(|x| x as u8).collect();
        let lnx = build_lnx(&[("FIRST", 'P', f1.clone()), ("SECOND", 'S', f2.clone())]);
        let files = parse_lnx(&lnx).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].name, "FIRST");
        assert_eq!(files[0].file_type, FileType::Prg);
        assert_eq!(files[0].data, f1);
        assert_eq!(files[1].name, "SECOND");
        assert_eq!(files[1].file_type, FileType::Seq);
        assert_eq!(files[1].data, f2);
    }

    #[test]
    fn rejects_non_lynx() {
        assert_eq!(parse_lnx(b"no signature here at all").err(), Some(Error::InvalidContainer));
    }

    #[test]
    fn zipcode_encode_decode_roundtrip() {
        let mut disk = crate::Disk::format("zc disk", "zc");
        disk.write_file("alpha", FileType::Prg, &[0xABu8; 500]).unwrap();
        let beta: Vec<u8> = (0..1000u32).map(|x| x as u8).collect();
        disk.write_file("beta", FileType::Seq, &beta).unwrap();
        let d64 = disk.as_bytes().to_vec();

        let f = write_zipcode(&d64).unwrap();
        let back = parse_zipcode([&f[0], &f[1], &f[2], &f[3]]).unwrap();
        assert_eq!(back, d64);
    }

    #[test]
    fn writers_round_trip_through_parsers() {
        let f = |name: &str, ft: FileType, data: Vec<u8>| ImportFile {
            name: name.into(),
            file_type: ft,
            data,
            record_len: 0,
        };

        // T64: PRG files (data = load address + body).
        let t = vec![
            f("HELLO", FileType::Prg, vec![0x01, 0x08, 1, 2, 3]),
            f("WORLD", FileType::Prg, vec![0x00, 0xC0, 9, 9, 9, 9]),
        ];
        let back = parse_t64(&write_t64(&t)).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!((back[0].name.as_str(), &back[0].data), ("HELLO", &t[0].data));
        assert_eq!((back[1].name.as_str(), &back[1].data), ("WORLD", &t[1].data));

        // LNX: mixed types, including a multi-block SEQ.
        let big: Vec<u8> = (0..300u32).map(|x| x as u8).collect();
        let l = vec![
            f("PROG", FileType::Prg, vec![0x01, 0x08, 5, 6, 7]),
            f("DATA", FileType::Seq, big.clone()),
        ];
        let back = parse_lnx(&write_lnx(&l)).unwrap();
        assert_eq!(back[0].name, "PROG");
        assert_eq!(back[0].data, l[0].data);
        assert_eq!(back[1].name, "DATA");
        assert_eq!(back[1].file_type, FileType::Seq);
        assert_eq!(back[1].data, big);

        // LBR: names may contain spaces.
        let b = vec![
            f("MY FILE", FileType::Prg, vec![1, 2, 3, 4]),
            f("NOTES", FileType::Seq, vec![0x9; 10]),
        ];
        let back = parse_lbr(&write_lbr(&b)).unwrap();
        assert_eq!(back[0].name, "MY FILE");
        assert_eq!(back[0].data, vec![1, 2, 3, 4]);
        assert_eq!(back[1].name, "NOTES");
        assert_eq!(back[1].file_type, FileType::Seq);

        // P00: single file.
        let p = f("BOOT", FileType::Prg, vec![0x01, 0x08, 0xAA, 0xBB]);
        let back = parse_p00(&write_p00(&p)).unwrap();
        assert_eq!(back.name, "BOOT");
        assert_eq!(back.data, p.data);
    }

    #[test]
    fn parses_a_p00_container() {
        let mut p = b"C64File\0".to_vec();
        let mut name = b"MY PROG".to_vec();
        name.resize(16, 0); // NUL-padded name field
        p.extend_from_slice(&name);
        p.push(0); // reserved
        p.push(0); // rel record size
        let data = vec![0x01u8, 0x08, 0x2c, 0x08]; // load address + a bit
        p.extend_from_slice(&data);
        let f = parse_p00(&p).unwrap();
        assert_eq!(f.name, "MY PROG");
        assert_eq!(f.file_type, FileType::Prg);
        assert_eq!(f.data, data);
    }

    #[test]
    fn rejects_non_p00() {
        assert_eq!(parse_p00(b"not a pc64 file at all!!!!").err(), Some(Error::InvalidContainer));
        assert_eq!(parse_p00(b"C64File").err(), Some(Error::InvalidContainer)); // too short
    }

    fn build_lbr(entries: &[(&str, &str, &[u8])]) -> Vec<u8> {
        let mut dir = format!("DWB {} \r", entries.len()).into_bytes();
        for (name, typ, data) in entries {
            dir.extend_from_slice(name.as_bytes());
            dir.push(0x0D);
            dir.extend_from_slice(typ.as_bytes());
            dir.push(0x0D);
            dir.extend_from_slice(format!(" {} ", data.len()).as_bytes());
            dir.push(0x0D);
        }
        let mut out = dir;
        for (_, _, data) in entries {
            out.extend_from_slice(data);
        }
        out
    }

    #[test]
    fn parses_an_lbr_library() {
        let boot: Vec<u8> = vec![0x01, 0x08, 0x99, 0x00];
        let data: Vec<u8> = (0..500u32).map(|x| x as u8).collect();
        let lbr = build_lbr(&[
            ("BOOT", "P", &boot),
            ("MY DATA", "S", &data), // name with an embedded space
        ]);
        let files = parse_lbr(&lbr).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].name, "BOOT");
        assert_eq!(files[0].file_type, FileType::Prg);
        assert_eq!(files[0].data, boot);
        assert_eq!(files[1].name, "MY DATA");
        assert_eq!(files[1].file_type, FileType::Seq);
        assert_eq!(files[1].data, data);
    }

    #[test]
    fn rejects_non_lbr_and_truncated() {
        assert_eq!(parse_lbr(b"not a library").err(), Some(Error::InvalidContainer));
        // Directory promises a 999-byte file the data area can't satisfy.
        let bad = b"DWB 1 \rX\rP\r 999 \rshort".to_vec();
        assert_eq!(parse_lbr(&bad).err(), Some(Error::InvalidContainer));
    }

    /// The REL entry from the LyNX format's description: 42 blocks with
    /// its side sector, record length 254, its last block full.
    #[test]
    fn a_lynx_rel_entry_reads_past_its_side_sectors() {
        let mut lnx = b"\r 1  *LYNX XVII\r 2 \r".to_vec();
        lnx.extend(b"RELDATA\xA0\xA0\xA0\xA0\xA0\xA0\xA0\xA0\xA0\r 42 \rR\r 254 \r 255 \r");
        lnx.extend(b"AFTER\xA0\xA0\xA0\xA0\xA0\xA0\xA0\xA0\xA0\xA0\xA0\r 1 \rP\r 3 \r");
        lnx.resize(254, 0);
        let mut side = vec![0u8; 254];
        side[..2].copy_from_slice(&[0, 254]);
        lnx.extend(&side);
        let records: Vec<u8> = (0..41 * 254).map(|i| (i % 251) as u8).collect();
        lnx.extend(&records);
        lnx.extend([1, 8]);
        lnx.resize(lnx.len() + 252, 0);
        let files = parse_lnx(&lnx).unwrap();
        assert_eq!(files[0].file_type, FileType::Rel);
        assert_eq!(files[0].record_len, 254);
        assert_eq!(files[0].data, records);
        assert_eq!(files[1].data, [1, 8], "the next file starts after it");

        // Written back, it reads the same.
        let again = parse_lnx(&write_lnx(&files)).unwrap();
        assert_eq!(again, files);
    }

    #[test]
    fn an_r00_keeps_its_record_length() {
        let f = ImportFile {
            name: "ADDRESSES".into(),
            file_type: FileType::Rel,
            data: vec![7; 400],
            record_len: 40,
        };
        let r00 = write_p00(&f);
        assert_eq!(r00[25], 40);
        assert_eq!(crate::p00_record_length(&r00), Some(40));
        let back = parse_p00(&r00).unwrap();
        assert_eq!((back.record_len, back.data), (40, vec![7; 400]));
        // A P00 of a PRG has none.
        let p = write_p00(&ImportFile { record_len: 0, ..f });
        assert_eq!(crate::p00_record_length(&p), None);
    }

    #[test]
    fn a_big_rel_file_gets_a_side_sector_per_120_blocks_in_an_lnx() {
        let f = ImportFile {
            name: "BIG".into(),
            file_type: FileType::Rel,
            data: vec![3; 254 * 250],
            record_len: 254,
        };
        let lnx = write_lnx(std::slice::from_ref(&f));
        let text = String::from_utf8_lossy(&lnx);
        // 250 blocks of records and three side sectors.
        assert!(text.contains("\r253\rR\r254\r255\r"), "{text:.200}");
        assert_eq!(parse_lnx(&lnx).unwrap(), [f]);
    }
}
