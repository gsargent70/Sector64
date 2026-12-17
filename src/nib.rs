//! Reader for **NIB** and **NBZ** images: what nibtools' `nibread` makes of
//! a 1541 disk, the raw bytes the drive's head read from each track.
//!
//! A NIB is a 256-byte header (`MNIB-1541-RAW`, a version, a half-track
//! flag, then two bytes a track: its number in half tracks, 2 for track 1,
//! and its density) followed by 8192 bytes for each of those tracks. The
//! disk turns a little more than once in that time, so the end of a track's
//! bytes repeats its beginning. An NBZ is a NIB packed with a small LZ77
//! scheme.
//!
//! The tracks are GCR like a [`G64`](crate::g64)'s, and decode the same way
//! once the repeated part is cut off ([`one_turn`]). Every access is
//! bounds-checked, so no malformed file can panic.

use crate::error::{Error, Result};
use crate::g64::{self, Decoded};

/// How a NIB starts.
const MAGIC: &[u8; 13] = b"MNIB-1541-RAW";
/// The header's length.
const HEADER: usize = 0x100;
/// Where its track list starts.
const TRACK_LIST: usize = 0x10;
/// The bytes held of each track.
const TRACK: usize = 0x2000;
/// The most tracks a disk has, half tracks counted.
const MAX_TRACKS: usize = 84;
/// Fewer bytes than any track holds in one turn: the slowest density is
/// about 6250 at 300 rpm, and a drive isn't a fifth too fast.
const SHORTEST_TURN: usize = 5000;

/// Whether `bytes` are a NIB, packed (NBZ) or not.
pub fn is_nib(bytes: &[u8]) -> bool {
    // An NBZ is the byte that marks a repeat, then the NIB's own first
    // bytes: nothing in the signature repeats enough to be packed.
    bytes.starts_with(MAGIC) || bytes.get(1..).is_some_and(|b| b.starts_with(MAGIC))
}

/// The NIB in `bytes`, unpacked if it's an NBZ.
pub fn unpacked(bytes: &[u8]) -> Result<Vec<u8>> {
    if bytes.starts_with(MAGIC) {
        return Ok(bytes.to_vec());
    }
    if !is_nib(bytes) {
        return Err(Error::InvalidContainer);
    }
    let nib = unpack(bytes).ok_or(Error::InvalidContainer)?;
    if !nib.starts_with(MAGIC) {
        return Err(Error::InvalidContainer);
    }
    Ok(nib)
}

/// Decode a NIB or NBZ into a D64, its error table, and what else the NIB
/// holds, as [`g64::to_d64_with_extras`] does for a G64.
pub fn to_d64_with_extras(bytes: &[u8]) -> Result<Decoded> {
    let nib = unpacked(bytes)?;
    // The track each 8192 bytes after the header is, in half tracks.
    let tracks: Vec<u8> = nib
        .get(TRACK_LIST..HEADER)
        .ok_or(Error::InvalidContainer)?
        .chunks_exact(2)
        .map(|entry| entry[0])
        .take_while(|&t| t != 0)
        .collect();
    // An NB2 has the same signature, but sixteen reads of every track.
    if tracks.is_empty() || nib.len() > HEADER + tracks.len() * TRACK {
        return Err(Error::InvalidContainer);
    }
    Ok(g64::decode_tracks(|half| {
        let i = tracks.iter().position(|&t| usize::from(t) == half)?;
        let at = HEADER + i * TRACK;
        nib.get(at..at + TRACK).map(one_turn)
    }))
}

