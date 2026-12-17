//! Reader for **G64** images — the GCR bitstream-level 1541 format — by
//! decoding their tracks into a standard sector-level D64.
//!
//! A D64 stores already-decoded 256-byte sectors; a G64 stores the raw GCR
//! bitstream of each track exactly as it appears on the magnetic medium, sync
//! marks and all. That is what makes G64 able to represent copy protection, and
//! what makes it harder to read: every sector must be found by scanning the
//! bitstream for a sync, then GCR-decoded (each 5 recorded bits carry 4 data
//! bits) and checksum-verified.
//!
//! [`to_d64`] does exactly that for the standard 35-track layout: it walks the
//! track table, decodes every sector it can find and validate, and places it in
//! a 174848-byte D64 image. Sectors it cannot find or validate (including
//! deliberately corrupt protection tracks) are left as zero — a normal disk's
//! directory and files decode cleanly, which [`crate::Disk::load`] then reads
//! with the ordinary sector-level machinery. [`to_d64_with_errors`] also says
//! why each sector that didn't decode didn't, as the one-byte-per-block
//! error table a D64 can carry (`$01` for no error, `$02` for error 20 and
//! so on), which `Disk::load` keeps when there's an error in it.
//!
//! Every access into the image is bounds-checked and the track scan always
//! makes progress, so no malformed input can panic or loop forever.

use crate::error::{Error, Result};
use crate::geometry;

/// G64 signature for a 1541 image.
const MAGIC: &[u8; 8] = b"GCR-1541";
/// Tracks in the D64 this decoder targets.
const D64_TRACKS: u8 = 35;
/// Decoded sector payload size.
const SECTOR: usize = 256;
/// A sync is at least this many consecutive `1` bits (the 1541 detects 10).
const SYNC_BITS: usize = 10;
/// Header block id byte (GCR-decoded).
const HEADER_ID: u8 = 0x08;
/// Data block id byte (GCR-decoded).
const DATA_ID: u8 = 0x07;

/// Build the GCR 5-bit → 4-bit decode table (`0xFF` marks an invalid code).
const fn gcr_decode_table() -> [u8; 32] {
    let mut dec = [0xffu8; 32];
    let mut n = 0;
    while n < 16 {
        dec[GCR_CODES[n] as usize] = n as u8;
        n += 1;
    }
    dec
}

const GCR: [u8; 32] = gcr_decode_table();

/// A circular bit view over one track's GCR bytes (a physical track is a loop,
/// so a block may wrap past the end).
struct Bits<'a> {
    data: &'a [u8],
    nbits: usize,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Bits {
            data,
            nbits: data.len() * 8,
        }
    }

    /// The bit at `i`, counted MSB-first within each byte, wrapping at the end.
    #[inline]
    fn bit(&self, i: usize) -> u8 {
        let i = i % self.nbits;
        (self.data[i >> 3] >> (7 - (i & 7))) & 1
    }

    /// Decode `count` GCR bytes starting at bit `pos`. Returns the bytes and the
    /// bit position just past them, or `None` if any 5-bit code is invalid.
    fn gcr_bytes(&self, mut pos: usize, count: usize) -> Option<(Vec<u8>, usize)> {
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            let mut hi = 0u8;
            for _ in 0..5 {
                hi = (hi << 1) | self.bit(pos);
                pos += 1;
            }
            let mut lo = 0u8;
            for _ in 0..5 {
                lo = (lo << 1) | self.bit(pos);
                pos += 1;
            }
            let (h, l) = (GCR[hi as usize], GCR[lo as usize]);
            if h == 0xff || l == 0xff {
                return None;
            }
            out.push((h << 4) | l);
        }
        Some((out, pos))
    }
}

/// Error-table codes, as a D64's error table holds them.
const OK: u8 = 0x01;
/// 20: no header block for the sector.
const NO_HEADER: u8 = 0x02;
/// 21: no sync mark on the track (or the track isn't in the image).
const NO_SYNC: u8 = 0x03;
/// 22: a header, but no data block after it.
const NO_DATA: u8 = 0x04;
/// 23: a data block whose checksum is wrong.
const DATA_CHECKSUM: u8 = 0x05;
/// 27: a header for the sector whose checksum is wrong.
const HEADER_CHECKSUM: u8 = 0x09;

