//! Writing REL (relative) files: the data blocks, and the side sectors that
//! index them, built for the disk they land on. Copying a REL file between
//! disks needs this, since its side sectors name its blocks by track and
//! sector.
//!
//! A side sector holds, after its link: its number in its group (0 to 5),
//! the record length, the track and sector of each side sector in its
//! group, then up to 120 data-block pointers. Every side sector is linked
//! into one chain, and the last one's link byte is the last byte it uses.
//! A 1541, 1571 or 8050 has one group of up to six side sectors, so up to
//! 720 data blocks. A 1581, an 8250 and a CMD-native disk put a **super side
//! sector** first: it links to the first side sector, holds `$FE`, then the
//! first side sector of each group, up to 126 groups. The directory entry
//! points at the super side sector. This is how VICE's `c1541` writes them
//! (checked in `tests/c1541_rel.rs`).

use crate::directory::{FileType, SLOT_SIZE};
use crate::disk::Disk;
use crate::error::{Error, Result};
use crate::geometry::Geometry;
use crate::petscii;

/// Data-block pointers in one side sector.
const POINTERS: usize = 120;
/// Side sectors in a group.
const GROUP: usize = 6;
/// Groups a super side sector can list.
const MAX_GROUPS: usize = 126;

impl Disk {
    /// Whether this kind of disk gives a REL file a super side sector.
    fn has_super_side_sector(&self) -> bool {
        matches!(
            self.geometry(),
            Geometry::Cbm1581 | Geometry::Cbm8250 | Geometry::CmdNative { .. }
        )
    }

    /// Side sectors a REL file of `data_blocks` blocks needs, and whether a
    /// super side sector goes in front of them; `None` when that's more
    /// than this kind of disk allows.
    pub(crate) fn side_sectors_for(&self, data_blocks: usize) -> Option<(usize, bool)> {
        let sides = data_blocks.div_ceil(POINTERS);
        let has_super = self.has_super_side_sector();
        let fits = if has_super {
            sides.div_ceil(GROUP) <= MAX_GROUPS
        } else {
            sides <= GROUP
        };
        fits.then_some((sides, has_super))
    }

    /// Fill in the side sectors `side` (and the super side sector, where
    /// there is one) for the data blocks `blocks`, in order.
    pub(crate) fn write_side_sectors(
        &mut self,
        super_block: Option<(u8, u8)>,
        side: &[(u8, u8)],
        blocks: &[(u8, u8)],
        record_len: u8,
    ) -> Result<()> {
        for (i, &(t, s)) in side.iter().enumerate() {
            let pointers = &blocks[i * POINTERS..blocks.len().min((i + 1) * POINTERS)];
            let group = &side[i / GROUP * GROUP..side.len().min((i / GROUP + 1) * GROUP)];
            let b = self.block_mut(t, s)?;
            b.fill(0);
            (b[0], b[1]) = match side.get(i + 1) {
                Some(&next) => next,
                // The last byte used: the end of its last pointer.
                None => (0, (16 + 2 * pointers.len() - 1) as u8),
            };
            b[2] = (i % GROUP) as u8;
            b[3] = record_len;
            for (j, &(gt, gs)) in group.iter().enumerate() {
                (b[4 + 2 * j], b[5 + 2 * j]) = (gt, gs);
            }
            for (j, &(dt, ds)) in pointers.iter().enumerate() {
                (b[16 + 2 * j], b[17 + 2 * j]) = (dt, ds);
            }
        }
        if let Some((t, s)) = super_block {
            let firsts: Vec<(u8, u8)> = side.iter().step_by(GROUP).copied().collect();
            let b = self.block_mut(t, s)?;
            b.fill(0);
            (b[0], b[1]) = side[0];
            b[2] = 0xFE;
            for (g, &(gt, gs)) in firsts.iter().enumerate() {
                (b[3 + 2 * g], b[4 + 2 * g]) = (gt, gs);
            }
        }
        Ok(())
    }

    /// Write a new REL file. `data` is its records, each `record_len` bytes,
    /// one after another (as [`Disk::read_rel`] reads them, joined). The
    /// file is written closed, with its side sectors (and a super side
    /// sector, on the disks that have one).
    ///
    /// Returns [`Error::DiskFull`] if it doesn't fit, and
    /// [`Error::FileTooLong`] if it needs more side sectors than the disk
    /// allows (six, on a disk without a super side sector), without changing
    /// the disk either way.
    pub fn write_rel(&mut self, name: &str, record_len: u8, data: &[u8]) -> Result<()> {
        self.atomic(|d| d.write_rel_steps(name, record_len, data))
    }

