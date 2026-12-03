//! Re-laying a disk: every file written again, in directory order, laid out
//! as the drive lays out a new file (see [`crate::alloc`]). It undoes years
//! of saving and scratching that leave a file's blocks scattered, and gives
//! files another tool wrote one block after another the drive's own
//! spacing, so the disk is as the drive itself would have written it. (A
//! stock 1541 loads them about as fast either way; see [`crate::alloc`].)
//!
//! Only the files move. Everything else stays exactly where it is: the
//! header, the BAM's other bytes, a GEOS disk's border block, blocks marked
//! used that no file has (a boot loader or copy protection can keep data
//! there), data on tracks 36-40 and the error table. So do files with blocks
//! on the directory track: some disks hide a file there, where DOS never
//! puts one, and it may be all the room the disk has. The directory is
//! written again too, its blocks laid out as the drive lays them out.
//!
//! On a CMD native disk, each subdirectory is made again (its header and
//! directory, as CMD DOS's `MD` makes them) and its files written into it,
//! in its own order, nested subdirectories too. Its track 1 holds files as
//! a matter of course, so those move like any other.
//!
//! Each entry written again keeps its own bytes (a CMD file's date, the
//! block count the directory gives) but for where its blocks now are.
//!
//! Scratched files can't be undeleted afterwards: their old blocks may now
//! hold other files.

use crate::blockmap::Owner;
use crate::cmddir::{Slot, MAX_DEPTH};
use crate::directory::{Entry, FileType, SLOT_SIZE};
use crate::disk::Disk;
use crate::error::{Error, Result};

/// A re-laid disk.
#[derive(Clone)]
pub struct Relaid {
    /// The new disk.
    pub disk: Disk,
    /// The directory entries written again, separators included.
    pub entries: usize,
    /// Files whose blocks weren't already laid out as the drive lays them
    /// out.
    pub moved: Vec<String>,
    /// Files left where they are, with blocks on the directory track.
    pub kept: Vec<String>,
}

impl Disk {
    /// This disk with every file written again, laid out as the drive lays
    /// out a new file. See the [module](crate::relay) docs. The disk itself
    /// is left as it is.
    ///
    /// Refused ([`Error::CannotRelay`]) for a disk that needs repairing
    /// first (cross-linked or broken files, files the BAM marks free), one
    /// with a 1581 partition (whose blocks must stay put), a file that
    /// reads the header, BAM or directory as its data, and a file that
    /// can't be read.
    pub fn relaid(&self) -> Result<Relaid> {
        let refuse = |why: &str| Err(Error::CannotRelay(why.to_string()));
        let map = self.block_map();
        if !map.problems.is_empty() || !self.validate().is_ok_and(|r| r.is_clean()) {
            return refuse("it has damaged files or BAM errors; Validate / Repair it first");
        }
        // A file that reads the header, BAM or directory as its own data
        // (a loader's trick) would change with them.
        if let Some(e) = map.files.iter().zip(&map.chains).find_map(|(e, c)| {
            c.iter()
                .any(|&(t, s)| map.get(t, s).is_some_and(|b| b.owner == Owner::System))
                .then_some(e)
        }) {
            return Err(Error::CannotRelay(format!(
                "\"{}\" reads the disk's header, BAM or directory as its own data, \
                 and re-laying would change them",
                e.name
            )));
        }
        if let Some(e) = map
            .files
            .iter()
            .find(|e| matches!(e.file_type, FileType::Other(_)) && !self.is_subdirectory(e))
        {
            return Err(Error::CannotRelay(format!(
                "\"{}\" is a partition, which has to stay where it is",
                e.name
            )));
        }

        // Each file's own blocks are free again, but for files that stay;
        // so is the directory, but for its first block, which stays where
        // the drive looks for it.
        // A subdirectory is always made again. A CMD native partition keeps
        // files on its directory track as a matter of course.
        let (dir, first) = (self.dir_track(), self.dir_first());
        let cmd = matches!(self.geometry(), crate::geometry::Geometry::CmdNative { .. });
        let stays: Vec<bool> = map
            .files
            .iter()
            .zip(&map.chains)
            .map(|(e, c)| !cmd && !self.is_subdirectory(e) && c.iter().any(|&(t, _)| t == dir))
            .collect();
        let staying: Vec<(u8, u8)> = map
            .files
            .iter()
            .zip(&stays)
            .filter(|(_, &s)| s)
            .map(|(e, _)| (e.first_track, e.first_sector))
            .collect();
        let mut top = self.clone();
        top.leave_to_top();
        let slots = top.entry_slots()?;
        let mut disk = top.clone();
        for (chain, _) in map.chains.iter().zip(&stays).filter(|(_, &s)| !s) {
            for &(t, s) in chain {
                disk.bam_set(t, s, false);
            }
        }
        let mut at = (dir, first);
        let mut seen = Vec::new();
        while at.0 != 0 && !seen.contains(&at) {
            seen.push(at);
            let b = disk.block(at.0, at.1)?;
            let next = (b[0], b[1]);
            if at != (dir, first) {
                disk.bam_set(at.0, at.1, false);
            }
            at = next;
        }
        let b = disk.block_mut(dir, first)?;
        b.fill(0);
        b[1] = 0xFF;

        top.write_again(&mut disk, slots, &staying, String::new(), 0)?;
        // The directory keeps its order, so entry i is entry i before.
        let now = disk.block_map();
        let moved = map
            .files
            .iter()
            .zip(map.chains.iter().zip(&now.chains))
            .filter(|(e, (was, is))| !self.is_placeholder(e) && was != is)
            .map(|(e, _)| e.name.clone())
            .collect();
        let kept = map
            .files
            .iter()
            .zip(&stays)
            .filter(|(_, &s)| s)
            .map(|(e, _)| e.name.clone())
            .collect();
        Ok(Relaid {
            disk,
            entries: map.files.len(),
            moved,
            kept,
        })
    }

