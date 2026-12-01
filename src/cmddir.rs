//! CMD native subdirectories (FMT-14).
//!
//! A CMD native partition (a DNP, or the native partition of a D2M) can hold
//! subdirectories, as a hard disk does. A subdirectory is a directory entry
//! of type `DIR` (6) whose start block is the subdirectory's **header**,
//! laid out like the partition's own header at 1/1:
//!
//! - bytes 0-1: the first block of the subdirectory's directory;
//! - byte 2: `H`; 4-19: its name; 22-23: its ID; 25-26: the DOS type;
//! - 32-33: this header's own track and sector;
//! - 34-35: the parent directory's header (1/1 for the top);
//! - 36-38: the parent's directory block, and the entry's offset in it.
//!
//! Its directory blocks are chained from the header like any directory, so
//! the `DIR` entry's own chain is the header and then the directory blocks.
//! Its files' blocks can be anywhere in the partition.
//!
//! [`Disk::directory`] lists the top directory only. [`Disk::tree`] lists
//! everything, each subdirectory's files after its entry, with their paths;
//! the block map, validate and repair see every file.

use crate::directory::{Entry, FileType, SLOTS_PER_SECTOR, SLOT_SIZE};
use crate::disk::Disk;
use crate::error::Result;
use crate::geometry::Geometry;

/// How deep subdirectories may nest before they're taken to be a loop.
const MAX_DEPTH: usize = 32;

/// A directory slot: track, sector and slot number (0 to 7).
pub(crate) type Slot = (u8, u8, usize);

/// One entry of the whole tree, from [`Disk::tree`].
#[derive(Debug, Clone)]
pub struct TreeEntry {
    /// The entry, named by itself.
    pub entry: Entry,
    /// Its path: the subdirectories it's in, then its name, joined by `/`
    /// (just its name in the top directory).
    pub path: String,
    /// How many subdirectories deep it is (0 in the top directory).
    pub depth: usize,
}

impl Disk {
    /// Whether `e` is a CMD native subdirectory (type `DIR`).
    pub fn is_subdirectory(&self, e: &Entry) -> bool {
        matches!(self.geometry(), Geometry::CmdNative { .. }) && e.file_type == FileType::Other(6)
    }

    /// The used slots of the directory whose first block is (`track`,
    /// `sector`), as far as its chain can be followed.
    fn slots_from(&self, track: u8, sector: u8) -> Vec<(Slot, Entry)> {
        let (chain, _) = self.walk(track, sector);
        let mut out = Vec::new();
        for (t, s) in chain {
            let Ok(b) = self.block(t, s) else { break };
            for i in 0..SLOTS_PER_SECTOR {
                let raw: &[u8; SLOT_SIZE] =
                    b[i * SLOT_SIZE..][..SLOT_SIZE].try_into().expect("a slot");
                let e = Entry::parse(raw);
                if e.is_used() {
                    out.push(((t, s, i), e));
                }
            }
        }
        out
    }

    /// The entries of subdirectory `dir`, in order, as far as its
    /// directory can be read. Empty for an entry that isn't a subdirectory.
    pub fn subdirectory(&self, dir: &Entry) -> Vec<Entry> {
        self.subdirectory_slots(dir)
            .into_iter()
            .map(|(_, e)| e)
            .collect()
    }

    fn subdirectory_slots(&self, dir: &Entry) -> Vec<(Slot, Entry)> {
        if !self.is_subdirectory(dir) {
            return Vec::new();
        }
        match self.block(dir.first_track, dir.first_sector) {
            Ok(h) if h[0] != 0 => self.slots_from(h[0], h[1]),
            _ => Vec::new(),
        }
    }

    /// Every entry on the disk: the top directory's, each subdirectory
    /// followed by what's in it, with their paths. On a disk without
    /// subdirectories, it's [`Disk::directory`].
    pub fn tree(&self) -> Result<Vec<TreeEntry>> {
        let mut out = Vec::new();
        let mut seen = Vec::new();
        for e in self.directory()? {
            self.descend(e, String::new(), 0, &mut seen, &mut |t| out.push(t));
        }
        Ok(out)
    }

