//! Mending REL and GEOS files (DISK-07), which are more than one chain of
//! blocks, so that a fault needn't cost the whole file.
//!
//! A REL file is its data, one chain like any file's, and side sectors
//! that list the chain's blocks in order so the drive can jump to a record.
//! Each says what the other should be. When the data chain is sound, the
//! side sectors are written again from it. When the chain breaks but the
//! side sectors still list blocks past the break, those blocks are linked
//! back in. With both gone, the file ends at its last whole record.
//!
//! A GEOS VLIR file's first block is an index of up to 127 records, each a
//! chain. Nothing else says where a record is, so a record whose chain
//! breaks ends at its last readable block, and one that can't be read at all
//! becomes an empty record; the other records are untouched.

use super::*;

/// Side sectors in a group.
const GROUP: usize = 6;

/// A REL file as mending would leave it.
pub(super) struct RelMend {
    /// Its data blocks, in order.
    pub chain: Vec<(u8, u8)>,
    /// How many of them are linked back in from the side sectors' list.
    pub recovered: usize,
    /// The file ends early: the last block's link is to be `(0, end)`.
    pub end: Option<u8>,
    pub record_len: u8,
    pub reason: String,
}

/// A GEOS file's faults.
pub(super) struct GeosMend {
    pub vlir: bool,
    /// Records to end early, or for a sequential file the blocks to keep.
    pub cut: usize,
    /// Records to empty.
    pub emptied: usize,
    pub reason: String,
}

/// Why a mend is refused when it's no longer the one the plan showed.
const NOT_AS_PLANNED: &str =
    "a file this repair's earlier fixes changed: look at the disk again and repair what's left";

/// What a REL file's side sectors say, read as far as they can be.
struct Sides {
    /// The super side sector, where the file has one.
    super_block: Option<(u8, u8)>,
    /// The side sectors, in chain order.
    blocks: Vec<(u8, u8)>,
    /// The data blocks they list.
    pointers: Vec<(u8, u8)>,
    fault: Option<String>,
}

impl Disk {
    fn rel_sides(&self, e: &Entry) -> Sides {
        let mut sides = Sides {
            super_block: None,
            blocks: Vec::new(),
            pointers: Vec::new(),
            fault: None,
        };
        if e.side_track == 0 {
            sides.fault = Some("it has no side sectors".into());
            return sides;
        }
        let mut start = (e.side_track, e.side_sector);
        match self.block(start.0, start.1) {
            Ok(b) if b[2] == 0xFE => {
                sides.super_block = Some(start);
                start = (b[0], b[1]);
            }
            Ok(_) => {}
            Err(_) => {
                sides.fault = Some(format!(
                    "its side sector {}/{} is off the disk",
                    start.0, start.1
                ));
                return sides;
            }
        }
        let (chain, fault) = self.walk(start.0, start.1);
        sides.fault = fault.map(|f| format!("its side sectors can't all be read: {f}"));
        for &(t, s) in &chain {
            let Ok(b) = self.block(t, s) else { break };
            let listed = b[16..].chunks_exact(2).take_while(|p| p[0] != 0);
            sides.pointers.extend(listed.map(|p| (p[0], p[1])));
        }
        sides.blocks = chain;
        sides
    }

    /// What's wrong with the side sectors of a REL file whose data is
    /// `chain`, if anything.
    fn rel_side_fault(&self, e: &Entry, sides: &Sides, chain: &[(u8, u8)]) -> Option<String> {
        if let Some(f) = &sides.fault {
            return Some(f.clone());
        }
        if e.rel_record_len == 0 {
            return Some("its record length is missing from the directory".into());
        }
        let wants = self.side_sectors_for(chain.len());
        if sides.pointers != chain {
            return Some("its side sectors don't list its data blocks".into());
        }
        if wants != Some((sides.blocks.len(), sides.super_block.is_some())) {
            return Some("it has the wrong number of side sectors for its length".into());
        }
        for (i, &(t, s)) in sides.blocks.iter().enumerate() {
            let b = self.block(t, s).ok()?;
            let group =
                &sides.blocks[i / GROUP * GROUP..sides.blocks.len().min((i / GROUP + 1) * GROUP)];
            let listed = group
                .iter()
                .enumerate()
                .all(|(j, &(gt, gs))| (b[4 + 2 * j], b[5 + 2 * j]) == (gt, gs));
            if usize::from(b[2]) != i % GROUP || b[3] != e.rel_record_len || !listed {
                return Some(format!("its side sector {t}/{s} doesn't say which it is"));
            }
        }
        if let Some((t, s)) = sides.super_block {
            let b = self.block(t, s).ok()?;
            let firsts = sides.blocks.iter().step_by(GROUP).enumerate();
            let listed = firsts
                .clone()
                .all(|(g, &(gt, gs))| (b[3 + 2 * g], b[4 + 2 * g]) == (gt, gs));
            if !listed {
                return Some("its super side sector doesn't list its side sectors".into());
            }
        }
        None
    }