/// Cut what `nibread` read of a track to one turn of the disk: from a
/// header to the same header come round again. A track where none does
/// (nothing on it, or nothing a 1541 wrote) is kept whole.
fn one_turn(track: &[u8]) -> &[u8] {
    /// Enough bytes of a block to know it by: a whole header.
    const KEY: usize = 10;
    /// The first GCR byte of a header.
    const HEADER_START: u8 = 0x52;
    // The drive lines its bytes up after each sync mark, so a block starts
    // at the first byte that isn't $FF after one that is. What's kept is
    // where its sync starts too, as that's where the turn is cut.
    let mut blocks: Vec<(usize, usize)> = Vec::new();
    let mut sync = None;
    for (i, &b) in track.iter().enumerate() {
        match (b, sync) {
            (0xFF, None) => sync = Some(i),
            (0xFF, Some(_)) => {}
            (_, Some(start)) => {
                if i + KEY <= track.len() {
                    blocks.push((start, i));
                }
                sync = None;
            }
            _ => {}
        }
    }
    let same = |a: usize, b: usize| track[a..a + KEY] == track[b..b + KEY];
    for (i, &(start, at)) in blocks.iter().enumerate() {
        if track[at] != HEADER_START {
            continue;
        }
        let again = (i + 1..blocks.len()).find(|&j| {
            // The same header, and the same block after it: a header alone
            // could be one the track holds twice on purpose.
            blocks[j].1 - at >= SHORTEST_TURN
                && same(at, blocks[j].1)
                && match (blocks.get(i + 1), blocks.get(j + 1)) {
                    (Some(a), Some(b)) => same(a.1, b.1),
                    _ => false,
                }
        });
        if let Some(j) = again {
            return &track[start..blocks[j].0];
        }
    }
    track
}

/// Unpack an NBZ: the first byte is the marker. Any other byte stands for
/// itself; the marker and a 0 is the marker itself; the marker, a length and
/// a distance repeat what came that many bytes before.
fn unpack(packed: &[u8]) -> Option<Vec<u8>> {
    /// The biggest NIB there can be.
    const MOST: usize = HEADER + MAX_TRACKS * TRACK;
    let (&marker, rest) = packed.split_first()?;
    let mut bytes = rest.iter().copied();
    let mut out: Vec<u8> = Vec::new();
    while let Some(b) = bytes.next() {
        if b != marker {
            out.push(b);
        } else {
            let length = number(&mut bytes)?;
            if length == 0 {
                out.push(marker);
            } else {
                let from = out.len().checked_sub(number(&mut bytes)?)?;
                if from == out.len() || length > MOST {
                    return None;
                }
                // Byte by byte: a repeat can run into what it's writing.
                for i in from..from + length {
                    out.push(*out.get(i)?);
                }
            }
        }
        if out.len() > MOST {
            return None;
        }
    }
    Some(out)
}

