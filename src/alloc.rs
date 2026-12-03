//! Where new blocks go: laid out as a Commodore drive lays them out, so a
//! disk Sector64 writes is the disk the drive itself would have written.
//!
//! DOS leaves a gap between one block of a file and the next on a track,
//! the **interleave**: 10 sectors on a 1541, 6 on a 1571 and an 8050, 5 on
//! an 8250, and none (1) on a 1581 or a CMD native partition, which read a
//! whole track at once. How much it matters depends on the loader. With
//! the stock KERNAL a C64 takes about three turns of the disk to receive
//! each block, so the drive keeps up whatever the layout: measured in VICE
//! with true drive emulation, a 40-block file loads within a few percent of
//! the same time at any interleave from 1 to 20 (about 0.62 s a block on a
//! PAL C64). Fast loaders and copiers, which move blocks much quicker,
//! are the ones a layout suits or doesn't.
//!
//! - A file's **first block** goes on the track nearest the directory that
//!   has room (the lower one first, when two are as near), in its first
//!   free sector.
//! - Each **next block** goes the interleave further on, on the same track
//!   while it has room. Past the end of the track the count wraps, one
//!   sector short (as DOS does, which spreads a track's blocks out over
//!   successive turns). If that sector is taken, the next free one after it.
//! - When a track is full, the file moves on to the next track away from
//!   the directory, keeping the same count. Past the last track it goes on
//!   from the other side of the directory, counting from sector 0 again.
//! - **Directory blocks** go 3 apart on the directory track (1 on a 1581).
//!
//! This is how VICE's `c1541` writes files, and `tests/c1541_alloc.rs`
//! checks that the two put every block in the same place.
//!
//! A **CMD native** partition is filled from the start instead: a file's
//! first block is the first free block from track 1 sector 64 (track 1
//! holds files too, past the first 64 sectors, which are the header's, the
//! BAM's and the directory's), and each next block the next free one after
//! it, track after track. Directory blocks go on from 1/34, one after
//! another. `c1541` writes a D2M so (`tests/c1541_d2m_write.rs`), and the
//! CMD drive that wrote the real D2M sample left the same pattern.

use crate::disk::Disk;
use crate::error::{Error, Result};
use crate::geometry::Geometry;

/// The sectors at the start of a CMD native partition's track 1 kept for
/// its header, BAM and directory; files go after them.
const CMD_DIRECTORY_AREA: u16 = 64;

impl Disk {
    /// The sectors between one block of a file and the next on a track.
    pub(crate) fn interleave(&self) -> u8 {
        match self.geometry() {
            Geometry::Cbm1541 { .. } => 10,
            Geometry::Cbm1571 | Geometry::Cbm8050 => 6,
            Geometry::Cbm8250 => 5,
            Geometry::Cbm1581 | Geometry::CmdNative { .. } => 1,
        }
    }

    /// The sectors between one directory block and the next.
    fn dir_interleave(&self) -> u8 {
        match self.geometry() {
            Geometry::Cbm1581 | Geometry::CmdNative { .. } => 1,
            _ => 3,
        }
    }

    fn sectors_on(&self, track: u8) -> u16 {
        self.geometry().sector_count(track).unwrap_or(0)
    }

    /// The first free sector on `track` from `from` on, wrapping round.
    fn free_from(&self, track: u8, from: u16) -> Option<u8> {
        let spt = self.sectors_on(track);
        (0..spt)
            .map(|i| ((from + i) % spt) as u8)
            .find(|&s| self.bam_is_free(track, s))
    }