    /// Write the entries at `slots` again into `disk`'s current directory,
    /// in order: those whose first block is in `staying` as they were, a
    /// CMD subdirectory made again with what's in it, the rest as new
    /// files. `path` names the directory, for messages.
    fn write_again(
        &self,
        disk: &mut Disk,
        slots: Vec<(Slot, Entry)>,
        staying: &[(u8, u8)],
        path: String,
        depth: usize,
    ) -> Result<()> {
        let fail = |e: &Entry, err: Error| {
            Error::CannotRelay(format!(
                "\"{path}{}\" can't be written again: {err}",
                e.name
            ))
        };
        for ((t, s, slot), e) in slots {
            let raw: [u8; SLOT_SIZE - 2] = self.block(t, s)?[slot * SLOT_SIZE..][2..SLOT_SIZE]
                .try_into()
                .expect("30 bytes");
            if self.is_subdirectory(&e) {
                if depth >= MAX_DEPTH {
                    return Err(fail(&e, Error::DirectoryTooLong { visited: depth }));
                }
                disk.make_subdirectory(&e.name)
                    .map_err(|err| fail(&e, err))?;
                let at = disk.entry_location(&e.name)?.ok_or(Error::FileNotFound)?;
                // Its entry's own bytes (name, lock flag, date) but where it
                // is now; its header keeps its ID and DOS type.
                let header = {
                    let b = disk.block(at.0, at.1)?;
                    let o = at.2 * SLOT_SIZE;
                    (b[o + 3], b[o + 4])
                };
                let mut entry = raw;
                (entry[1], entry[2]) = header;
                entry[28..30].copy_from_slice(&2u16.to_le_bytes());
                disk.write_slot(at, &entry)?;
                let id = self.block(e.first_track, e.first_sector)?[0x14..0x1D].to_vec();
                disk.block_mut(header.0, header.1)?[0x14..0x1D].copy_from_slice(&id);
                let made = disk
                    .directory()?
                    .into_iter()
                    .find(|x| (x.first_track, x.first_sector) == header);
                let cwd = disk.cwd;
                disk.enter_subdirectory(&made.ok_or(Error::FileNotFound)?)?;
                let inner = self.subdirectory_slots(&e);
                let r = self.write_again(
                    disk,
                    inner,
                    staying,
                    format!("{path}{}/", e.name),
                    depth + 1,
                );
                disk.cwd = cwd;
                r?;
            } else if staying.contains(&(e.first_track, e.first_sector)) {
                // Its entry, as it was, pointing where it did.
                let at = disk.find_dir_slot()?;
                disk.write_slot(at, &raw)?;
            } else {
                disk.copy_file_from(self, &e).map_err(|err| fail(&e, err))?;
                // The rest of its entry as it was (a CMD file's date, its
                // block count as the directory says it), but for where its
                // blocks are now. A GEOS file's own copy already keeps its
                // entry.
                if !self.is_placeholder(&e) && !self.is_geos_file(&e) {
                    let (at, _) = *disk.entry_slots()?.last().ok_or(Error::FileNotFound)?;
                    let o = at.2 * SLOT_SIZE + 2;
                    let now = disk.block(at.0, at.1)?[o..o + SLOT_SIZE - 2].to_vec();
                    let mut entry = raw;
                    for i in [1, 2, 19, 20] {
                        entry[i] = now[i];
                    }
                    disk.write_slot(at, &entry)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(d: &Disk, name: &str) -> Vec<(u8, u8)> {
        let e = d.find_entry(name).unwrap().unwrap();
        d.file_block_chain(e.first_track, e.first_sector).unwrap()
    }

    /// A disk whose last file had to fill the gaps scratched files left.
    fn fragmented() -> Disk {
        let mut d = Disk::format("FRAG", "01");
        for i in 0..12u8 {
            d.write_file(&format!("F{i}"), FileType::Prg, &[i; 254 * 6])
                .unwrap();
        }
        for i in (0..12).step_by(2) {
            d.scratch(&format!("F{i}")).unwrap();
        }
        d.write_file("BIG", FileType::Seq, &[0xAB; 254 * 40])
            .unwrap();
        let f3 = d.directory().unwrap().iter().position(|e| e.name == "F3");
        d.set_locked(f3.unwrap(), true).unwrap();
        d
    }

    #[test]
    fn a_relaid_disk_holds_the_same_files_laid_out_afresh() {
        let d = fragmented();
        let r = d.relaid().unwrap();
        let n = &r.disk;
        assert!(n.validate().unwrap().is_clean());
        assert!(n.repair_plan().choices.is_empty());
        assert_eq!(n.blocks_free().unwrap(), d.blocks_free().unwrap());
        let (h, g) = (n.header().unwrap(), d.header().unwrap());
        assert_eq!((h.name, h.id, h.dos_type), (g.name, g.id, g.dos_type));
        let (old, new) = (d.directory().unwrap(), n.directory().unwrap());
        assert_eq!(old.len(), new.len());
        for (a, b) in old.iter().zip(&new) {
            assert_eq!(
                (a.name_raw, a.file_type, a.locked),
                (b.name_raw, b.file_type, b.locked)
            );
            assert_eq!(d.read_entry(a).unwrap(), n.read_entry(b).unwrap());
        }

        // As if each file had been written in turn onto a blank disk.
        let mut fresh = Disk::format("FRAG", "01");
        for e in &old {
            fresh.copy_file_from(&d, e).unwrap();
        }
        for e in &old {
            assert_eq!(chain(n, &e.name), chain(&fresh, &e.name), "{}", e.name);
        }
        assert!(r.moved.contains(&"BIG".to_string()), "{:?}", r.moved);
        assert_eq!(r.entries, old.len());
        // Re-laying again moves nothing.
        assert!(n.relaid().unwrap().moved.is_empty());
    }

    #[test]
    fn what_isnt_a_file_stays_where_it_is() {
        let mut img = fragmented().as_bytes().to_vec();
        img.resize(196608 + 768, 0); // 40 tracks and an error table
        img[196608 + 700] = 0x05;
        let mut d = Disk::load(img).unwrap();
        d.block_mut(38, 3).unwrap()[..4].copy_from_slice(b"KEY!");
        d.block_mut(18, 0).unwrap()[0xA5..0xA7].copy_from_slice(b"4A");
        // A loader's block: marked used, in no file.
        d.bam_set(30, 5, true);
        d.block_mut(30, 5).unwrap()[..6].copy_from_slice(b"LOADER");

        let n = d.relaid().unwrap().disk;
        assert_eq!(n.block(38, 3).unwrap()[..4], *b"KEY!");
        assert_eq!(n.header().unwrap().dos_type, "4A");
        assert!(n.bam_is_allocated(30, 5).unwrap());
        assert_eq!(n.block(30, 5).unwrap()[..6], *b"LOADER");
        assert_eq!(n.error_table(), d.error_table());
        assert_eq!(n.blocks_free().unwrap(), d.blocks_free().unwrap());
    }

    #[test]
    fn a_file_on_the_directory_track_stays_where_it_is() {
        let mut d = fragmented();
        // A two-block file hidden on track 18, as some disks have.
        d.write_file("HIDE", FileType::Prg, &[5; 300]).unwrap();
        let old = chain(&d, "HIDE");
        for &(t, s) in &old {
            d.bam_set(t, s, false);
        }
        let hidden = [(18, 10), (18, 11)];
        for (i, &(t, s)) in hidden.iter().enumerate() {
            d.bam_set(t, s, true);
            let src = d.block(old[i].0, old[i].1).unwrap().to_vec();
            let b = d.block_mut(t, s).unwrap();
            b.copy_from_slice(&src);
            if i == 0 {
                (b[0], b[1]) = hidden[1];
            }
        }
        let (t, s, slot) = d.entry_location("HIDE").unwrap().unwrap();
        let b = d.block_mut(t, s).unwrap();
        (b[slot * 32 + 3], b[slot * 32 + 4]) = hidden[0];
        assert!(d.validate().unwrap().is_clean());

        let r = d.relaid().unwrap();
        assert_eq!(r.kept, ["HIDE"]);
        let n = &r.disk;
        assert_eq!(chain(n, "HIDE"), hidden);
        let e = n.find_entry("HIDE").unwrap().unwrap();
        assert_eq!(n.read_entry(&e).unwrap(), vec![5; 300]);
        assert!(n.validate().unwrap().is_clean());
        assert_eq!(n.blocks_free().unwrap(), d.blocks_free().unwrap());
        assert_eq!(names(n), names(&d), "the directory keeps its order");
    }

    fn names(d: &Disk) -> Vec<String> {
        d.directory().unwrap().into_iter().map(|e| e.name).collect()
    }

    #[test]
    fn rel_and_geos_files_are_written_again_too() {
        let mut d = Disk::format("RELS", "01");
        d.write_file("GAP", FileType::Prg, &[1; 254 * 30]).unwrap();
        let records: Vec<u8> = (0..100 * 50).map(|i| i as u8).collect();
        d.write_rel("DATA", 50, &records).unwrap();
        d.scratch("GAP").unwrap();
        let n = d.relaid().unwrap().disk;
        let e = n.find_entry("DATA").unwrap().unwrap();
        assert_eq!(n.read_rel(&e).unwrap().records.concat(), records);
        assert!(n.validate().unwrap().is_clean());
        assert_eq!(n.blocks_free().unwrap(), d.blocks_free().unwrap());
    }

    #[test]
    fn a_damaged_disk_or_a_partition_is_refused() {
        let mut d = fragmented();
        // F1's first block also in F3's chain: cross-linked.
        let f3 = chain(&d, "F3");
        let f1 = chain(&d, "F1");
        d.block_mut(f1[0].0, f1[0].1).unwrap()[..2].copy_from_slice(&[f3[1].0, f3[1].1]);
        assert!(matches!(d.relaid(), Err(Error::CannotRelay(_))));

        let mut p = Disk::format_d81("PART", "01");
        p.write_file("P", FileType::Prg, b"x").unwrap();
        let (t, s, slot) = p.entry_location("P").unwrap().unwrap();
        p.block_mut(t, s).unwrap()[slot * 32 + 2] = 0x85; // CBM partition
        let err = p.relaid().err().unwrap().to_string();
        assert!(err.contains("partition"), "{err}");

        // A loader that reads the directory block as the end of its data.
        let mut z = Disk::format("ZIP", "01");
        z.write_file("LOADER", FileType::Prg, &[1; 300]).unwrap();
        let c = chain(&z, "LOADER");
        z.block_mut(c[0].0, c[0].1).unwrap()[..2].copy_from_slice(&[18, 1]);
        z.bam_set(c[1].0, c[1].1, false);
        assert!(z.validate().unwrap().is_clean());
        let err = z.relaid().err().unwrap().to_string();
        assert!(err.contains("\"LOADER\" reads the disk's header"), "{err}");
    }
}