/// How good a sector's outcome is, to keep the best of several tries (a
/// track can hold a sector twice).
fn rank(code: u8) -> u8 {
    match code {
        OK => 5,
        DATA_CHECKSUM => 4,
        NO_DATA => 3,
        HEADER_CHECKSUM => 2,
        NO_HEADER => 1,
        _ => 0,
    }
}

/// What a G64 or NIB decodes to: the D64, its error table, and what the D64
/// can't show.
pub type Decoded = (Vec<u8>, Vec<u8>, G64Extras);

/// What a G64 or NIB holds that the D64 made from it can't show, each a
/// thing copy protection uses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct G64Extras {
    /// Sectors a track holds more than once, as (track, sector, copies that
    /// decode). The first copy from the start of the track is the one read.
    pub duplicates: Vec<(u8, u8, usize)>,
    /// Tracks past 35 with sync marks on them, as (track, sectors on it that
    /// decode, numbered as a 1541's tracks 31-35 are).
    pub extra_tracks: Vec<(u8, usize)>,
    /// Half tracks (between two whole ones) with sync marks on them, by the
    /// whole track below: 18 for track 18.5.
    pub half_tracks: Vec<u8>,
}

impl G64Extras {
    /// Whether there's nothing to say.
    pub fn is_empty(&self) -> bool {
        self.duplicates.is_empty() && self.extra_tracks.is_empty() && self.half_tracks.is_empty()
    }
}

/// Decode a G64 image into a 35-track D64 (174848 bytes).
///
/// Only version-0 1541 images are handled. Tracks and sectors that cannot be
/// found and checksum-validated are left zero rather than reported as errors,
/// so a protected disk still yields everything readable on it.
pub fn to_d64(bytes: &[u8]) -> Result<Vec<u8>> {
    to_d64_with_errors(bytes).map(|(d64, _)| d64)
}

/// [`to_d64`], and the D64 error table for it: a byte per block, in the
/// image's block order, `$01` where the sector decoded, else the code for
/// why not (`$02` no header, error 20; `$03` no sync, 21; `$04` no data
/// block, 22; `$05` data checksum, 23; `$09` header checksum, 27).
pub fn to_d64_with_errors(bytes: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    to_d64_with_extras(bytes).map(|(d64, errors, _)| (d64, errors))
}

/// [`to_d64_with_errors`], and what else the G64 holds: sectors held twice,
/// tracks past 35 and half tracks ([`G64Extras`]).
pub fn to_d64_with_extras(bytes: &[u8]) -> Result<Decoded> {
    if bytes.len() < 12 || &bytes[..8] != MAGIC {
        return Err(Error::InvalidContainer);
    }
    if bytes[8] != 0 {
        return Err(Error::InvalidContainer); // only version 0
    }
    let num_entries = bytes[9] as usize;
    // Half-track images (the usual 84-entry form) step two entries per track;
    // whole-track images step one.
    let stride = if num_entries > 42 { 2 } else { 1 };

    // Each entry's GCR bytes, if it has any.
    Ok(decode_tracks(|half| {
        let entry = match stride {
            2 => half - 2,
            _ if half % 2 == 0 => half / 2 - 1,
            _ => return None,
        };
        if entry >= num_entries {
            return None;
        }
        let tpos = 12 + entry * 4;
        let ob = bytes.get(tpos..tpos + 4)?;
        let off = u32::from_le_bytes([ob[0], ob[1], ob[2], ob[3]]) as usize;
        if off == 0 {
            return None; // track not present in the image
        }
        let lb = bytes.get(off..off + 2)?;
        let gcr_len = u16::from_le_bytes([lb[0], lb[1]]) as usize;
        bytes
            .get(off + 2..off + 2 + gcr_len)
            .filter(|t| t.len() >= 2)
    }))
}

