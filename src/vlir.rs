//! GEOS VLIR files on a disk, read whole, as a CVT.
//!
//! A VLIR file's directory entry points at a **record index** block instead
//! of data: up to 127 track/sector pairs, each the start of a record's own
//! chain of blocks (`00 FF` marks a record that isn't there, `00 00` the end
//! of the list). The file also has a GEOS INFO block (icon, description),
//! which the entry points at too. Read as an ordinary file, all that comes
//! back is the index block, 254 bytes.
//!
//! Read whole, it's written out the way GEOS files are moved to other
//! systems, as a **CVT** (ConVerT) file, laid out as VICE's `c1541
//! geosread` writes one (checked byte for byte in `tests/c1541_geos.rs`):
//! - a block holding the directory entry (30 bytes) and the signature
//!   `PRG formatted GEOS file V1.0`;
//! - the INFO block;
//! - the record index, as (blocks, bytes used in the last block + 1) pairs;
//! - each record's blocks in turn, whole, with only the very last one cut
//!   to the bytes it uses.
//!
//! [`crate::cvt::parse_cvt`] reads it back.

use crate::directory::{Entry, FileType, SLOT_SIZE};
use crate::disk::Disk;
use crate::error::{Error, Result};

/// A CVT block: a disk block without its two link bytes.
const BLOCK: usize = 254;
/// The signature VICE's `c1541` writes.
const SIGNATURE: &[u8] = b"PRG formatted GEOS file V1.0";

impl Disk {
    /// Whether an entry is a GEOS VLIR file: not REL, the GEOS structure byte
    /// says VLIR, it has an INFO block, and its first block is a one-block
    /// record index (linked `00 FF`). This looks at the file itself, so it
    /// works on disks whose header doesn't say GEOS too.
    pub fn is_vlir(&self, e: &Entry) -> bool {
        e.file_type != FileType::Rel
            && e.file_type != FileType::Del
            && e.rel_record_len == 1
            && e.side_track != 0
            && !self.is_placeholder(e)
            && self
                .block(e.first_track, e.first_sector)
                .is_ok_and(|b| b[0] == 0 && b[1] == 0xFF)
    }

    /// A file as it's extracted: a GEOS VLIR file whole, as a CVT (see
    /// [`Disk::read_vlir_cvt`]); any other file as [`Disk::read_entry`]
    /// reads it.
    pub fn read_whole(&self, e: &Entry) -> Result<Vec<u8>> {
        if self.is_vlir(e) {
            self.read_vlir_cvt(e)
        } else {
            self.read_entry(e)
        }
    }

    /// A GEOS VLIR file, every record of it, as a CVT file.
    pub fn read_vlir_cvt(&self, e: &Entry) -> Result<Vec<u8>> {
        if !self.is_vlir(e) {
            return Err(Error::InvalidContainer);
        }
        // The entry's own 30 bytes (its slot without the link).
        let slot = self.raw_slot(e)?;
        let mut out = slot[2..].to_vec();
        out.extend_from_slice(SIGNATURE);
        out.resize(BLOCK, 0);

        let info = self.block(e.side_track, e.side_sector)?;
        out.extend_from_slice(&info[2..]);

        let index = self.block(e.first_track, e.first_sector)?.to_vec();
        let mut records: Vec<Vec<(u8, u8)>> = Vec::new();
        let mut pairs = Vec::with_capacity(BLOCK);
        for i in 0..127 {
            let (t, s) = (index[2 + 2 * i], index[3 + 2 * i]);
            if t == 0 {
                // No record here (`00 FF`), or past the end (`00 00`).
                pairs.extend_from_slice(&[t, s]);
                continue;
            }
            let chain = self.file_block_chain(t, s)?;
            let blocks = u8::try_from(chain.len()).map_err(|_| Error::FileTooLong {
                blocks: chain.len(),
            })?;
            let last = chain.last().copied().ok_or(Error::InvalidContainer)?;
            pairs.extend_from_slice(&[blocks, self.block(last.0, last.1)?[1]]);
            records.push(chain);
        }
        out.extend_from_slice(&pairs);
        out.resize(3 * BLOCK, 0);

        let total: usize = records.iter().map(Vec::len).sum();
        let mut n = 0;
        for chain in &records {
            for &(t, s) in chain {
                let b = self.block(t, s)?;
                n += 1;
                if n == total {
                    // The very last block: only the bytes it uses.
                    let end = (usize::from(b[1]) + 1).clamp(2, b.len());
                    out.extend_from_slice(&b[2..end]);
                } else {
                    out.extend_from_slice(&b[2..]);
                }
            }
        }
        Ok(out)
    }

    /// The raw directory slot of an entry.
    fn raw_slot(&self, e: &Entry) -> Result<[u8; SLOT_SIZE]> {
        for ((t, s, i), x) in self.entry_slots()? {
            if (x.first_track, x.first_sector, x.name_raw)
                == (e.first_track, e.first_sector, e.name_raw)
            {
                let mut raw = [0u8; SLOT_SIZE];
                raw.copy_from_slice(&self.block(t, s)?[i * SLOT_SIZE..][..SLOT_SIZE]);
                return Ok(raw);
            }
        }
        Err(Error::FileNotFound)
    }
}