/// A number in an NBZ: seven bits a byte, the highest first, with the top
/// bit set on all but the last.
fn number(bytes: &mut impl Iterator<Item = u8>) -> Option<usize> {
    let mut n = 0usize;
    // Four bytes hold far more than any length or distance here.
    for _ in 0..4 {
        let b = bytes.next()?;
        n = n << 7 | usize::from(b & 0x7F);
        if b & 0x80 == 0 {
            return Some(n);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::g64::tests::track;

    /// A NIB of `tracks` (number in half tracks, one turn of GCR), each
    /// read from `start` bytes in until 8192 bytes are full.
    fn nib(tracks: &[(u8, Vec<u8>)], start: usize) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend([3, 0, 0]);
        for (t, _) in tracks {
            out.extend([*t, 3]);
        }
        out.resize(HEADER, 0);
        for (_, gcr) in tracks {
            out.extend(gcr.iter().cycle().skip(start).take(TRACK));
        }
        out
    }

    /// One turn of a track with all its sectors, each block lined up with
    /// a byte after its sync, as the drive reads them.
    fn full_track(t: u8, sectors: u8) -> Vec<u8> {
        (0..sectors)
            .flat_map(|s| track(t, &[(s, [s ^ t; 256])]))
            .collect()
    }

    /// Pack as little as the format allows: repeats of at least 8.
    fn nbz(nib: &[u8], marker: u8) -> Vec<u8> {
        fn number(out: &mut Vec<u8>, n: usize) {
            let mut digits = vec![(n & 0x7F) as u8];
            let mut n = n >> 7;
            while n > 0 {
                digits.push((n & 0x7F) as u8 | 0x80);
                n >>= 7;
            }
            out.extend(digits.iter().rev());
        }
        let mut out = vec![marker];
        let mut i = 0;
        while i < nib.len() {
            let run = nib[i..].iter().take_while(|&&b| b == nib[i]).count();
            if run > 8 {
                // The byte, then a repeat that runs into itself.
                if nib[i] == marker {
                    out.extend([marker, 0]);
                } else {
                    out.push(nib[i]);
                }
                out.push(marker);
                number(&mut out, run - 1);
                number(&mut out, 1);
                i += run;
            } else {
                if nib[i] == marker {
                    out.extend([marker, 0]);
                } else {
                    out.push(nib[i]);
                }
                i += 1;
            }
        }
        out
    }

    #[test]
    fn a_track_is_cut_to_one_turn_wherever_the_read_started() {
        // A sector fewer than a real track: these are a little longer.
        let turn = full_track(1, 20);
        assert!((SHORTEST_TURN..TRACK - 500).contains(&turn.len()));
        for start in [0, 1, 7, 100, 355, 3000, turn.len() - 1] {
            let img = nib(&[(2, turn.clone())], start);
            let (d64, errors, extras) = to_d64_with_extras(&img).unwrap();
            for s in 0..20usize {
                assert_eq!(errors[s], 1, "started at {start}, sector {s}");
                assert!(d64[s * 256..s * 256 + 256]
                    .iter()
                    .all(|&b| b == s as u8 ^ 1));
            }
            assert!(extras.is_empty(), "started at {start}: {extras:?}");
            // Track 2 isn't in the image: no sync.
            assert_eq!(errors[21], 3);
        }
    }

    #[test]
    fn what_a_g64_reports_a_nib_does_too() {
        // Sector 3 twice, as Epyx's protection has it, half track 18.5, and
        // a track past 35.
        let mut twice = full_track(13, 19);
        twice.extend(track(13, &[(3, [0xEE; 256])]));
        let img = nib(
            &[
                (26, twice),
                (37, full_track(18, 19)),
                (72, full_track(36, 17)),
            ],
            500,
        );
        let (_, _, x) = to_d64_with_extras(&img).unwrap();
        assert_eq!(x.duplicates, [(13, 3, 2)]);
        assert_eq!(x.half_tracks, [18]);
        assert_eq!(x.extra_tracks, [(36, 17)]);
        let disk = crate::Disk::load(img).unwrap();
        let report = disk.health();
        assert!(
            report.checks.iter().any(|c| c.summary.contains("the NIB")),
            "it's called by its name"
        );
        assert!(!report.checks.iter().any(|c| c.summary.contains("G64")));
    }

    #[test]
    fn an_nbz_unpacks_to_the_nib_it_was() {
        let plain = nib(&[(2, full_track(1, 21)), (4, vec![0x55; 7000])], 40);
        for marker in [0x00, 0x58, 0x55] {
            let packed = nbz(&plain, marker);
            assert!(packed.len() < plain.len());
            assert!(is_nib(&packed));
            assert!(unpacked(&packed).unwrap() == plain, "marker {marker:02x}");
            // Cut short, it's refused or reads as what there is of it.
            for cut in (0..packed.len()).step_by(997) {
                let _ = to_d64_with_extras(&packed[..cut]);
            }
        }
        assert!(unpacked(&plain).unwrap() == plain);
    }

    #[test]
    fn damaged_files_are_refused_not_followed() {
        assert!(!is_nib(b"") && !is_nib(b"GCR-1541"));
        assert!(to_d64_with_extras(MAGIC).is_err());
        // No tracks listed.
        let mut empty = MAGIC.to_vec();
        empty.resize(HEADER, 0);
        assert!(to_d64_with_extras(&empty).is_err());
        // An NB2: more than one read of each track.
        let mut nb2 = nib(&[(2, full_track(1, 21))], 0);
        nb2.resize(HEADER + 16 * TRACK, 0x55);
        assert!(to_d64_with_extras(&nb2).is_err());
        // Repeats from before the start, of nothing, and without end.
        let packed = |tail: &[u8]| {
            let mut p = vec![0x60];
            p.extend(MAGIC);
            p.extend(tail);
            p
        };
        assert!(unpacked(&packed(&[0x60, 5, 100])).is_err());
        assert!(unpacked(&packed(&[0x60, 5, 0])).is_err());
        assert!(unpacked(&packed(&[0x60, 0xFF, 0xFF, 0xFF, 0xFF, 1])).is_err());
        assert!(unpacked(&packed(&[0x60, 0x87, 0xFF, 0xFF, 0x7F, 1])).is_err());
        assert!(unpacked(&packed(&[0x60])).is_err());
        assert!(unpacked(&packed(&[0x60, 0, 1])).is_ok());
    }
}