/// Decode a disk from its tracks' GCR bytes. `track_at` gives one turn of a
/// track by its number in half tracks, as the drive counts them: 2 for track
/// 1, 3 for 1.5, 4 for 2.
pub(crate) fn decode_tracks<'a>(track_at: impl Fn(usize) -> Option<&'a [u8]>) -> Decoded {
    let mut d64 = vec![0u8; geometry::total_blocks(D64_TRACKS) as usize * SECTOR];
    let mut errors = vec![NO_SYNC; geometry::total_blocks(D64_TRACKS) as usize];
    let mut extras = G64Extras::default();
    for t in 1..=D64_TRACKS {
        if let Some(track) = track_at(usize::from(t) * 2) {
            let copies = decode_track(track, t, &mut d64, &mut errors);
            for (sec, &n) in copies.iter().enumerate() {
                if n > 1 {
                    extras.duplicates.push((t, sec as u8, n));
                }
            }
        }
    }
    // Past track 35 (as far as 42), sectors numbered as tracks 31-35 are.
    for t in D64_TRACKS + 1..=42 {
        let Some(track) = track_at(usize::from(t) * 2) else {
            continue;
        };
        if has_sync(track) {
            extras.extra_tracks.push((t, count_sectors(track, t)));
        }
    }
    for t in 1..=41u8 {
        if track_at(usize::from(t) * 2 + 1).is_some_and(has_sync) {
            extras.half_tracks.push(t);
        }
    }
    (d64, errors, extras)
}

/// Whether a track has a sync mark: something written on it.
fn has_sync(gcr: &[u8]) -> bool {
    let bits = Bits::new(gcr);
    let mut run = 0;
    // Once round, plus a sync's length to catch one across the seam.
    for i in 0..bits.nbits + SYNC_BITS {
        run = if bits.bit(i) == 1 { run + 1 } else { 0 };
        if run >= SYNC_BITS {
            return true;
        }
    }
    false
}

/// How many different sectors of a track past 35 decode, numbered as a
/// 1541's last zone is (17 sectors).
fn count_sectors(gcr: &[u8], track: u8) -> usize {
    const SPT: u8 = 17;
    let mut d64 = vec![0u8; usize::from(SPT) * SECTOR];
    let mut errors = vec![NO_SYNC; usize::from(SPT)];
    scan_track(gcr, track, SPT, &mut d64, &mut errors);
    errors.iter().filter(|&&e| e == OK).count()
}

/// Scan one of tracks 1-35, decoding each `header, data` sector pair into
/// `d64`. Returns how many copies of each sector decoded.
fn decode_track(gcr: &[u8], track: u8, d64: &mut [u8], errors: &mut [u8]) -> Vec<usize> {
    let Some(spt) = geometry::sectors_per_track(track, D64_TRACKS) else {
        return Vec::new();
    };
    // The track's sectors in the image and the error table.
    let Some(first) = geometry::ts_to_offset(track, 0, D64_TRACKS)
        .ok()
        .map(|o| o / SECTOR)
    else {
        return Vec::new();
    };
    let end = first + usize::from(spt);
    let (Some(image), Some(table)) = (
        d64.get_mut(first * SECTOR..end * SECTOR),
        errors.get_mut(first..end),
    ) else {
        return Vec::new();
    };
    scan_track(gcr, track, spt, image, table)
}