    fn descend(
        &self,
        e: Entry,
        parent: String,
        depth: usize,
        seen: &mut Vec<(u8, u8)>,
        out: &mut dyn FnMut(TreeEntry),
    ) {
        let path = format!("{parent}{}", e.name);
        let sub = self.is_subdirectory(&e)
            && depth < MAX_DEPTH
            && !seen.contains(&(e.first_track, e.first_sector));
        let inside = if sub {
            seen.push((e.first_track, e.first_sector));
            self.subdirectory(&e)
        } else {
            Vec::new()
        };
        out(TreeEntry {
            entry: e,
            path: path.clone(),
            depth,
        });
        for f in inside {
            self.descend(f, format!("{path}/"), depth + 1, seen, out);
        }
    }

    /// The entry at `path` (`DIR/NAME`, or a name in the top directory),
    /// matched without regard to case, as [`Disk::find_entry`] matches.
    pub fn find_path(&self, path: &str) -> Result<Option<Entry>> {
        let target = path.to_ascii_uppercase();
        Ok(self
            .tree()?
            .into_iter()
            .find(|t| t.path.to_ascii_uppercase() == target)
            .map(|t| t.entry))
    }

    /// The slots of every entry inside subdirectories (not the top
    /// directory's), each named by its path. The block map and repair put
    /// these after the top directory's entries.
    pub(crate) fn nested_slots(&self) -> Vec<(Slot, Entry)> {
        let mut out = Vec::new();
        if !matches!(self.geometry(), Geometry::CmdNative { .. }) {
            return out;
        }
        let mut seen = Vec::new();
        let mut todo: Vec<(Entry, String, usize)> = self
            .directory()
            .unwrap_or_default()
            .into_iter()
            .filter(|e| self.is_subdirectory(e))
            .map(|e| (e, String::new(), 1))
            .collect();
        todo.reverse();
        while let Some((dir, parent, depth)) = todo.pop() {
            if depth > MAX_DEPTH || seen.contains(&(dir.first_track, dir.first_sector)) {
                continue;
            }
            seen.push((dir.first_track, dir.first_sector));
            let prefix = format!("{parent}{}/", dir.name);
            let mut subs = Vec::new();
            for (slot, mut e) in self.subdirectory_slots(&dir) {
                if self.is_subdirectory(&e) {
                    subs.push((e.clone(), prefix.clone(), depth + 1));
                }
                e.name = format!("{prefix}{}", e.name);
                out.push((slot, e));
            }
            todo.extend(subs.into_iter().rev());
        }
        out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A CMD native disk with nothing on it.
    pub(crate) fn blank() -> Disk {
        let mut d = vec![0u8; 1_658_880];
        let at = |t: usize, s: usize| ((t - 1) * 256 + s) * 256;
        d[at(1, 1)..at(1, 1) + 3].copy_from_slice(&[1, 34, b'H']);
        d[at(1, 1) + 4..at(1, 1) + 8].copy_from_slice(b"CMD\xA0");
        d[at(1, 2) + 8] = 25; // last track
        d[at(1, 34) + 1] = 0xFF;
        for t in 1..=25usize {
            let bitmap = if t <= 7 {
                at(1, 2) + 0x20 + (t - 1) * 32
            } else {
                at(1, 3 + (t - 8) / 8) + ((t - 8) % 8) * 32
            };
            d[bitmap..bitmap + 32].fill(0xFF);
        }
        let mut disk = Disk::load(d).unwrap();
        for s in 0..35 {
            disk.bam_set(1, s, true);
        }
        disk
    }

    /// Make subdirectory `name` in the directory whose header is `parent`
    /// (1/1 for the top), as CMD DOS's `MD` does: a header and one
    /// directory block. Returns the header's track and sector.
    pub(crate) fn make_dir(d: &mut Disk, parent: (u8, u8), name: &str) -> (u8, u8) {
        let at = put(d, parent, name, &[0; 300]);
        let e = entry_at(d, at);
        let header = (e.first_track, e.first_sector);
        let chain = d.file_block_chain(header.0, header.1).unwrap();
        let b = d.block_mut(chain[1].0, chain[1].1).unwrap();
        b.fill(0);
        b[1] = 0xFF;
        let h = d.block_mut(header.0, header.1).unwrap();
        h[2..].fill(0);
        h[2] = b'H';
        h[4..20].copy_from_slice(&crate::petscii::encode_field(name, 16));
        (h[0x20], h[0x21]) = header;
        (h[0x22], h[0x23]) = parent;
        (h[0x24], h[0x25], h[0x26]) = (at.0, at.1, (at.2 * SLOT_SIZE) as u8);
        d.block_mut(at.0, at.1).unwrap()[at.2 * SLOT_SIZE + 2] = 0x86;
        header
    }

    /// Write a file into the directory whose header is `dir`: written to
    /// the top directory, then its entry moved. Returns its slot.
    pub(crate) fn put(d: &mut Disk, dir: (u8, u8), name: &str, data: &[u8]) -> Slot {
        d.write_file(name, FileType::Prg, data).unwrap();
        let from = d.entry_location(name).unwrap().unwrap();
        if dir == (1, 1) {
            return from;
        }
        let raw = d.block(from.0, from.1).unwrap()[from.2 * SLOT_SIZE..][..SLOT_SIZE].to_vec();
        d.block_mut(from.0, from.1).unwrap()[from.2 * SLOT_SIZE..][..SLOT_SIZE].fill(0);
        let h = d.block(dir.0, dir.1).unwrap();
        let (t, s) = (h[0], h[1]);
        let b = d.block_mut(t, s).unwrap();
        let i = (0..SLOTS_PER_SECTOR)
            .find(|&i| b[i * SLOT_SIZE + 2] == 0)
            .expect("room in the subdirectory's first block");
        b[i * SLOT_SIZE + 2..][..SLOT_SIZE - 2].copy_from_slice(&raw[2..]);
        (t, s, i)
    }

    fn entry_at(d: &Disk, (t, s, i): Slot) -> Entry {
        Entry::parse(
            d.block(t, s).unwrap()[i * SLOT_SIZE..][..SLOT_SIZE]
                .try_into()
                .unwrap(),
        )
    }

    /// TOP, TOOLS/ (EDIT, DEEP/ (INNER)), LAST.
    pub(crate) fn nested() -> Disk {
        let mut d = blank();
        put(&mut d, (1, 1), "TOP", &[1; 600]);
        let tools = make_dir(&mut d, (1, 1), "TOOLS");
        put(&mut d, tools, "EDIT", &[2; 1000]);
        let deep = make_dir(&mut d, tools, "DEEP");
        put(&mut d, deep, "INNER", &[3; 100]);
        put(&mut d, (1, 1), "LAST", &[4; 10]);
        d
    }

    #[test]
    fn the_tree_lists_each_subdirectory_after_its_entry() {
        let d = nested();
        let names: Vec<String> = d.directory().unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["TOP", "TOOLS", "LAST"]);
        let tree: Vec<(String, usize)> = d
            .tree()
            .unwrap()
            .into_iter()
            .map(|t| (t.path, t.depth))
            .collect();
        assert_eq!(
            tree,
            [
                ("TOP".into(), 0),
                ("TOOLS".into(), 0),
                ("TOOLS/EDIT".into(), 1),
                ("TOOLS/DEEP".into(), 1),
                ("TOOLS/DEEP/INNER".into(), 2),
                ("LAST".into(), 0),
            ]
        );
        let tools = d.find_entry("TOOLS").unwrap().unwrap();
        assert!(d.is_subdirectory(&tools));
        assert_eq!(tools.file_type.mnemonic(), "dir");
        let inside = d.subdirectory(&tools);
        assert_eq!(inside[0].name, "EDIT");
        assert_eq!(d.read_entry(&inside[0]).unwrap(), vec![2; 1000]);
    }