    fn write_rel_steps(&mut self, name: &str, record_len: u8, data: &[u8]) -> Result<()> {
        if record_len == 0 {
            return Err(Error::InvalidRecordLength);
        }
        let n = data.len().div_ceil(254).max(1);
        let sides = n.div_ceil(POINTERS);
        let has_super = self.has_super_side_sector();
        let groups = sides.div_ceil(GROUP);
        if (!has_super && sides > GROUP) || groups > MAX_GROUPS {
            return Err(Error::FileTooLong { blocks: n });
        }
        let total = n + sides + usize::from(has_super);
        if self.count_free_data_blocks() < total {
            return Err(Error::DiskFull);
        }
        let at = self.find_dir_slot()?;

        // Each side sector, then the data blocks it points at, as a drive
        // fills a REL file.
        // Each block follows the one before, in the drive's own layout.
        let mut prev = None;
        let mut next = |d: &mut Disk| -> Result<(u8, u8)> {
            let at = d.allocate_data_block(prev)?;
            prev = Some(at);
            Ok(at)
        };
        let super_block = if has_super { Some(next(self)?) } else { None };
        let mut side = Vec::with_capacity(sides);
        let mut blocks = Vec::with_capacity(n);
        for i in 0..sides {
            side.push(next(self)?);
            for _ in 0..POINTERS.min(n - i * POINTERS) {
                blocks.push(next(self)?);
            }
        }
        self.write_chain(&blocks, data)?;

        self.write_side_sectors(super_block, &side, &blocks, record_len)?;

        let mut entry = [0u8; SLOT_SIZE - 2];
        entry[0] = 0x80 | FileType::Rel.to_nibble();
        (entry[1], entry[2]) = blocks[0];
        entry[3..19].copy_from_slice(&petscii::encode_field(name, 16));
        (entry[19], entry[20]) = super_block.unwrap_or(side[0]);
        entry[21] = record_len;
        entry[28..30].copy_from_slice(&(total as u16).to_le_bytes());
        self.write_slot(at, &entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records(record_len: usize, count: usize) -> Vec<u8> {
        (0..record_len * count)
            .map(|i| (i * 7 + i / 251) as u8)
            .collect()
    }

    #[test]
    fn a_rel_file_reads_back_through_its_side_sectors() {
        for (mut d, count) in [
            (Disk::format("rel", "01"), 300),
            (Disk::format("rel", "01"), 1000),
            (Disk::format_d71("rel", "01"), 1400),
            (Disk::format_d81("rel", "01"), 1000),
            (Disk::format_d81("rel", "01"), 2000),
            (Disk::format_d82("rel", "01"), 3000),
        ] {
            let data = records(100, count);
            let free = d.blocks_free().unwrap();
            d.write_rel("RT", 100, &data).unwrap();
            let e = d.find_entry("RT").unwrap().unwrap();
            assert_eq!(e.file_type, FileType::Rel);
            assert_eq!(e.rel_record_len, 100);
            let rel = d.read_rel(&e).unwrap();
            assert_eq!(rel.records.len(), count);
            assert!(rel.records.concat() == data);
            assert_eq!(free - d.blocks_free().unwrap(), e.blocks);
            assert!(d.validate().unwrap().is_clean());
            assert!(d.repair_plan().choices.is_empty(), "nothing to repair");

            // Scratching it frees every block, side sectors included.
            d.scratch("RT").unwrap();
            assert_eq!(d.blocks_free().unwrap(), free);
        }
    }

    #[test]
    fn a_rel_file_too_big_for_six_side_sectors_is_refused() {
        // 721 data blocks need a seventh side sector, which a 1571 can't
        // have, though it has the room.
        let mut d = Disk::format_d71("rel", "01");
        let before = d.as_bytes().to_vec();
        assert!(matches!(
            d.write_rel("BIG", 254, &vec![1; 721 * 254]),
            Err(Error::FileTooLong { blocks: 721 })
        ));
        assert!(matches!(
            Disk::format("rel", "01").write_rel("BIG", 254, &vec![1; 700 * 254]),
            Err(Error::DiskFull)
        ));
        assert!(matches!(
            d.write_rel("BIG", 0, b"x"),
            Err(Error::InvalidRecordLength)
        ));
        assert_eq!(d.as_bytes(), &before[..]);
    }
}