/// Scan a track's GCR bitstream for sectors `0..spt` of `track`: each one
/// that decodes goes into `image` (the track's sectors, in order), and
/// `errors` (one per sector) gets the best outcome seen. Returns how many
/// copies of each sector decoded.
fn scan_track(gcr: &[u8], track: u8, spt: u8, d64: &mut [u8], errors: &mut [u8]) -> Vec<usize> {
    let mut copies = vec![0usize; usize::from(spt)];
    let bits = Bits::new(gcr);
    let n = bits.nbits;
    // Keep the best outcome for a sector.
    let note = |errors: &mut [u8], sec: u8, code: u8| {
        if let Some(e) = errors.get_mut(usize::from(sec)) {
            if rank(code) > rank(*e) {
                *e = code;
            }
        }
    };
    let mut synced = false;

    // The sector a data block belongs to is announced by the header that
    // immediately precedes it.
    let mut pending: Option<u8> = None;
    let mut i = 0usize;
    while i < n {
        if bits.bit(i) == 0 {
            i += 1;
            continue;
        }
        // Measure the run of 1-bits starting here.
        let mut run = 0usize;
        while run < n && bits.bit(i + run) == 1 {
            run += 1;
        }
        let block_start = i + run; // first bit after the sync
        i = block_start.max(i + 1); // always advance past this run

        if run < SYNC_BITS {
            continue;
        }
        if !synced {
            // A sync mark: every sector is at least missing its header now,
            // not its sync.
            synced = true;
            for sec in 0..spt {
                note(errors, sec, NO_HEADER);
            }
        }

        // Peek the block id by decoding its first GCR byte.
        let Some((head, _)) = bits.gcr_bytes(block_start, 1) else {
            pending = None;
            continue;
        };
        match head[0] {
            HEADER_ID => {
                if let Some((blk, _)) = bits.gcr_bytes(block_start, 8) {
                    let (csum, sec, trk, id2, id1) = (blk[1], blk[2], blk[3], blk[4], blk[5]);
                    pending = if (sec ^ trk ^ id2 ^ id1) == csum && trk == track && sec < spt {
                        note(errors, sec, NO_DATA);
                        Some(sec)
                    } else {
                        if trk == track && sec < spt {
                            note(errors, sec, HEADER_CHECKSUM);
                        }
                        None
                    };
                }
            }
            DATA_ID => {
                if let Some(sec) = pending.take() {
                    // 1 id + 256 data + 1 checksum + 2 trailing = 260 bytes.
                    if let Some((blk, _)) = bits.gcr_bytes(block_start, 260) {
                        let mut cs = 0u8;
                        for &b in &blk[1..257] {
                            cs ^= b;
                        }
                        // A track can hold a sector twice, with different
                        // data (a copy protection trick): the first one
                        // from the start of the track counts, as in VICE.
                        let first_copy = errors.get(usize::from(sec)) != Some(&OK);
                        if cs == blk[257] {
                            copies[usize::from(sec)] += 1;
                        }
                        if cs == blk[257] && first_copy {
                            let o = usize::from(sec) * SECTOR;
                            if let Some(dst) = d64.get_mut(o..o + SECTOR) {
                                dst.copy_from_slice(&blk[1..257]);
                                note(errors, sec, OK);
                            }
                        } else if cs != blk[257] {
                            note(errors, sec, DATA_CHECKSUM);
                        }
                    }
                }
            }
            // A drive takes the first block after a header for its data, so
            // one that's neither kind leaves the sector without any.
            _ => pending = None,
        }
    }
    copies
}

/// The 4-bit nibble value → 5-bit GCR code table.
const GCR_CODES: [u8; 16] = [
    0x0a, 0x0b, 0x12, 0x13, 0x0e, 0x0f, 0x16, 0x17, 0x09, 0x19, 0x1a, 0x1b, 0x0d, 0x1d, 0x1e, 0x15,
];

/// The half tracks a G64 lists, and the most bytes one of them has room for:
/// what VICE writes, so everything that reads G64s takes them.
const G64_ENTRIES: usize = 84;
const G64_TRACK_ROOM: usize = 7928;
/// The byte between blocks, which can't be taken for a sync.
const GAP: u8 = 0x55;
/// A sync mark as a 1541 writes it, and the gap after a header.
const SYNC: [u8; 5] = [0xFF; 5];
const HEADER_GAP: usize = 9;
/// A sector's bytes on the disk without the gap after it: two syncs, the
/// header (8 bytes as GCR), its gap, and the data block (260 bytes as GCR).
const SECTOR_ON_DISK: usize = 5 + 10 + HEADER_GAP + 5 + 325;

