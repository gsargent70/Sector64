//! Undelete: finding scratched files whose blocks are still there, and
//! bringing them back.
//!
//! Scratching a file (the drive's `S:` command, or [`Disk::scratch`]) frees
//! its blocks in the BAM and zeroes its directory slot's type byte, but
//! leaves the rest of the slot alone: the name, the first block and the
//! block count. Until another file is written over those blocks, the chain
//! they form is the file, and it can be put back by marking the blocks
//! used again and giving the slot a type.
//!
//! The type itself is gone (the type byte is what scratching clears), so
//! the caller says which one to give it.

use crate::blockmap::Owner;
use crate::directory::{Entry, FileType, SLOTS_PER_SECTOR, SLOT_SIZE};
use crate::disk::Disk;
use crate::error::{Error, Result};

/// A scratched file found in the directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scratched {
    /// Its directory slot: track, sector, and which of the block's 8 slots.
    pub at: (u8, u8, usize),
    /// The name, as the directory shows names.
    pub name: String,
    pub name_raw: [u8; 16],
    /// The block count the entry recorded.
    pub blocks: u16,
    /// Its blocks (a GEOS file's info block and records too), if they can
    /// all be had back; else why not.
    pub chain: std::result::Result<Vec<(u8, u8)>, String>,
}

impl Scratched {
    /// Whether it can be undeleted.
    pub fn recoverable(&self) -> bool {
        self.chain.is_ok()
    }
}

impl Disk {
    /// Every scratched file the directory still remembers (a slot with a
    /// name and a first block but no type), in directory order, each with
    /// whether its blocks are all still free and unused.
    pub fn scratched(&self) -> Result<Vec<Scratched>> {
        self.directory()?; // the chain is sound
        let map = self.block_map();
        let (t, s) = self.dir_start();
        let (chain, _) = self.walk(t, s);
        let mut out = Vec::new();
        for (t, s) in chain {
            let block = self.block(t, s)?;
            for i in 0..SLOTS_PER_SECTOR {
                let mut raw = [0u8; SLOT_SIZE];
                raw.copy_from_slice(&block[i * SLOT_SIZE..][..SLOT_SIZE]);
                // A scratched slot: type byte 0, but a name and a start.
                let never_used = raw[5..21].iter().all(|&b| b == 0);
                if raw[2] != 0 || never_used || raw[3] == 0 {
                    continue;
                }
                let e = Entry::parse(&raw);
                let chain = self.recoverable_chain(&map, &e);
                out.push(Scratched {
                    at: (t, s, i),
                    name: e.name,
                    name_raw: e.name_raw,
                    blocks: e.blocks,
                    chain,
                });
            }
        }
        Ok(out)
    }

    /// The scratched file's blocks, if every one is still on the disk, free
    /// in the BAM and used by nothing else.
    fn recoverable_chain(
        &self,
        map: &crate::blockmap::BlockMap,
        e: &Entry,
    ) -> std::result::Result<Vec<(u8, u8)>, String> {
        let (mut chain, fault) = self.walk(e.first_track, e.first_sector);
        if let Some(fault) = fault {
            return Err(format!("its blocks no longer form a chain ({fault})"));
        }
        if chain.is_empty() {
            return Err("it has no blocks".into());
        }
        // A GEOS file's info block and records come back with it. Its type is
        // gone, and DEL files have neither.
        let typed = Entry {
            file_type: FileType::Usr,
            ..e.clone()
        };
        let (extra, fault) = self.geos_extra_blocks(&typed);
        if let Some(fault) = fault {
            return Err(fault);
        }
        chain.extend(
            extra
                .iter()
                .filter(|b| !chain.contains(b))
                .copied()
                .collect::<Vec<_>>(),
        );
        let geos = self.geos_blocks_in_use(&map.files);
        for &(t, s) in &chain {
            let block = &map.tracks[usize::from(t) - 1][usize::from(s)];
            match block.owner {
                Owner::File(f) => {
                    return Err(format!(
                        "track {t}, sector {s} now belongs to \"{}\"",
                        map.files[f].name
                    ))
                }
                Owner::System => {
                    return Err(format!("track {t}, sector {s} is the directory's now"))
                }
                Owner::None if geos.contains(&(t, s)) => {
                    return Err(format!(
                        "track {t}, sector {s} belongs to another GEOS file"
                    ))
                }
                Owner::None => {}
            }
            // A drive's own scratch frees only what the entry's chain and its
            // info block take, so a GEOS file's records may still be marked
            // used. With no owner, they're still its own.
            if !extra.contains(&(t, s)) && self.bam_is_allocated(t, s).unwrap_or(true) {
                return Err(format!("track {t}, sector {s} is in use again"));
            }
        }
        Ok(chain)
    }

