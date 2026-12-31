//! Giving a file new bytes in place (EDIT-15): the hex editor's Write.
//!
//! The file keeps its directory entry, name, type, flags and place in the
//! directory. When the new bytes need as many blocks as the old, they go
//! into the same blocks, so the file's layout on the disk doesn't change;
//! otherwise its blocks are freed and a new chain is laid out as the drive
//! would lay it out.

use crate::directory::SLOT_SIZE;
use crate::disk::Disk;
use crate::error::{Error, Result};
use crate::FileType;

impl Disk {
    /// Replace the bytes of directory entry `index` (in [`Disk::directory`]'s
    /// order) with `data`. Refuses ([`Error::CannotEdit`]) a locked file,
    /// directory art, a CMD subdirectory, a REL file (its records and side
    /// sectors) and a GEOS file (its info block and records), and
    /// ([`Error::DiskFull`]) bytes that don't fit; the disk is unchanged
    /// when it refuses.
    pub fn rewrite_entry(&mut self, index: usize, data: &[u8]) -> Result<()> {
        let (at, e) = self
            .entry_slots()?
            .get(index)
            .cloned()
            .ok_or(Error::FileNotFound)?;
        let refuse = |why| Err(Error::CannotEdit(why));
        if e.locked {
            return refuse("a locked file; unlock it first");
        }
        if self.is_placeholder(&e) {
            return refuse("directory art, which has no bytes");
        }
        if self.is_subdirectory(&e) {
            return refuse("a CMD subdirectory as a file");
        }
        if self.is_1581_partition(&e) {
            return refuse(crate::disk::PARTITION);
        }
        if e.file_type == FileType::Rel {
            return refuse("REL files byte by byte");
        }
        if self.is_geos_file(&e) {
            return refuse("GEOS files byte by byte");
        }
        let old = self.file_block_chain(e.first_track, e.first_sector)?;
        let n = data.len().div_ceil(254).max(1);
        if n == old.len() {
            self.write_chain(&old, data)?;
        } else {
            let mut new = self.clone();
            for &(t, s) in &old {
                new.bam_set(t, s, false);
            }
            if new.count_free_data_blocks() < n {
                return Err(Error::DiskFull);
            }
            let blocks = new.allocate_chain(n)?;
            new.write_chain(&blocks, data)?;
            let o = at.2 * SLOT_SIZE;
            let slot = &mut new.block_mut(at.0, at.1)?[o..o + SLOT_SIZE];
            (slot[3], slot[4]) = blocks[0];
            slot[30..32].copy_from_slice(&(n as u16).to_le_bytes());
            *self = new;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk() -> Disk {
        let mut d = Disk::format("EDIT", "01");
        d.write_file("FIRST", FileType::Prg, &[1; 600]).unwrap();
        d.write_file("SECOND", FileType::Seq, &[2; 100]).unwrap();
        d
    }

    #[test]
    fn the_same_number_of_blocks_stay_where_they_were() {
        let mut d = disk();
        let e = d.directory().unwrap()[0].clone();
        let chain = d.file_block_chain(e.first_track, e.first_sector).unwrap();
        let free = d.blocks_free().unwrap();
        let mut data = vec![1u8; 700];
        data[300] = 0xEA;
        d.rewrite_entry(0, &data).unwrap();
        let e2 = d.directory().unwrap()[0].clone();
        assert_eq!(d.read_entry(&e2).unwrap(), data);
        assert_eq!(
            d.file_block_chain(e2.first_track, e2.first_sector).unwrap(),
            chain
        );
        assert_eq!((e2.name.as_str(), e2.blocks), ("FIRST", 3));
        assert_eq!(d.blocks_free().unwrap(), free);
        assert!(d.validate().unwrap().is_clean());
    }

    #[test]
    fn a_longer_or_shorter_file_gets_a_new_chain() {
        let mut d = disk();
        let free = d.blocks_free().unwrap();
        d.rewrite_entry(1, &[3; 1000]).unwrap();
        let dir = d.directory().unwrap();
        assert_eq!((dir[1].name.as_str(), dir[1].blocks), ("SECOND", 4));
        assert_eq!(dir[1].file_type, FileType::Seq);
        assert_eq!(d.read_entry(&dir[1]).unwrap(), vec![3; 1000]);
        assert_eq!(d.blocks_free().unwrap(), free - 3);
        assert!(d.validate().unwrap().is_clean());
        d.rewrite_entry(1, &[]).unwrap();
        let dir = d.directory().unwrap();
        assert_eq!(dir[1].blocks, 1);
        assert!(d.read_entry(&dir[1]).unwrap().is_empty());
        assert_eq!(d.blocks_free().unwrap(), free);
        assert!(d.validate().unwrap().is_clean());
    }

    #[test]
    fn it_refuses_what_it_cant_edit_and_leaves_the_disk_alone() {
        let mut d = disk();
        d.set_locked(0, true).unwrap();
        let before = d.as_bytes().to_vec();
        let e = d.rewrite_entry(0, &[0]).unwrap_err();
        assert!(e.to_string().contains("locked"), "{e}");
        assert!(matches!(
            d.rewrite_entry(1, &vec![0; 254 * 700]),
            Err(Error::DiskFull)
        ));
        assert!(matches!(d.rewrite_entry(9, &[0]), Err(Error::FileNotFound)));
        assert_eq!(d.as_bytes(), &before[..]);
    }
}