/// Add `bytes` as GCR: every 4 bytes become 5.
fn push_gcr(out: &mut Vec<u8>, bytes: &[u8]) {
    for four in bytes.chunks(4) {
        let mut bits = 0u64;
        for i in 0..4 {
            let b = usize::from(four.get(i).copied().unwrap_or(0));
            bits = bits << 10
                | u64::from(GCR_CODES[b >> 4]) << 5
                | u64::from(GCR_CODES[b & 15]);
        }
        out.extend_from_slice(&bits.to_be_bytes()[3..]);
    }
}

/// How fast a 1541 writes a track (its zone, 3 the fastest), and how many
/// bytes that puts on it at 300 turns a minute.
fn speed(track: u8) -> (u8, usize) {
    match track {
        0..=17 => (3, 7692),
        18..=24 => (2, 7142),
        25..=30 => (1, 6666),
        _ => (0, 6250),
    }
}

/// Write a 1541 disk as a G64: every sector as the drive would have written
/// it, tracks past 35 included. A bad sector in the disk's error table is
/// written so that a drive reading it gives the same error: no header (20),
/// no sync on the track (21, when the whole track has it; a single sector
/// reads as 20), no data block (22), a wrong data (23) or header (27)
/// checksum, or another disk's ID (29). Data that isn't GCR (24) gets a
/// wrong checksum as well: a 1541 doesn't check its GCR, so it says 23.
///
/// Only for 1541 disks: [`Error::UnsupportedGeometry`] for others.
pub fn from_disk(disk: &crate::Disk) -> Result<Vec<u8>> {
    let geometry::Geometry::Cbm1541 { tracks } = disk.geometry() else {
        return Err(Error::UnsupportedGeometry);
    };
    let bam = disk.block(geometry::DIRECTORY_TRACK, 0)?;
    let id = [bam[0xA2], bam[0xA3]];
    let errors = disk.error_table();

    let tables = 12 + G64_ENTRIES * 8;
    let mut out = MAGIC.to_vec();
    out.extend([0, G64_ENTRIES as u8]);
    out.extend((G64_TRACK_ROOM as u16).to_le_bytes());
    out.resize(tables, 0);
    let mut block = 0;
    for t in 1..=tracks {
        let sectors = disk.geometry().sector_count(t).unwrap_or(0) as u8;
        let codes: Vec<u8> = (0..usize::from(sectors))
            .map(|s| errors.and_then(|e| e.get(block + s)).copied().unwrap_or(OK))
            .collect();
        block += usize::from(sectors);
        let (zone, capacity) = speed(t);
        let mut track = Vec::with_capacity(capacity);
        // A track with no sync at all has nothing on it a drive can find.
        if !codes.iter().all(|&c| c == NO_SYNC) {
            let gap = capacity / usize::from(sectors).max(1) - SECTOR_ON_DISK;
            for s in 0..sectors {
                push_sector(&mut track, t, s, id, disk.block(t, s)?, codes[usize::from(s)]);
                track.resize(track.len() + gap, GAP);
            }
        }
        track.resize(capacity, GAP);

        // Whole tracks are every other entry; the speeds follow the offsets.
        let entry = 12 + (usize::from(t) - 1) * 8;
        let at = out.len() as u32;
        out[entry..entry + 4].copy_from_slice(&at.to_le_bytes());
        out[entry + G64_ENTRIES * 4] = zone;
        out.extend((capacity as u16).to_le_bytes());
        out.extend(&track);
        out.resize(at as usize + 2 + G64_TRACK_ROOM, 0);
    }
    Ok(out)
}