    /// Bring back scratched file `which` (an index into [`Disk::scratched`])
    /// as a closed file of `file_type`: its blocks are marked used and its
    /// slot gets the type. Refuses a file whose blocks aren't all free, and
    /// REL (its side sectors weren't kept) or DEL.
    pub fn undelete(&mut self, which: usize, file_type: FileType) -> Result<()> {
        if matches!(
            file_type,
            FileType::Rel | FileType::Del | FileType::Other(_)
        ) {
            return Err(Error::CannotCopy("REL and DEL files"));
        }
        let found = self.scratched()?;
        let s = found.get(which).ok_or(Error::FileNotFound)?;
        let chain = s
            .chain
            .clone()
            .map_err(|_| Error::CannotCopy("files whose blocks are in use"))?;
        for &(t, sec) in &chain {
            self.bam_set(t, sec, true);
        }
        let (t, sec, slot) = s.at;
        self.block_mut(t, sec)?[slot * SLOT_SIZE + 2] = 0x80 | file_type.to_nibble();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk() -> Disk {
        let mut d = Disk::format("UNDELETE", "U1");
        d.write_file("KEEP", FileType::Prg, &[1, 8, 1, 2, 3])
            .unwrap();
        d.write_file("GONE", FileType::Seq, &vec![0x41; 600])
            .unwrap();
        d.write_file("ALSO", FileType::Prg, &[1, 8, 9]).unwrap();
        d
    }

    #[test]
    fn a_scratched_file_comes_back_as_it_was() {
        let mut d = disk();
        let data = d
            .read_entry(&d.find_entry("GONE").unwrap().unwrap())
            .unwrap();
        let free = d.blocks_free().unwrap();
        d.scratch("GONE").unwrap();
        let found = d.scratched().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].blocks), ("GONE", 3));
        assert!(found[0].recoverable(), "{:?}", found[0].chain);
        d.undelete(0, FileType::Seq).unwrap();
        let e = d.find_entry("GONE").unwrap().unwrap();
        assert_eq!((e.file_type, e.closed), (FileType::Seq, true));
        assert_eq!(d.read_entry(&e).unwrap(), data);
        assert_eq!(d.blocks_free().unwrap(), free);
        assert!(d.validate().unwrap().is_clean());
        assert!(d.scratched().unwrap().is_empty());
    }

    #[test]
    fn a_block_in_use_again_stops_it_coming_back() {
        let mut d = disk();
        d.scratch("GONE").unwrap();
        let chain = d.scratched().unwrap()[0].chain.clone().unwrap();
        assert_eq!(chain.len(), 3);
        // Something has since taken its second block.
        let (t, s) = chain[1];
        d.bam_set(t, s, true);
        let found = d.scratched().unwrap();
        assert!(!found[0].recoverable());
        assert_eq!(
            found[0].chain.clone().unwrap_err(),
            format!("track {t}, sector {s} is in use again")
        );
        let before = d.as_bytes().to_vec();
        assert!(d.undelete(0, FileType::Seq).is_err());
        assert_eq!(d.as_bytes(), &before[..], "nothing was changed");
    }

    #[test]
    fn a_block_another_file_owns_stops_it_coming_back() {
        let mut d = disk();
        d.scratch("GONE").unwrap();
        let chain = d.scratched().unwrap()[0].chain.clone().unwrap();
        // ALSO's directory entry now points into GONE's old chain.
        let (t, s) = chain[2];
        let (dt, ds, slot) = d.entry_slots().unwrap()[1].0;
        let b = d.block_mut(dt, ds).unwrap();
        b[slot * SLOT_SIZE + 3] = t;
        b[slot * SLOT_SIZE + 4] = s;
        let why = d.scratched().unwrap()[0].chain.clone().unwrap_err();
        assert!(why.contains("now belongs to \"ALSO\""), "{why}");
    }

    #[test]
    fn never_used_slots_and_odd_types_are_left_alone() {
        let mut d = disk();
        assert!(d.scratched().unwrap().is_empty());
        d.scratch("KEEP").unwrap();
        assert!(d.undelete(0, FileType::Rel).is_err());
        assert!(d.undelete(5, FileType::Prg).is_err());
        assert_eq!(d.scratched().unwrap().len(), 1, "still there to try again");
    }
}