    #[test]
    fn a_subdirectory_that_contains_itself_is_listed_once() {
        let mut d = nested();
        let tools = d.find_entry("TOOLS").unwrap().unwrap();
        let header = (tools.first_track, tools.first_sector);
        let loop_at = put(&mut d, header, "AGAIN", b"x");
        let b = d.block_mut(loop_at.0, loop_at.1).unwrap();
        let o = loop_at.2 * SLOT_SIZE;
        (b[o + 2], b[o + 3], b[o + 4]) = (0x86, header.0, header.1);
        let tree = d.tree().unwrap();
        assert_eq!(tree.iter().filter(|t| t.path == "TOOLS/EDIT").count(), 1);
        assert!(tree.iter().any(|t| t.path == "TOOLS/AGAIN"));
        assert_eq!(
            d.nested_slots()
                .iter()
                .filter(|(_, e)| e.name == "TOOLS/EDIT")
                .count(),
            1
        );
    }

    #[test]
    fn the_block_map_and_validate_see_files_in_subdirectories() {
        let d = nested();
        let map = d.block_map();
        let names: Vec<&str> = map.files.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "TOP",
                "TOOLS",
                "LAST",
                "TOOLS/EDIT",
                "TOOLS/DEEP",
                "TOOLS/DEEP/INNER"
            ]
        );
        assert!(map.problems.is_empty(), "{:?}", map.problems);
        // A subdirectory owns its header and directory block.
        assert_eq!(map.chains[1].len(), 2);
        assert_eq!(map.chains[3].len(), 4); // 1000 bytes
        let report = d.validate().unwrap();
        assert!(report.is_clean());
        assert_eq!(report.blocks_used, 3 + 2 + 1 + 4 + 2 + 1);
        // Nothing is lost, so repair has nothing to free.
        let plan = d.repair_plan();
        assert!(plan.choices.is_empty(), "{:?}", plan.choices);
        assert!(plan.notes.is_empty(), "{:?}", plan.notes);
    }

    #[test]
    fn repair_frees_lost_blocks_and_keeps_subdirectory_files() {
        let mut d = nested();
        d.bam_set(20, 7, true); // lost: no file has it
        let plan = d.repair_plan();
        assert_eq!(plan.choices.len(), 1, "{:?}", plan.choices);
        assert!(plan.choices[0].apply, "safe: every file is accounted for");
        d.repair(&plan).unwrap();
        assert!(!d.bam_is_allocated(20, 7).unwrap());
        let tree = d.tree().unwrap();
        let inner = tree.iter().find(|t| t.path == "TOOLS/DEEP/INNER").unwrap();
        assert_eq!(d.read_entry(&inner.entry).unwrap(), vec![3; 100]);
        assert!(d.repair_plan().choices.is_empty());
    }

    #[test]
    fn a_damaged_file_in_a_subdirectory_is_repaired_where_it_is() {
        let mut d = nested();
        let tree = d.tree().unwrap();
        let edit = &tree.iter().find(|t| t.path == "TOOLS/EDIT").unwrap().entry;
        let chain = d
            .file_block_chain(edit.first_track, edit.first_sector)
            .unwrap();
        // Its second block's link points off the disk.
        d.block_mut(chain[1].0, chain[1].1).unwrap()[..2].copy_from_slice(&[200, 0]);
        let plan = d.repair_plan();
        let fix = plan
            .choices
            .iter()
            .find(|c| c.fix.to_string().contains("TOOLS/EDIT"));
        assert!(fix.is_some(), "{:?}", plan.choices);
        d.repair(&plan).unwrap();
        let tree = d.tree().unwrap();
        let edit = &tree.iter().find(|t| t.path == "TOOLS/EDIT").unwrap().entry;
        assert_eq!(d.read_entry(edit).unwrap().len(), 2 * 254);
        assert_eq!(edit.blocks, 2);
        assert!(d.validate().unwrap().is_clean());
        // The other files are as they were.
        let top = d.find_entry("TOP").unwrap().unwrap();
        assert_eq!(d.read_entry(&top).unwrap(), vec![1; 600]);
    }

    #[test]
    fn only_an_empty_subdirectory_can_be_scratched() {
        let mut d = nested();
        let before = d.as_bytes().to_vec();
        assert!(matches!(
            d.scratch("TOOLS"),
            Err(crate::Error::SubdirectoryNotEmpty)
        ));
        assert!(d.as_bytes() == before);
        let mut d = blank();
        make_dir(&mut d, (1, 1), "EMPTY");
        let free = d.blocks_free().unwrap();
        d.scratch("EMPTY").unwrap();
        assert_eq!(d.blocks_free().unwrap(), free + 2);
    }
}