/// Add one sector as a 1541 writes it, or with the fault `code` stands for.
fn push_sector(out: &mut Vec<u8>, track: u8, sector: u8, id: [u8; 2], data: &[u8], code: u8) {
    /// 24: data that isn't GCR.
    const BAD_GCR: u8 = 0x06;
    /// 29: the header has another disk's ID.
    const OTHER_ID: u8 = 0x0B;
    let [mut id1, mut id2] = id;
    if code == OTHER_ID {
        (id1, id2) = (!id1, !id2);
    }
    let mut checksum = sector ^ track ^ id2 ^ id1;
    if code == HEADER_CHECKSUM {
        checksum = !checksum;
    }
    // A block that starts with another number is one the drive passes over.
    let header_id = if matches!(code, NO_HEADER | NO_SYNC) {
        0
    } else {
        HEADER_ID
    };
    out.extend(SYNC);
    push_gcr(
        out,
        &[header_id, checksum, sector, track, id2, id1, 0x0F, 0x0F],
    );
    out.extend([GAP; HEADER_GAP]);
    out.extend(SYNC);
    let mut block = vec![if code == NO_DATA { 0 } else { DATA_ID }];
    block.extend_from_slice(data);
    let mut checksum = data.iter().fold(0, |a, b| a ^ b);
    if code == DATA_CHECKSUM {
        checksum = !checksum;
    } else if code == BAD_GCR {
        // The bad bytes all decode alike, so a drive that takes them as
        // they come finds them adding nothing to the checksum.
        checksum = !data[127..131].iter().fold(checksum, |a, b| a ^ b);
    }
    block.extend([checksum, 0, 0]);
    let start = out.len();
    push_gcr(out, &block);
    if code == BAD_GCR {
        // Four bytes of 10100, which no nibble has. It has no run of 0 bits
        // long enough for a drive to see noise there, so it always reads
        // the same.
        out[start + 160..start + 165].copy_from_slice(&[0xA5, 0x29, 0x4A, 0x52, 0x94]);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// GCR-encode bytes: each 4 bits become the 5-bit code a 1541 writes.
    fn gcr(bytes: &[u8]) -> Vec<bool> {
        const ENC: [u8; 16] = [
            0x0a, 0x0b, 0x12, 0x13, 0x0e, 0x0f, 0x16, 0x17, 0x09, 0x19, 0x1a, 0x1b, 0x0d, 0x1d,
            0x1e, 0x15,
        ];
        let mut bits = Vec::new();
        for &b in bytes {
            for nib in [b >> 4, b & 15] {
                let code = ENC[usize::from(nib)];
                bits.extend((0..5).rev().map(|i| code >> i & 1 == 1));
            }
        }
        bits
    }

    /// A track's GCR bytes holding `sectors` (sector number and its data),
    /// each a sync, header, gap, sync and data block, as a 1541 writes them.
    pub(crate) fn track(track: u8, sectors: &[(u8, [u8; 256])]) -> Vec<u8> {
        let (id1, id2) = (b'A', b'B');
        let mut bits: Vec<bool> = Vec::new();
        let sync = |bits: &mut Vec<bool>| bits.extend([true; 40]);
        for (sec, data) in sectors {
            sync(&mut bits);
            let csum = sec ^ track ^ id2 ^ id1;
            bits.extend(gcr(&[HEADER_ID, csum, *sec, track, id2, id1, 0x0F, 0x0F]));
            bits.extend(gcr(&[0x55; 9]));
            sync(&mut bits);
            let mut block = vec![DATA_ID];
            block.extend_from_slice(data);
            block.push(data.iter().fold(0, |a, b| a ^ b));
            block.extend([0, 0]);
            bits.extend(gcr(&block));
            bits.extend(gcr(&[0x55; 8]));
        }
        bits.resize(bits.len().div_ceil(8) * 8 + 64, false);
        bits.chunks(8)
            .map(|c| c.iter().fold(0u8, |a, &b| a << 1 | u8::from(b)))
            .collect()
    }

    /// A G64 of 84 half-track entries, `tracks` at their entries (`(entry,
    /// GCR bytes)`; whole track t is entry `2 * (t - 1)`).
    pub(crate) fn g64(tracks: &[(usize, Vec<u8>)]) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend([0, 84, 0x40, 0x1F]);
        let table = out.len();
        out.resize(table + 84 * 8, 0);
        for (entry, gcr) in tracks {
            let at = out.len() as u32;
            out[table + entry * 4..table + entry * 4 + 4].copy_from_slice(&at.to_le_bytes());
            out.extend((gcr.len() as u16).to_le_bytes());
            out.extend(gcr);
        }
        out
    }

    #[test]
    fn what_a_d64_cant_hold_is_reported() {
        let a = [0xAA; 256];
        let b = [0xBB; 256];
        let c = [0xCC; 256];
        let img = g64(&[
            // Track 1: sector 0 twice, with different data; sector 1 once.
            (0, track(1, &[(0, a), (1, c), (0, b)])),
            // Track 36: three sectors.
            (70, track(36, &[(0, a), (1, a), (16, a)])),
            // Track 37: written over, but nothing reads.
            (72, vec![0xFF; 40].into_iter().chain([0x55; 6000]).collect()),
            // Track 38: present, never written (no sync).
            (74, vec![0x55; 6000]),
            // Half track 18.5 has something on it.
            (35, track(18, &[(2, c)])),
        ]);
        let (d64, errors, x) = to_d64_with_extras(&img).unwrap();
        assert_eq!(x.duplicates, [(1, 0, 2)]);
        assert_eq!(&d64[..256], &a, "the first copy is read");
        assert_eq!(&d64[256..512], &c);
        assert_eq!((errors[0], errors[1]), (OK, OK));
        assert_eq!(x.extra_tracks, [(36, 3), (37, 0)]);
        assert_eq!(x.half_tracks, [18]);
        assert!(!x.is_empty());

        // The disk keeps it, and the health report says so.
        let disk = crate::Disk::load(img).unwrap();
        assert_eq!(disk.g64_extras(), Some(&x));
        let r = disk.health();
        let check = |t: &str| r.checks.iter().find(|c| c.title == t).unwrap();
        assert_eq!(
            check("Sectors held twice").details,
            ["track 1, sector 0: 2 copies"]
        );
        assert_eq!(
            check("Tracks 36-40").details,
            [
                "track 36: 3 sectors read",
                "track 37: written, but no sector on it reads"
            ]
        );
        assert_eq!(
            check("Half tracks").summary,
            "the G64 has something on half track 18.5"
        );
        for sign in ["tracks 36, 37", "held more than once", "half track 18.5"] {
            assert!(r.protection.iter().any(|p| p.contains(sign)), "{sign}");
        }
    }

    #[test]
    fn a_plain_g64_has_nothing_extra() {
        let (_, _, x) = to_d64_with_extras(&g64(&[(0, track(1, &[(0, [1; 256])]))])).unwrap();
        assert!(x.is_empty());
        // A D64 has no G64 report at all.
        assert!(crate::Disk::format("X", "01").g64_extras().is_none());
    }

    /// A 35- or 40-track disk with every block different, and its errors.
    fn disk_with(tracks: u8, errors: &[(usize, u8)]) -> crate::Disk {
        let blocks = geometry::total_blocks(tracks) as usize;
        let mut bytes: Vec<u8> = (0..blocks * SECTOR)
            .map(|i| (i as u32).wrapping_mul(2_654_435_761).to_be_bytes()[0])
            .collect();
        let bam = geometry::ts_to_offset(18, 0, tracks).unwrap();
        bytes[bam + 0xA2..bam + 0xA4].copy_from_slice(b"G6");
        if !errors.is_empty() {
            let mut table = vec![OK; blocks];
            for &(i, code) in errors {
                table[i] = code;
            }
            bytes.extend(table);
        }
        crate::Disk::load(bytes).unwrap()
    }

    #[test]
    fn a_disk_written_as_a_g64_reads_back_the_same() {
        let disk = disk_with(35, &[]);
        let g64 = from_disk(&disk).unwrap();
        let (d64, errors, extras) = to_d64_with_extras(&g64).unwrap();
        assert!(d64 == disk.image_bytes());
        assert!(errors.iter().all(|&e| e == OK));
        assert!(extras.is_empty(), "{extras:?}");
        // 35 tracks of the room VICE gives each, after the tables.
        assert_eq!(g64.len(), 12 + 84 * 8 + 35 * (2 + 7928));

        // Tracks past 35 are there, though a D64 made from it ends at 35.
        let forty = from_disk(&disk_with(40, &[])).unwrap();
        let (d64, _, extras) = to_d64_with_extras(&forty).unwrap();
        assert!(d64 == disk_with(40, &[]).image_bytes()[..d64.len()]);
        assert_eq!(
            extras.extra_tracks,
            [(36, 17), (37, 17), (38, 17), (39, 17), (40, 17)]
        );
        assert_eq!(
            from_disk(&crate::Disk::format_d81("X", "01")),
            Err(Error::UnsupportedGeometry)
        );
    }

    #[test]
    fn bad_sectors_stay_bad_in_the_same_way() {
        let mut errors = vec![
            (0, NO_HEADER),
            (1, NO_DATA),
            (2, DATA_CHECKSUM),
            (3, HEADER_CHECKSUM),
            // The sector after a bad one is still found.
            (30, NO_DATA),
        ];
        // Track 3 (blocks 42-62) has no sync at all.
        errors.extend((42..63).map(|i| (i, NO_SYNC)));
        let disk = disk_with(35, &errors);
        let (d64, read, _) = to_d64_with_extras(&from_disk(&disk).unwrap()).unwrap();
        let table = disk.error_table().unwrap();
        assert_eq!(read, table);
        for i in (0..683).filter(|&i| table[i] == OK) {
            let at = i * SECTOR..(i + 1) * SECTOR;
            assert!(d64[at.clone()] == disk.image_bytes()[at], "block {i}");
        }
        // A sector with no data block doesn't take the next one's, when that
        // one's header is gone (or its block isn't GCR).
        for next in [NO_HEADER, NO_SYNC] {
            let disk = disk_with(35, &[(8, NO_DATA), (9, next)]);
            let (_, read, _) = to_d64_with_extras(&from_disk(&disk).unwrap()).unwrap();
            assert_eq!((read[8], read[9]), (NO_DATA, NO_HEADER));
        }
        // Error 24 (not GCR) leaves nothing to read; 29 (another ID) is only
        // seen by a drive, which knows the ID it wants.
        let disk = disk_with(35, &[(5, 0x06), (6, 0x0B)]);
        let (_, read, _) = to_d64_with_extras(&from_disk(&disk).unwrap()).unwrap();
        assert_ne!(read[5], OK);
        assert_eq!(read[6], OK);
        assert_eq!(read.iter().filter(|&&e| e != OK).count(), 1);
    }

    #[test]
    fn rejects_non_g64() {
        assert_eq!(to_d64(b"not a g64 image").err(), Some(Error::InvalidContainer));
        assert_eq!(to_d64(&[]).err(), Some(Error::InvalidContainer));
    }

    #[test]
    fn rejects_bad_version() {
        let mut b = MAGIC.to_vec();
        b.push(9); // version 9
        b.extend_from_slice(&[84, 0xf8, 0x1e]);
        assert_eq!(to_d64(&b).err(), Some(Error::InvalidContainer));
    }

    #[test]
    fn empty_track_table_yields_blank_d64() {
        // Valid header, 84 entries all zero (no tracks present).
        let mut b = MAGIC.to_vec();
        b.push(0); // version
        b.push(84); // entries
        b.extend_from_slice(&[0xf8, 0x1e]); // max track size
        b.extend_from_slice(&vec![0u8; 84 * 4 * 2]); // offset + speed tables
        let (d64, errors) = to_d64_with_errors(&b).unwrap();
        assert_eq!(d64.len(), 174848);
        assert!(d64.iter().all(|&x| x == 0));
        // No track, so no sync mark anywhere: error 21 on every block.
        assert_eq!(errors.len(), 683);
        assert!(errors.iter().all(|&e| e == NO_SYNC));
    }

    #[test]
    fn gcr_table_is_complete() {
        // All 16 nibbles are represented exactly once; others are invalid.
        let valid = GCR.iter().filter(|&&x| x != 0xff).count();
        assert_eq!(valid, 16);
    }
}