    /// Allocate a block for new data, marking it used. With `after`, the
    /// block before it in the same file (or the same write), it's the next
    /// block in the drive's own layout; without, the first block of a file.
    /// See the [module](self) docs.
    pub(crate) fn allocate_data_block(&mut self, after: Option<(u8, u8)>) -> Result<(u8, u8)> {
        let dir = self.dir_track();
        let last = self.track_count();
        if matches!(self.geometry(), Geometry::CmdNative { .. }) {
            // From the block before (or the very start) on, then round
            // from the start again.
            let (from_t, from_s) = after.map_or((1, 0), |(t, s)| (t, u16::from(s) + 1));
            let found = (from_t..=last)
                .map(|t| (t, if t == from_t { from_s } else { 0 }))
                .chain((1..=from_t).map(|t| (t, 0)))
                .find_map(|(t, from)| {
                    let from = if t == dir {
                        from.max(CMD_DIRECTORY_AREA)
                    } else {
                        from
                    };
                    (from..self.sectors_on(t))
                        .map(|s| s as u8)
                        .find(|&s| self.bam_is_free(t, s))
                        .map(|s| (t, s))
                });
            let (t, s) = found.ok_or(Error::DiskFull)?;
            self.bam_set(t, s, true);
            return Ok((t, s));
        }
        let found = match after {
            None => {
                // Nearest the directory, the lower track first.
                let reach = (dir - 1).max(last - dir);
                (1..=reach)
                    .flat_map(|d| [dir.checked_sub(d), dir.checked_add(d)])
                    .flatten()
                    .filter(|&t| t >= 1 && t <= last)
                    .find_map(|t| Some((t, self.free_from(t, 0)?)))
            }
            Some((track, sector)) => {
                let below: Vec<u8> = (1..dir).rev().collect();
                let above: Vec<u8> = (dir + 1..=last).collect();
                // On from this track, away from the directory; then the
                // other side, counting from sector 0 again; then back to
                // the tracks this side skipped.
                let (this, other) = if track < dir {
                    (below, above)
                } else {
                    (above, below)
                };
                let i = this.iter().position(|&t| t == track).unwrap_or(0);
                let step = u16::from(self.interleave());
                let on = this[i..].iter().map(|&t| (t, u16::from(sector)));
                let over = other.iter().chain(&this[..i]).map(|&t| (t, 0));
                on.chain(over).find_map(|(t, from)| {
                    let next = wrap(from + step, self.sectors_on(t));
                    Some((t, self.free_from(t, next)?))
                })
            }
        };
        let (t, s) = found.ok_or(Error::DiskFull)?;
        self.bam_set(t, s, true);
        Ok((t, s))
    }

    /// Allocate `n` blocks (at least one) for a new file, each after the
    /// one before.
    pub(crate) fn allocate_chain(&mut self, n: usize) -> Result<Vec<(u8, u8)>> {
        let mut chain: Vec<(u8, u8)> = Vec::with_capacity(n.max(1));
        for _ in 0..n.max(1) {
            let at = self.allocate_data_block(chain.last().copied())?;
            chain.push(at);
        }
        Ok(chain)
    }

    /// Allocate a directory block after `after`, on the directory track.
    pub(crate) fn allocate_dir_block(&mut self, after: u8) -> Result<(u8, u8)> {
        let dir = self.dir_track();
        let next = wrap(
            u16::from(after) + u16::from(self.dir_interleave()),
            self.sectors_on(dir),
        );
        let s = self.free_from(dir, next).ok_or(Error::DirectoryFull)?;
        self.bam_set(dir, s, true);
        Ok((dir, s))
    }
}

/// A sector count past the end of a track of `spt` sectors, wrapped round
/// one short, as DOS does.
fn wrap(sector: u16, spt: u16) -> u16 {
    if spt == 0 {
        return 0;
    }
    if sector < spt {
        return sector;
    }
    let s = sector - spt;
    (if s > 0 { s - 1 } else { 0 }) % spt
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FileType;

    fn chain(d: &Disk, name: &str) -> Vec<(u8, u8)> {
        let e = d.find_entry(name).unwrap().unwrap();
        d.file_block_chain(e.first_track, e.first_sector).unwrap()
    }

    #[test]
    fn a_1541_file_is_laid_out_ten_sectors_apart() {
        let mut d = Disk::format("alloc", "01");
        d.write_file("A", FileType::Prg, &[7; 254 * 24]).unwrap();
        let c = chain(&d, "A");
        let sectors: Vec<u8> = c.iter().take(21).map(|&(_, s)| s).collect();
        assert!(c[..21].iter().all(|&(t, _)| t == 17));
        assert_eq!(
            sectors,
            [0, 10, 20, 8, 18, 6, 16, 4, 14, 2, 12, 1, 11, 3, 13, 5, 15, 7, 17, 9, 19]
        );
        // Then on to the next track away from the directory.
        assert_eq!(&c[21..], [(16, 7), (16, 17), (16, 5)]);

        // The next file starts as near the directory as there's room.
        d.write_file("B", FileType::Prg, &[1; 300]).unwrap();
        assert_eq!(chain(&d, "B"), [(19, 0), (19, 10)]);
    }

    #[test]
    fn the_wrap_is_one_short() {
        assert_eq!(wrap(20, 21), 20);
        assert_eq!(wrap(21, 21), 0);
        assert_eq!(wrap(22, 21), 0);
        assert_eq!(wrap(30, 21), 8);
    }
}