    /// How file `i`, a REL file, can be mended: `Ok(None)` when it's sound,
    /// and `Err` with the reason when it can't be.
    pub(super) fn rel_mend(
        &self,
        map: &BlockMap,
        i: usize,
        e: &Entry,
    ) -> std::result::Result<Option<RelMend>, String> {
        let (mut chain, mut fault) = self.walk(e.first_track, e.first_sector);
        if let Some(k) = chain.iter().position(|&b| self.is_dos_block(map, b)) {
            chain.truncate(k);
            fault = Some("its chain runs into the directory or BAM".into());
        }
        let sides = self.rel_sides(e);
        // Where the chain and the side sectors part, the side sectors are
        // right if the block they name links on to the next one they name:
        // then it's the link before that's wrong, and the chain has strayed
        // (into another file, perhaps).
        let strays = chain.iter().enumerate().position(|(k, &at)| {
            let Some(&(t, s)) = sides.pointers.get(k).filter(|&&p| p != at) else {
                return false;
            };
            self.block(t, s)
                .is_ok_and(|b| match sides.pointers.get(k + 1) {
                    Some(&(nt, ns)) => (b[0], b[1]) == (nt, ns),
                    None => b[0] == 0,
                })
        });
        if let Some(k) = strays {
            let other = map
                .files
                .iter()
                .enumerate()
                .find(|&(o, _)| o != i && map.chains[o].contains(&chain[k]));
            fault = Some(match other {
                Some((_, o)) => format!("its chain runs into \"{}\"", o.name),
                None => "its chain leaves the blocks its side sectors list".into(),
            });
            chain.truncate(k);
        }
        if chain.is_empty() {
            return Err(fault.unwrap_or_else(|| "it has no data blocks".into()));
        }
        let record_len = match e.rel_record_len {
            0 => {
                let first = sides.blocks.first();
                first
                    .and_then(|&(t, s)| Some(self.block(t, s).ok()?[3]))
                    .unwrap_or(0)
            }
            n => n,
        };
        if record_len == 0 {
            return Err("its record length is lost, and with it where each record starts".into());
        }

        // The side sectors may know blocks the chain no longer reaches (past
        // a break, or past a wiped block, which looks like the end of a
        // file): they have to agree with the chain as far as it goes, and
        // name blocks nothing else has.
        let more = sides.pointers.get(chain.len()..).unwrap_or(&[]);
        let agrees = !more.is_empty() && sides.pointers[..chain.len()] == chain[..];
        let mut seen: std::collections::HashSet<(u8, u8)> = chain.iter().copied().collect();
        let unclaimed = more.iter().all(|&(t, s)| {
            seen.insert((t, s))
                && map.get(t, s).is_some_and(|b| match b.owner {
                    Owner::None => true,
                    Owner::File(o) => o == i && !b.shared,
                    Owner::System => false,
                })
        });
        let mut recovered = 0;
        let mut end = None;
        let reason = if agrees && unclaimed {
            recovered = more.len();
            chain.extend_from_slice(more);
            let &(t, s) = chain.last().expect("not empty");
            // The last block says where the file ends, if it still can.
            if self.block(t, s).is_ok_and(|b| b[0] != 0) {
                end = Some(0xFF);
            }
            fault.or_else(|| Some("its chain ends before the blocks its side sectors list".into()))
        } else if fault.is_some() {
            // End on the last whole record.
            let len = usize::from(record_len);
            let whole = chain.len() * 254 / len * len;
            if whole == 0 {
                return Err("not one whole record of it can be read".into());
            }
            chain.truncate(whole.div_ceil(254));
            end = Some((whole - 254 * (chain.len() - 1) + 1) as u8);
            fault
        } else {
            self.rel_side_fault(e, &sides, &chain)
        };
        let Some(reason) = reason else {
            return Ok(None);
        };

        let Some((side_count, has_super)) = self.side_sectors_for(chain.len()) else {
            return Err(format!(
                "{reason}, and it's too long for this kind of disk's side sectors"
            ));
        };
        // Its old side sectors are freed first, so they count as room.
        let own = map.chains[i]
            .iter()
            .filter(|b| !chain.contains(b))
            .filter(|&&(t, s)| {
                map.get(t, s)
                    .is_some_and(|b| b.owner == Owner::File(i) && !b.shared)
            })
            .count();
        if blocks_free_for_copies(self, map) + own < side_count + usize::from(has_super) {
            return Err(format!(
                "{reason}, and there's no room to write new side sectors"
            ));
        }
        Ok(Some(RelMend {
            chain,
            recovered,
            end,
            record_len,
            reason,
        }))
    }

