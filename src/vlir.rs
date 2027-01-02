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

    /// Any GEOS file whole, as a CVT: a VLIR file as
    /// [`Disk::read_vlir_cvt`] gives it, a sequential one as its entry and
    /// the signature (in a block), its info block, then its data. (VICE's
    /// `c1541` can't be the check for these: its `geoswrite` keeps only the
    /// first block of a sequential file's data.)
    pub fn geos_cvt(&self, e: &Entry) -> Result<Vec<u8>> {
        if self.is_vlir(e) {
            return self.read_vlir_cvt(e);
        }
        if !self.is_geos_file(e) || e.side_track == 0 || e.rel_record_len != 0 {
            return Err(Error::InvalidContainer);
        }
        let slot = self.raw_slot(e)?;
        let mut out = slot[2..].to_vec();
        out.extend_from_slice(SIGNATURE);
        out.resize(BLOCK, 0);
        out.extend_from_slice(&self.block(e.side_track, e.side_sector)?[2..]);
        out.extend_from_slice(&self.read_entry(e)?);
        Ok(out)
    }

    /// A file as it goes into an archive: a REL file's records with its
    /// record length, a GEOS file as its CVT ([`Disk::geos_cvt`]), and any
    /// other file's bytes.
    pub fn archive_member(&self, e: &Entry) -> Result<crate::ImportFile> {
        let (data, record_len) = if e.file_type == FileType::Rel {
            let rel = self.read_rel(e)?;
            (rel.records.concat(), rel.record_len)
        } else if self.is_geos_file(e) {
            (self.geos_cvt(e)?, 0)
        } else {
            (self.read_entry(e)?, 0)
        };
        Ok(crate::ImportFile {
            name: e.name.clone(),
            file_type: e.file_type,
            data,
            record_len,
        })
    }

    /// Whether an entry is a GEOS file, with an info block (and maybe VLIR
    /// records) that a byte copy would lose: a VLIR file on any disk (see
    /// [`Disk::is_vlir`]), or, on a GEOS disk, a file whose entry names an
    /// info block or a structure.
    pub fn is_geos_file(&self, e: &Entry) -> bool {
        e.file_type != FileType::Rel
            && !self.is_placeholder(e)
            && (self.is_vlir(e) || (self.is_geos() && (e.side_track != 0 || e.rel_record_len != 0)))
    }

    /// The blocks a GEOS file has besides the chain its entry starts: its
    /// info block and, for VLIR, every record's, each block once. Then what's
    /// wrong, if a record's chain is broken; its blocks are left out. Empty
    /// for any other file.
    pub(crate) fn geos_extra_blocks(&self, e: &Entry) -> (Vec<(u8, u8)>, Option<String>) {
        let (mut out, mut fault) = (Vec::new(), None);
        if !self.is_geos_file(e) || self.is_subdirectory(e) {
            return (out, fault);
        }
        if e.side_track != 0 {
            match self.block(e.side_track, e.side_sector) {
                Ok(_) => out.push((e.side_track, e.side_sector)),
                Err(_) => fault = Some("its info block is off the disk".into()),
            }
        }
        let index = self
            .block(e.first_track, e.first_sector)
            .ok()
            .filter(|b| e.rel_record_len == 1 && b[0] == 0);
        for pair in index.into_iter().flat_map(|b| b[2..].chunks_exact(2)) {
            match (pair[0], pair[1]) {
                (0, 0) => break,    // past the last record
                (0, _) => continue, // no record here
                (t, s) => match self.walk(t, s) {
                    (chain, None) => out.extend(chain),
                    (_, Some(why)) => fault = Some(format!("one of its records is broken: {why}")),
                },
            }
        }
        let mut seen = std::collections::HashSet::from([(e.first_track, e.first_sector)]);
        out.retain(|&b| seen.insert(b));
        (out, fault)
    }

    /// The GEOS blocks of `files`, and every block of the files on the
    /// border: ones the block map doesn't show as theirs. It knows records
    /// and info blocks only on a disk with the GEOS signature (never a CMD
    /// native one), and nothing of the border's files.
    pub(crate) fn geos_blocks_in_use(
        &self,
        files: &[Entry],
    ) -> std::collections::HashSet<(u8, u8)> {
        let border = self.border_files();
        let chains = border
            .iter()
            .flat_map(|e| self.walk(e.first_track, e.first_sector).0);
        files
            .iter()
            .chain(&border)
            .flat_map(|e| self.geos_extra_blocks(e).0)
            .chain(chains)
            .collect()
    }

    /// Copy the GEOS file `e` from `src`: its info block, and its data or
    /// every VLIR record, each to new blocks, under its own directory entry
    /// (name, type, lock flag, GEOS type and date). Only onto a GEOS disk.
    pub(crate) fn copy_geos_from(&mut self, src: &Disk, e: &Entry) -> Result<()> {
        if !self.is_geos() {
            return Err(Error::CannotCopy("GEOS files onto a disk that isn't GEOS"));
        }
        let damaged = Error::CannotCopy("a damaged GEOS file");
        if e.side_track == 0 {
            return Err(damaged);
        }
        let slot = src.raw_slot(e)?;
        let info = src.block(e.side_track, e.side_sector)?[2..].to_vec();
        let body = if src.is_vlir(e) {
            let index = src.block(e.first_track, e.first_sector)?.to_vec();
            let records = index[2..]
                .chunks_exact(2)
                .map(|p| match (p[0], p[1]) {
                    (0, s) => Ok(VlirSlot::NoRecord(s)),
                    (t, s) => src.raw_chain(t, s),
                })
                .collect::<Result<_>>()?;
            GeosBody::Vlir(records)
        } else if e.rel_record_len == 0 {
            GeosBody::Sequential(src.read_entry(e)?)
        } else {
            return Err(damaged);
        };
        let mut entry = [0u8; SLOT_SIZE - 2];
        entry.copy_from_slice(&slot[2..]);
        self.write_geos(entry, &info, &body)
    }

    /// Write a GEOS file: a new info block holding `info`, then the body,
    /// under the directory entry `entry` (a slot's 30 bytes, whose block
    /// pointers and count are filled in here). Leaves the disk unchanged if
    /// it doesn't fit.
    fn write_geos(
        &mut self,
        entry: [u8; SLOT_SIZE - 2],
        info: &[u8],
        body: &GeosBody,
    ) -> Result<()> {
        self.atomic(|d| d.write_geos_steps(entry, info, body))
    }

    fn write_geos_steps(
        &mut self,
        mut entry: [u8; SLOT_SIZE - 2],
        info: &[u8],
        body: &GeosBody,
    ) -> Result<()> {
        let blocks_for = |data: &[u8]| data.len().div_ceil(BLOCK).max(1);
        let total = 1 + match body {
            GeosBody::Sequential(data) => blocks_for(data),
            GeosBody::Vlir(records) => {
                1 + records
                    .iter()
                    .map(|r| match r {
                        VlirSlot::Record { data, .. } => data.len() / BLOCK,
                        VlirSlot::NoRecord(_) => 0,
                    })
                    .sum::<usize>()
            }
        };
        if self.count_free_data_blocks() < total {
            return Err(Error::DiskFull);
        }
        let at = self.find_dir_slot()?;

        // Every block follows the one before, in the drive's own layout.
        let info_at = self.allocate_data_block(None)?;
        let mut prev = info_at;
        let mut follow = |d: &mut Disk, n: usize| -> Result<Vec<(u8, u8)>> {
            let mut chain = Vec::with_capacity(n);
            for _ in 0..n {
                prev = d.allocate_data_block(Some(prev))?;
                chain.push(prev);
            }
            Ok(chain)
        };
        let first = match body {
            GeosBody::Sequential(data) => {
                let chain = follow(self, blocks_for(data))?;
                self.write_chain(&chain, data)?;
                chain[0]
            }
            GeosBody::Vlir(records) => {
                let index_at = follow(self, 1)?[0];
                let mut index = [0u8; 256];
                index[1] = 0xFF;
                for (i, r) in records.iter().enumerate() {
                    (index[2 + 2 * i], index[3 + 2 * i]) = match r {
                        VlirSlot::NoRecord(s) => (0, *s),
                        VlirSlot::Record { data, last } => {
                            let chain = follow(self, data.len() / BLOCK)?;
                            for (j, (&(t, s), bytes)) in
                                chain.iter().zip(data.chunks_exact(BLOCK)).enumerate()
                            {
                                let link = chain.get(j + 1).copied().unwrap_or((0, *last));
                                let b = self.block_mut(t, s)?;
                                (b[0], b[1]) = link;
                                b[2..].copy_from_slice(bytes);
                            }
                            chain[0]
                        }
                    };
                }
                self.block_mut(index_at.0, index_at.1)?
                    .copy_from_slice(&index);
                index_at
            }
        };
        let b = self.block_mut(info_at.0, info_at.1)?;
        b.fill(0);
        b[1] = 0xFF;
        b[2..2 + info.len().min(BLOCK)].copy_from_slice(&info[..info.len().min(BLOCK)]);

        // Closed, at its new blocks, with its new size.
        entry[0] |= 0x80;
        (entry[1], entry[2]) = first;
        (entry[19], entry[20]) = info_at;
        entry[28..30].copy_from_slice(&(total as u16).to_le_bytes());
        self.write_slot(at, &entry)
    }

    /// A VLIR record's chain from `t`/`s`, its blocks whole.
    fn raw_chain(&self, t: u8, s: u8) -> Result<VlirSlot> {
        let chain = self.file_block_chain(t, s)?;
        let mut data = Vec::with_capacity(chain.len() * BLOCK);
        for &(t, s) in &chain {
            data.extend_from_slice(&self.block(t, s)?[2..]);
        }
        let &(lt, ls) = chain.last().ok_or(Error::InvalidContainer)?;
        let last = self.block(lt, ls)?[1];
        Ok(VlirSlot::Record { data, last })
    }

    /// The raw directory slot of an entry.
    fn raw_slot(&self, e: &Entry) -> Result<[u8; SLOT_SIZE]> {
        // The directory's slots, then the GEOS border's.
        let border = self.geos_border().into_iter().flat_map(|(t, s)| {
            let b = self.block(t, s).ok();
            (0..crate::directory::SLOTS_PER_SECTOR).filter_map(move |i| {
                let raw = b?[i * SLOT_SIZE..][..SLOT_SIZE].try_into().ok()?;
                Some(((t, s, i), Entry::parse(raw)))
            })
        });
        for ((t, s, i), x) in self.entry_slots()?.into_iter().chain(border) {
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

impl Disk {
    /// Add a GEOS file from a CVT (as [`Disk::read_vlir_cvt`] and VICE's
    /// `c1541 geosread` write one, sequential or VLIR): its directory entry
    /// (name, GEOS type, date), its info block, and its data or every
    /// record. Only onto a GEOS disk, as for [`Disk::copy_file_from`].
    ///
    /// Refused, leaving the disk as it was: [`Error::InvalidContainer`] for
    /// bytes that aren't a CVT, [`Error::FileExists`] for a name already
    /// here, [`Error::DiskFull`] when it doesn't fit.
    pub fn write_cvt(&mut self, cvt: &[u8]) -> Result<()> {
        if !is_cvt(cvt) {
            return Err(Error::InvalidContainer);
        }
        if !self.is_geos() {
            return Err(Error::CannotCopy("GEOS files onto a disk that isn't GEOS"));
        }
        let mut entry = [0u8; SLOT_SIZE - 2];
        entry.copy_from_slice(&cvt[..SLOT_SIZE - 2]);
        let name = crate::petscii::field_to_string(&entry[3..19]);
        if self.entry_location(&name)?.is_some() {
            return Err(Error::FileExists);
        }
        let info = &cvt[BLOCK..2 * BLOCK];
        // Byte 21 of the entry: 1 for VLIR, 0 for one chain.
        let body = if entry[21] == 1 {
            let index = cvt
                .get(2 * BLOCK..3 * BLOCK)
                .ok_or(Error::InvalidContainer)?;
            let mut data = &cvt[3 * BLOCK..];
            let mut records = Vec::with_capacity(127);
            for pair in index.chunks_exact(2).take(127) {
                let (blocks, last) = (usize::from(pair[0]), pair[1]);
                if blocks == 0 {
                    records.push(VlirSlot::NoRecord(last));
                    continue;
                }
                // Whole blocks, but the file's very last one is cut short.
                let take = (blocks * BLOCK).min(data.len());
                let mut record = data[..take].to_vec();
                if record.is_empty() {
                    return Err(Error::InvalidContainer);
                }
                record.resize(blocks * BLOCK, 0);
                data = &data[take..];
                records.push(VlirSlot::Record { data: record, last });
            }
            GeosBody::Vlir(records)
        } else {
            GeosBody::Sequential(cvt[2 * BLOCK..].to_vec())
        };
        self.write_geos(entry, info, &body)
    }
}

/// The signature GEOS writes into a disk's header at `$AD`.
const GEOS_DISK: &[u8; 16] = b"GEOS format V1.0";

impl Disk {
    /// A GEOS disk's border block, where files dragged off the desktop go:
    /// named at `$AB` in the header.
    pub fn geos_border(&self) -> Option<(u8, u8)> {
        if !self.is_geos() {
            return None;
        }
        let h = self
            .block(self.dir_track(), self.geometry().header_sector())
            .ok()?;
        (h[0xAB] != 0 && self.block(h[0xAB], h[0xAC]).is_ok()).then_some((h[0xAB], h[0xAC]))
    }

    /// The files on a GEOS disk's border, which the directory doesn't list.
    pub fn border_files(&self) -> Vec<Entry> {
        let Some((t, s)) = self.geos_border() else {
            return Vec::new();
        };
        let Ok(b) = self.block(t, s) else {
            return Vec::new();
        };
        b.chunks_exact(SLOT_SIZE)
            .map(|raw| Entry::parse(raw.try_into().expect("a slot")))
            .filter(Entry::is_used)
            .collect()
    }

    /// Make this disk a GEOS disk, as GEOS's deskTop converts one: the
    /// signature in the header and an empty border block, on the directory
    /// track when `on_dir_track` (as a 1581 keeps it) or else as near it as
    /// there's room. Only a 1541, 1571 or 1581 disk, which GEOS uses.
    pub fn make_geos(&mut self, on_dir_track: bool) -> Result<()> {
        use crate::geometry::Geometry;
        if self.is_geos() {
            return Ok(());
        }
        if !matches!(
            self.geometry(),
            Geometry::Cbm1541 { .. } | Geometry::Cbm1571 | Geometry::Cbm1581
        ) {
            return Err(Error::UnsupportedGeometry);
        }
        let border = if on_dir_track {
            self.allocate_dir_block(self.dir_first())?
        } else {
            self.allocate_data_block(None)?
        };
        let b = self.block_mut(border.0, border.1)?;
        b.fill(0);
        b[1] = 0xFF;
        let (dir, header) = (self.dir_track(), self.geometry().header_sector());
        let h = self.block_mut(dir, header)?;
        (h[0xAB], h[0xAC]) = border;
        h[0xAD..0xAD + GEOS_DISK.len()].copy_from_slice(GEOS_DISK);
        Ok(())
    }

    /// Copy `e`, a file on `src`'s GEOS border, onto this disk's border.
    /// Leaves this disk as it was if it can't.
    pub(crate) fn copy_to_border(&mut self, src: &Disk, e: &Entry) -> Result<()> {
        let (bt, bs) = self.geos_border().ok_or(Error::CannotCopy(
            "files on the GEOS border onto a disk without one",
        ))?;
        let free = self
            .block(bt, bs)?
            .chunks_exact(SLOT_SIZE)
            .position(|slot| slot[2] == 0)
            .ok_or(Error::DirectoryFull)?;
        let before = self.clone();
        let moved = (|| {
            // Written as any file, then its entry moved to the border.
            self.copy_file_from(src, e)?;
            let (t, s, i) = self.entry_location(&e.name)?.ok_or(Error::FileNotFound)?;
            let raw = self.block(t, s)?[i * SLOT_SIZE + 2..(i + 1) * SLOT_SIZE].to_vec();
            self.block_mut(t, s)?[i * SLOT_SIZE + 2..(i + 1) * SLOT_SIZE].fill(0);
            self.block_mut(bt, bs)?[free * SLOT_SIZE + 2..(free + 1) * SLOT_SIZE]
                .copy_from_slice(&raw);
            Ok(())
        })();
        if moved.is_err() {
            *self = before;
        }
        moved
    }
}

/// A GEOS file's data, as it's copied.
enum GeosBody {
    /// One chain of blocks.
    Sequential(Vec<u8>),
    /// The 127 slots of a VLIR index.
    Vlir(Vec<VlirSlot>),
}

/// One slot of a VLIR record index.
enum VlirSlot {
    /// No record here: `00 FF` (a missing record) or `00 00` (past the
    /// last), kept as it was.
    NoRecord(u8),
    /// A record: its blocks whole, past their links (what's after the last
    /// byte used is kept too, as GEOS and CVT files keep it), and the last
    /// block's last-byte-used.
    Record { data: Vec<u8>, last: u8 },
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

    /// Deleting a VLIR file gives back every block it had, and undeleting it
    /// takes them all again, whatever the disk's header says.
    #[test]
    fn deleting_a_vlir_file_frees_all_of_it_and_undelete_takes_it_back() {
        for geos in [false, true] {
            let (mut d, _) = vlir_disk();
            // Its records are mapped as its own only once R0, R2 and INFO,
            // which laid them out, are gone.
            for name in ["R0", "R2", "INFO"] {
                let (t, s, i) = d.entry_location(name).unwrap().unwrap();
                d.block_mut(t, s).unwrap()[i * SLOT_SIZE + 2] = 0;
                d.block_mut(t, s).unwrap()[i * SLOT_SIZE + 3] = 0;
            }
            if geos {
                d.block_mut(18, 0).unwrap()[0xAD..0xBD].copy_from_slice(b"GEOS format V1.0");
            }
            assert_eq!(d.is_geos(), geos);
            let whole = d.as_bytes().to_vec();
            let empty = Disk::format("GEOS", "G1").blocks_free().unwrap();

            // The index, the info block, and records of two blocks and one.
            assert_eq!(d.scratch("MYVLIR").unwrap(), 5);
            assert_eq!(d.blocks_free().unwrap(), empty);
            assert!(d.repair_plan().choices.is_empty());

            let found = d.scratched().unwrap();
            assert_eq!(found[0].chain.as_ref().unwrap().len(), 5);
            d.undelete(0, FileType::Usr).unwrap();
            assert!(d.as_bytes() == whole, "the disk as it was");
        }
    }

    /// As a 1541 leaves it: the index and info block freed, the records not.
    /// It still comes back; but not once a record is another file's.
    #[test]
    fn a_vlir_file_a_drive_scratched_comes_back_unless_a_record_is_taken() {
        let (mut d, _) = vlir_disk();
        let e = d.find_entry("MYVLIR").unwrap().unwrap();
        let r0 = d.find_entry("R0").unwrap().unwrap();
        let (t, s, i) = d.entry_location("MYVLIR").unwrap().unwrap();
        d.block_mut(t, s).unwrap()[i * SLOT_SIZE + 2] = 0;
        d.bam_set(e.first_track, e.first_sector, false);
        d.bam_set(e.side_track, e.side_sector, false);
        let why = d.scratched().unwrap()[0].chain.clone().unwrap_err();
        assert!(why.contains("now belongs to"), "{why}");
        for name in ["R0", "R2", "INFO"] {
            let (t, s, i) = d.entry_location(name).unwrap().unwrap();
            d.block_mut(t, s).unwrap()[i * SLOT_SIZE + 2] = 0;
            d.block_mut(t, s).unwrap()[i * SLOT_SIZE + 3] = 0;
        }
        assert_eq!(
            d.bam_is_allocated(r0.first_track, r0.first_sector),
            Ok(true)
        );
        let found = d.scratched().unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].recoverable(), "{:?}", found[0].chain);
    }

    /// The block map doesn't know every GEOS file: not its records on a disk
    /// without the GEOS signature, nor a file on the border. Their blocks are
    /// theirs all the same.
    #[test]
    fn a_geos_file_the_map_doesnt_know_keeps_its_blocks() {
        for border in [false, true] {
            let (mut d, _) = vlir_disk();
            for name in ["R0", "R2", "INFO"] {
                let (t, s, i) = d.entry_location(name).unwrap().unwrap();
                d.block_mut(t, s).unwrap()[i * SLOT_SIZE + 2] = 0;
                d.block_mut(t, s).unwrap()[i * SLOT_SIZE + 3] = 0;
            }
            // A second file, with an index and info block of its own and the
            // first one's records.
            let at = d.entry_location("MYVLIR").unwrap().unwrap();
            let o = at.2 * SLOT_SIZE;
            let mut slot = d.block(at.0, at.1).unwrap()[o..o + SLOT_SIZE].to_vec();
            let index = d.block(slot[3], slot[4]).unwrap().to_vec();
            let info = d.block(slot[21], slot[22]).unwrap().to_vec();
            for (k, block) in [(3, index), (21, info)] {
                let (t, s) = d.allocate_chain(1).unwrap()[0];
                d.block_mut(t, s).unwrap().copy_from_slice(&block);
                (slot[k], slot[k + 1]) = (t, s);
            }
            slot[5] = b'X';
            let (t, s, i) = if border {
                d.make_geos(false).unwrap();
                let (t, s) = d.geos_border().unwrap();
                (t, s, 0)
            } else {
                (at.0, at.1, 7)
            };
            slot[0] = d.block(t, s).unwrap()[i * SLOT_SIZE];
            slot[1] = d.block(t, s).unwrap()[i * SLOT_SIZE + 1];
            d.block_mut(t, s).unwrap()[i * SLOT_SIZE..][..SLOT_SIZE].copy_from_slice(&slot);

            assert_eq!(d.scratch("MYVLIR").unwrap(), 2, "its index and info block");
            let why = d.scratched().unwrap()[0].chain.clone().unwrap_err();
            assert!(why.contains("another GEOS file"), "{border}: {why}");
        }
    }

    /// A damaged VLIR file can still be deleted. Blocks another file uses,
    /// and a record that runs off the disk, aren't touched.
    #[test]
    fn deleting_a_damaged_vlir_file_leaves_other_files_blocks() {
        let (mut d, recs) = vlir_disk();
        let e = d.find_entry("MYVLIR").unwrap().unwrap();
        // R0, R2 and INFO are still files of their own here.
        let b = d.block_mut(e.first_track, e.first_sector).unwrap();
        (b[8], b[9]) = (99, 0);
        assert_eq!(d.scratch("MYVLIR").unwrap(), 1, "only its index");
        let r0 = d.find_entry("R0").unwrap().unwrap();
        assert_eq!(d.read_entry(&r0).unwrap(), recs[0]);
        assert!(d.repair_plan().choices.is_empty());
        let why = d.scratched().unwrap()[0].chain.clone().unwrap_err();
        assert!(
            why.contains("record is broken") || why.contains("records is broken"),
            "{why}"
        );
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
        // It's a GEOS file though this disk's header doesn't say GEOS, and
        // it only copies onto a GEOS disk.
        assert!(!d.is_geos() && d.is_geos_file(&e));
        let mut other = Disk::format("OTHER", "O1");
        let before = other.as_bytes().to_vec();
        assert_eq!(
            other.copy_file_from(&d, &e),
            Err(Error::CannotCopy("GEOS files onto a disk that isn't GEOS"))
        );
        assert_eq!(other.as_bytes(), &before[..]);
        // Other files are read as before.
        let r0 = d.find_entry("R0").unwrap().unwrap();
        assert!(!d.is_vlir(&r0));
        assert_eq!(d.read_whole(&r0).unwrap(), recs[0]);
    }

    /// A blank disk with the GEOS signature in its header.
    fn geos_disk() -> Disk {
        let mut d = Disk::format("GEOS DISK", "G2");
        d.block_mut(18, 0).unwrap()[0xAD..0xAD + 16].copy_from_slice(b"GEOS format V1.0");
        assert!(d.is_geos());
        d
    }

    #[test]
    fn a_cvt_goes_back_onto_a_geos_disk_whole() {
        let (d, recs) = vlir_disk();
        let cvt = d
            .read_whole(&d.find_entry("MYVLIR").unwrap().unwrap())
            .unwrap();
        let mut g = geos_disk();
        let free = g.blocks_free().unwrap();
        g.write_cvt(&cvt).unwrap();
        let e = g.find_entry("MYVLIR").unwrap().unwrap();
        assert!(g.is_vlir(&e));
        let again = parse_cvt(&g.read_whole(&e).unwrap()).unwrap();
        assert_eq!(
            again.records[1],
            (0, 0xFF),
            "the missing record stays missing"
        );
        assert_eq!(&again.record_data[..3], &recs[..]);
        assert_eq!(again.info_block, vec![0xAA; 254]);
        assert_eq!(
            usize::from(free - g.blocks_free().unwrap()),
            usize::from(e.blocks)
        );
        assert!(g.validate().unwrap().is_clean());

        // Not a CVT, or no room: the disk as it was.
        let before = g.as_bytes().to_vec();
        assert_eq!(g.write_cvt(b"hello"), Err(Error::InvalidContainer));
        assert_eq!(g.write_cvt(&cvt), Err(Error::FileExists));
        assert_eq!(g.as_bytes(), &before[..]);
    }

    #[test]
    fn a_vlir_file_copies_whole_onto_a_geos_disk() {
        let (d, recs) = vlir_disk();
        let e = d.find_entry("MYVLIR").unwrap().unwrap();
        let mut other = geos_disk();
        other
            .write_file("FIRST", FileType::Prg, b"in the way")
            .unwrap();
        let free = other.blocks_free().unwrap();
        other.copy_file_from(&d, &e).unwrap();

        let c = other.find_entry("MYVLIR").unwrap().unwrap();
        assert!(other.is_vlir(&c));
        // Index, info block, two blocks of record 0 and one of record 2.
        assert_eq!(c.blocks, 5);
        assert_eq!(free - other.blocks_free().unwrap(), 5);
        let (a, b) = (
            parse_cvt(&d.read_whole(&e).unwrap()).unwrap(),
            parse_cvt(&other.read_whole(&c).unwrap()).unwrap(),
        );
        assert_eq!(b.info_block, a.info_block);
        assert_eq!(b.records, a.records);
        assert_eq!(&b.record_data[..3], &recs[..]);
        assert_eq!(b.geos_file_type, 7);
        // Nothing for a check to complain of, nor a repair to free.
        assert!(other.validate().unwrap().is_clean());
        assert!(other.repair_plan().choices.is_empty());
        // A second copy is refused: the name is taken.
        assert_eq!(other.copy_file_from(&d, &e), Err(Error::FileExists));
    }

    #[test]
    fn a_sequential_geos_file_copies_with_its_info_block() {
        let mut src = geos_disk();
        let data: Vec<u8> = (0..600u32).map(|i| (i * 5) as u8).collect();
        src.write_file("NOTES", FileType::Usr, &data).unwrap();
        src.write_file("ICON", FileType::Usr, &[0x55; 254]).unwrap();
        let info = src.find_entry("ICON").unwrap().unwrap();
        let dir = src.block_mut(18, 1).unwrap();
        let o = (0..8)
            .map(|i| i * 32)
            .find(|&o| &dir[o + 5..o + 10] == b"NOTES")
            .unwrap();
        (dir[o + 21], dir[o + 22]) = (info.first_track, info.first_sector);
        dir[o + 24] = 3; // GEOS data
        dir[o + 25..o + 30].copy_from_slice(&[88, 7, 4, 12, 30]);
        dir[o + 2] |= 0x40; // locked
        let e = src.find_entry("NOTES").unwrap().unwrap();
        assert!(src.is_geos_file(&e) && !src.is_vlir(&e));

        let mut other = geos_disk();
        other.copy_file_from(&src, &e).unwrap();
        let c = other.find_entry("NOTES").unwrap().unwrap();
        assert!(c.locked && c.closed);
        assert_eq!(c.blocks, 4, "three of data and the info block");
        assert_eq!(other.read_entry(&c).unwrap(), data);
        assert_eq!(
            other.block(c.side_track, c.side_sector).unwrap()[2..],
            [0x55; 254]
        );
        let slot = other.raw_slot(&c).unwrap();
        assert_eq!(slot[24], 3);
        assert_eq!(&slot[25..30], &[88, 7, 4, 12, 30]);
        assert!(other.repair_plan().choices.is_empty());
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