/// Whether bytes are a CVT file (they carry its signature), so an extracted
/// file can be named `.cvt`.
pub fn is_cvt(bytes: &[u8]) -> bool {
    bytes.len() >= 2 * BLOCK
        && bytes[0x1E..0x3A]
            .windows(19)
            .any(|w| w == b"formatted GEOS file")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cvt::{parse_cvt, GeosStructure};

    /// A disk with a VLIR file built by hand: an INFO block, an index of
    /// three records (one missing), each its own chain.
    fn vlir_disk() -> (Disk, Vec<Vec<u8>>) {
        let mut d = Disk::format("GEOS", "G1");
        let recs: Vec<Vec<u8>> = vec![
            (0..300u32).map(|i| i as u8).collect(),
            Vec::new(), // missing
            (0..40u32).map(|i| (i * 3) as u8).collect(),
        ];
        // Use ordinary files to lay out each record's chain, then take their
        // blocks over and drop the entries.
        let mut starts = Vec::new();
        for (i, r) in recs.iter().enumerate() {
            if r.is_empty() {
                starts.push(None);
                continue;
            }
            let name = format!("R{i}");
            d.write_file(&name, FileType::Usr, r).unwrap();
            let e = d.find_entry(&name).unwrap().unwrap();
            starts.push(Some((e.first_track, e.first_sector)));
        }
        d.write_file("INFO", FileType::Usr, &[0xAA; 254]).unwrap();
        let info = d.find_entry("INFO").unwrap().unwrap();
        d.write_file("MYVLIR", FileType::Usr, &[0; 254]).unwrap();
        let e = d.find_entry("MYVLIR").unwrap().unwrap();
        {
            let b = d.block_mut(e.first_track, e.first_sector).unwrap();
            b.fill(0);
            b[1] = 0xFF;
            for (i, s) in starts.iter().enumerate() {
                let (t, s) = s.unwrap_or((0, 0xFF));
                b[2 + 2 * i] = t;
                b[3 + 2 * i] = s;
            }
        }
        // The entry: info block, VLIR structure, GEOS type 7.
        let dir = d.block_mut(18, 1).unwrap();
        let slot = (0..8)
            .map(|i| i * 32)
            .find(|&o| &dir[o + 5..o + 11] == b"MYVLIR")
            .unwrap();
        dir[slot + 21] = info.first_track;
        dir[slot + 22] = info.first_sector;
        dir[slot + 23] = 1;
        dir[slot + 24] = 7;
        (d, recs)
    }

    #[test]
    fn a_vlir_file_reads_whole_as_a_cvt() {
        let (d, recs) = vlir_disk();
        let e = d.find_entry("MYVLIR").unwrap().unwrap();
        assert!(d.is_vlir(&e));
        assert_eq!(d.read_entry(&e).unwrap().len(), 254, "the index alone");
        let cvt = d.read_whole(&e).unwrap();
        assert!(is_cvt(&cvt));
        let info = parse_cvt(&cvt).unwrap();
        assert_eq!(info.name, "MYVLIR");
        assert_eq!(info.structure, GeosStructure::Vlir);
        assert_eq!(info.geos_file_type, 7);
        assert_eq!(info.info_block, vec![0xAA; 254]);
        assert_eq!(info.records[1], (0, 0xFF), "the missing record");
        assert_eq!(&info.record_data[..3], &recs[..]);
        // Copying it to another disk is refused (that would copy only the
        // index), though this disk's header doesn't say GEOS.
        assert!(!d.is_geos());
        let mut other = Disk::format("OTHER", "O1");
        assert_eq!(
            other.copy_file_from(&d, &e),
            Err(Error::CannotCopy("GEOS files"))
        );
        // Other files are read as before.
        let r0 = d.find_entry("R0").unwrap().unwrap();
        assert!(!d.is_vlir(&r0));
        assert_eq!(d.read_whole(&r0).unwrap(), recs[0]);
    }

    #[test]
    fn a_broken_record_chain_is_an_error_not_a_panic() {
        let (mut d, _) = vlir_disk();
        let e = d.find_entry("MYVLIR").unwrap().unwrap();
        let (t, s) = {
            let b = d.block(e.first_track, e.first_sector).unwrap();
            (b[2], b[3])
        };
        d.block_mut(t, s).unwrap()[0] = 99; // off the disk
        assert!(d.read_whole(&e).is_err());
    }

    #[test]
    fn damaged_vlir_files_never_panic() {
        let (good, _) = vlir_disk();
        let e = good.find_entry("MYVLIR").unwrap().unwrap();
        let index = (e.first_track, e.first_sector);
        let mut x = 0x9E37_79B9u32;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x
        };
        for _ in 0..2000 {
            let mut d = good.clone();
            // Scribble on the index, a record or the info block.
            for _ in 0..1 + next() % 4 {
                let (t, s) = match next() % 3 {
                    0 => index,
                    1 => (e.side_track, e.side_sector),
                    _ => {
                        let b = good.block(index.0, index.1).unwrap();
                        (b[2], b[3])
                    }
                };
                let at = (next() % 256) as usize;
                d.block_mut(t, s).unwrap()[at] = next() as u8;
            }
            let e = d.find_entry("MYVLIR").unwrap().unwrap();
            if let Ok(cvt) = d.read_whole(&e) {
                let _ = parse_cvt(&cvt);
            }
        }
    }
}