    /// Mend the REL file in directory slot `at`, as [`Disk::rel_mend`] says.
    ///
    /// `blocks` and `recovered` are what the plan said it would keep and
    /// link back in. The disk may have changed since, by the fixes before
    /// this one: if the mend would now be another one, nothing is done and
    /// the repair fails.
    pub(super) fn mend_rel(&mut self, at: Slot, blocks: usize, recovered: usize) -> Result<()> {
        let Some(index) = self.all_slots()?.iter().position(|(s, _)| *s == at) else {
            return Ok(());
        };
        let map = self.block_map();
        let e = map.files[index].clone();
        let m = match self.rel_mend(&map, index, &e) {
            Ok(Some(m)) if m.chain.len() == blocks && m.recovered == recovered => m,
            Ok(None) => return Ok(()),
            _ => return Err(Error::CannotEdit(NOT_AS_PLANNED)),
        };
        for (k, &(t, s)) in m.chain.iter().enumerate() {
            match (m.chain.get(k + 1), m.end) {
                (Some(&(nt, ns)), _) => self.block_mut(t, s)?[..2].copy_from_slice(&[nt, ns]),
                (None, Some(end)) => self.block_mut(t, s)?[..2].copy_from_slice(&[0, end]),
                (None, None) => {}
            }
            self.bam_set(t, s, true);
        }
        // Free what it had besides its data (old side sectors, and blocks
        // past its new end), then take blocks for the new side sectors.
        for &(t, s) in &map.chains[index] {
            // (A block another file has too stays that file's.)
            let own = map
                .get(t, s)
                .is_some_and(|b| b.owner == Owner::File(index) && !b.shared);
            if own && !m.chain.contains(&(t, s)) && self.bam_in_use(t) {
                self.bam_set(t, s, false);
            }
        }
        // Unlisted while its blocks are counted, so none of its old side
        // sectors' claims stand in the way.
        let kind = std::mem::replace(&mut self.slot_mut(at)?[2], 0);
        let cleared = self.block_map();
        self.slot_mut(at)?[2] = kind;
        let (side_count, has_super) = self
            .side_sectors_for(m.chain.len())
            .ok_or(Error::DiskFull)?;
        let mut free = free_for_copies(self, &cleared).filter(|b| !m.chain.contains(b));
        let mut take = || free.next().ok_or(Error::DiskFull);
        let super_block = if has_super { Some(take()?) } else { None };
        let side: Vec<(u8, u8)> = (0..side_count).map(|_| take()).collect::<Result<_>>()?;
        drop(free);
        for &(t, s) in side.iter().chain(&super_block) {
            self.bam_set(t, s, true);
        }
        self.write_side_sectors(super_block, &side, &m.chain, m.record_len)?;

        let total = (m.chain.len() + side.len() + usize::from(has_super)) as u16;
        let (st, ss) = super_block.unwrap_or(side[0]);
        let slot = self.slot_mut(at)?;
        slot[21..24].copy_from_slice(&[st, ss, m.record_len]);
        slot[30..32].copy_from_slice(&total.to_le_bytes());
        Ok(())
    }

    /// How file `i`, a GEOS file, can be mended: `Ok(None)` when its chains
    /// are sound, and `Err` with the reason when it can't be.
    pub(super) fn geos_mend(
        &self,
        map: &BlockMap,
        e: &Entry,
    ) -> std::result::Result<Option<GeosMend>, String> {
        // Where a chain stops being readable, and why.
        let broken = |t: u8, s: u8| -> Option<(usize, String)> {
            let (chain, fault) = self.walk(t, s);
            match chain.iter().position(|&b| self.is_dos_block(map, b)) {
                Some(k) => Some((k, "a chain runs into the directory or BAM".to_string())),
                None => fault.map(|f| (chain.len(), f)),
            }
        };
        if e.rel_record_len != 1 {
            // A sequential GEOS file: one chain, and an info block.
            return match broken(e.first_track, e.first_sector) {
                None => Ok(None),
                Some((0, reason)) => Err(reason),
                Some((keep, reason)) => Ok(Some(GeosMend {
                    vlir: false,
                    cut: keep,
                    emptied: 0,
                    reason,
                })),
            };
        }
        let index = self.block(e.first_track, e.first_sector).map_err(|_| {
            format!(
                "VLIR index {}/{} is off the disk",
                e.first_track, e.first_sector
            )
        })?;
        let mut mend = GeosMend {
            vlir: true,
            cut: 0,
            emptied: 0,
            reason: String::new(),
        };
        for pair in index[2..].chunks_exact(2) {
            match (pair[0], pair[1]) {
                (0, 0) => break,
                (0, _) => continue,
                (t, s) => {
                    let Some((keep, reason)) = broken(t, s) else {
                        continue;
                    };
                    if keep == 0 {
                        mend.emptied += 1;
                    } else {
                        mend.cut += 1;
                    }
                    if mend.reason.is_empty() {
                        mend.reason = reason;
                    }
                }
            }
        }
        Ok((mend.cut + mend.emptied > 0).then_some(mend))
    }

    /// Mend the GEOS file in directory slot `at`, as [`Disk::geos_mend`]
    /// says. `cut` and `emptied` are the plan's, as in [`Disk::mend_rel`].
    pub(super) fn mend_geos(&mut self, at: Slot, cut: usize, emptied: usize) -> Result<()> {
        let Some(index) = self.all_slots()?.iter().position(|(s, _)| *s == at) else {
            return Ok(());
        };
        let before = self.block_map();
        let e = before.files[index].clone();
        match self.geos_mend(&before, &e) {
            Ok(Some(m)) if m.cut == cut && m.emptied == emptied => {}
            Ok(None) => return Ok(()),
            _ => return Err(Error::CannotEdit(NOT_AS_PLANNED)),
        }
        // The readable part of the chain from (`t`, `s`).
        let readable = |d: &Disk, t: u8, s: u8| -> Vec<(u8, u8)> {
            let (mut chain, _) = d.walk(t, s);
            if let Some(k) = chain.iter().position(|&b| d.is_dos_block(&before, b)) {
                chain.truncate(k);
            }
            chain
        };
        let sound = |d: &Disk, t: u8, s: u8, chain: &[(u8, u8)]| {
            let (whole, fault) = d.walk(t, s);
            fault.is_none() && whole.len() == chain.len()
        };
        if e.rel_record_len != 1 {
            let chain = readable(self, e.first_track, e.first_sector);
            self.end_chain(&chain)?;
        } else {
            let index = self.block(e.first_track, e.first_sector)?.to_vec();
            for (r, pair) in index[2..].chunks_exact(2).enumerate() {
                match (pair[0], pair[1]) {
                    (0, 0) => break,
                    (0, _) => continue,
                    (t, s) => {
                        let chain = readable(self, t, s);
                        if chain.is_empty() {
                            let at = 2 + 2 * r;
                            let index = self.block_mut(e.first_track, e.first_sector)?;
                            index[at..at + 2].copy_from_slice(&[0, 0xFF]);
                        } else if !sound(self, t, s, &chain) {
                            self.end_chain(&chain)?;
                        }
                    }
                }
            }
        }
        let after = self.block_map();
        for &(t, s) in &before.chains[index] {
            let unused = after.get(t, s).is_some_and(|b| b.owner == Owner::None);
            if unused && self.bam_in_use(t) && !self.boot_blocks().contains(&(t, s)) {
                self.bam_set(t, s, false);
            }
        }
        let blocks = (after.chains[index].len() as u16).to_le_bytes();
        self.slot_mut(at)?[30..32].copy_from_slice(&blocks);
        Ok(())
    }
}
