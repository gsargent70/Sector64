//! Partitions in CMD images (FMT-25): the FD-series floppies (D1M, D2M and
//! D4M) and CMD hard drives (DHD).
//!
//! Each of these holds up to 31 (a floppy) or 254 (a hard drive) partitions,
//! listed in a **partition table** in the device's system area. A partition
//! is a disk in itself: a 1541, 1571 or 1581 disk block for block, or a CMD
//! native one (256 blocks a track). [`table`] reads the list,
//! [`Disk::load_partition`] opens one, and [`build`] makes a new image from
//! disks.
//!
//! The layout, from published descriptions and the two D2Ms in the samples:
//!
//! - **A floppy** has 81 tracks of 40 (D1M), 80 (D2M) or 160 (D4M) blocks.
//!   The last track is the system area: its block 5 names the device, and
//!   blocks 8 to 11 are the table.
//! - **A hard drive** has a configuration block that ends in `CMD HD  `, 1520
//!   bytes into some 64 KB step of the drive; two bytes just before it say
//!   where the table is, in blocks from that step. The table is 32 blocks.
//! - **A table entry** is 32 bytes, 8 to a block, like a directory's: the
//!   type at 2, the name at 5, where it starts at `$15` and its size at
//!   `$1D`, each three bytes, high byte first, counted in 512-byte sectors.
//!   Entry 0 is the system area itself.
//!
//! No DHD, D1M or D4M file was to hand when this was written, and no other
//! program here makes them, so those are tested with images [`build`] makes
//! from the published layout.

use crate::disk::Disk;
use crate::error::{Error, Result};
use crate::geometry::Geometry;
use crate::petscii;

/// The kinds of image that hold partitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerKind {
    /// A CMD FD double-density floppy, 800 KB.
    D1m,
    /// A CMD FD-2000 floppy, 1.6 MB.
    D2m,
    /// A CMD FD-4000 floppy, 3.2 MB.
    D4m,
    /// A CMD hard drive.
    Dhd,
}

impl ContainerKind {
    pub fn name(self) -> &'static str {
        match self {
            ContainerKind::D1m => "D1M",
            ContainerKind::D2m => "D2M",
            ContainerKind::D4m => "D4M",
            ContainerKind::Dhd => "DHD",
        }
    }

    /// Blocks on a floppy's track.
    fn track(self) -> Option<usize> {
        match self {
            ContainerKind::D1m => Some(40),
            ContainerKind::D2m => Some(80),
            ContainerKind::D4m => Some(160),
            ContainerKind::Dhd => None,
        }
    }
}

/// What a partition is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartitionKind {
    Native,
    Cbm1541,
    Cbm1571,
    Cbm1581,
    Cpm1581,
    PrintBuffer,
    Foreign,
    System,
    Other(u8),
}

impl PartitionKind {
    fn from_byte(b: u8) -> PartitionKind {
        match b {
            1 => PartitionKind::Native,
            2 => PartitionKind::Cbm1541,
            3 => PartitionKind::Cbm1571,
            4 => PartitionKind::Cbm1581,
            5 => PartitionKind::Cpm1581,
            6 => PartitionKind::PrintBuffer,
            7 => PartitionKind::Foreign,
            0xFF => PartitionKind::System,
            n => PartitionKind::Other(n),
        }
    }

    pub fn name(self) -> String {
        match self {
            PartitionKind::Native => "native".into(),
            PartitionKind::Cbm1541 => "1541".into(),
            PartitionKind::Cbm1571 => "1571".into(),
            PartitionKind::Cbm1581 => "1581".into(),
            PartitionKind::Cpm1581 => "1581 CP/M".into(),
            PartitionKind::PrintBuffer => "print buffer".into(),
            PartitionKind::Foreign => "foreign".into(),
            PartitionKind::System => "system".into(),
            PartitionKind::Other(n) => format!("type {n}"),
        }
    }

    /// Whether it holds a Commodore disk this crate reads.
    pub fn is_disk(self) -> bool {
        matches!(
            self,
            PartitionKind::Native
                | PartitionKind::Cbm1541
                | PartitionKind::Cbm1571
                | PartitionKind::Cbm1581
        )
    }
}

/// One entry of a partition table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partition {
    /// Its number, as CMD DOS's `CP` takes it: its place in the table.
    pub number: u8,
    pub kind: PartitionKind,
    pub name: String,
    pub name_raw: [u8; 16],
    /// Where it starts in the image, in bytes.
    pub offset: usize,
    /// Its size in 256-byte blocks.
    pub blocks: u32,
}

/// An image's partition table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub kind: ContainerKind,
    /// Every partition but the system area, in table order.
    pub partitions: Vec<Partition>,
}

impl Table {
    /// The first partition that holds a disk.
    pub fn first_disk(&self) -> Option<&Partition> {
        self.partitions.iter().find(|p| p.kind.is_disk())
    }

    pub fn get(&self, number: u8) -> Option<&Partition> {
        self.partitions.iter().find(|p| p.number == number)
    }
}

const ENTRY: usize = 32;
const BLOCK: usize = 256;
/// Where a hard drive's configuration block ends in `CMD HD  `, and the two
/// bytes that say where the table is, from the start of a 64 KB step.
const HD_STEP: usize = 0x10000;
const HD_SIGNATURE: usize = 0x5F0;
const HD_TABLE_AT: usize = 0x5E6;
const HD_MAGIC: &[u8; 16] = b"CMD HD  \x8D\x03\x88\x8E\x02\x88\xEA\x60";
const HD_TABLE_BLOCKS: usize = 32;
/// The system area of a hard drive, in 512-byte sectors.
const HD_SYSTEM: usize = 0x90;
const FD_NAME: &[u8; 16] = b"CMD FD SERIES   ";

fn floppy(len: usize) -> Option<ContainerKind> {
    [ContainerKind::D1m, ContainerKind::D2m, ContainerKind::D4m]
        .into_iter()
        .find(|k| {
            let blocks = 81 * k.track().expect("a floppy");
            // With or without a byte of read status per block after it.
            len == blocks * BLOCK || len == blocks * (BLOCK + 1)
        })
}

/// The partition table of a CMD image, if `bytes` is one.
pub fn table(bytes: &[u8]) -> Option<Table> {
    let (kind, at, blocks, limit) = match floppy(bytes.len()) {
        Some(kind) => {
            let track = kind.track().expect("a floppy");
            (kind, (80 * track + 8) * BLOCK, 4, 81 * track * BLOCK)
        }
        None => {
            let base = (0..bytes.len() / HD_STEP).map(|i| i * HD_STEP).find(|&x| {
                bytes.get(x + HD_SIGNATURE..x + HD_SIGNATURE + 8) == Some(&HD_MAGIC[..8])
            })?;
            let at = bytes.get(base + HD_TABLE_AT..base + HD_TABLE_AT + 2)?;
            let at = base + usize::from(u16::from_be_bytes([at[0], at[1]])) * BLOCK;
            (ContainerKind::Dhd, at, HD_TABLE_BLOCKS, bytes.len())
        }
    };
    let entries = bytes.get(at..at + blocks * BLOCK)?;
    if entries[2] != 0xFF {
        return None; // the system area always comes first
    }
    let be = |b: &[u8]| b.iter().fold(0usize, |n, &x| n << 8 | usize::from(x));
    let mut partitions = Vec::new();
    for (number, e) in entries.chunks_exact(ENTRY).enumerate().skip(1) {
        if e[2] == 0 || number > 254 {
            continue;
        }
        let offset = be(&e[0x15..0x18]) * 512;
        let size = be(&e[0x1D..0x20]) * 2;
        // One that runs off the image isn't there to open.
        if size == 0
            || offset
                .checked_add(size * BLOCK)
                .is_none_or(|end| end > limit)
        {
            continue;
        }
        let mut name_raw = [0u8; 16];
        name_raw.copy_from_slice(&e[5..21]);
        partitions.push(Partition {
            number: number as u8,
            kind: PartitionKind::from_byte(e[2]),
            name: petscii::field_to_string(&name_raw),
            name_raw,
            offset,
            blocks: size as u32,
        });
    }
    Some(Table { kind, partitions })
}

/// The disk a partition holds, by the partition's kind and size.
pub(crate) fn geometry(bytes: &[u8], p: &Partition) -> Option<Geometry> {
    let geom = match p.kind {
        PartitionKind::Cbm1541 => Geometry::Cbm1541 { tracks: 35 },
        PartitionKind::Cbm1571 => Geometry::Cbm1571,
        PartitionKind::Cbm1581 => Geometry::Cbm1581,
        PartitionKind::Native => {
            // The BAM says how many tracks it has (1/2, byte 8), when it
            // says something the partition has room for.
            let room = p.blocks / 256;
            let said = bytes
                .get(p.offset + 2 * BLOCK + 8)
                .map_or(0, |&t| u32::from(t));
            let tracks = if (1..=room).contains(&said) {
                said
            } else {
                room.min(255)
            };
            Geometry::CmdNative {
                blocks: tracks * 256,
            }
        }
        _ => return None,
    };
    let blocks = geom.total_blocks();
    let fits =
        blocks > 0 && blocks <= p.blocks && p.offset + blocks as usize * BLOCK <= bytes.len();
    fits.then_some(geom)
}

/// A new image of `kind` holding `disks`, each as a partition with the name
/// given, in order from partition 1. A 35-track 1541 disk, a 1571, a 1581 or
/// a CMD native disk can go in. [`Error::UnsupportedGeometry`] for any
/// other, and [`Error::DiskFull`] when they don't fit (a floppy has 80
/// tracks of room and 31 partitions; a hard drive here has what it needs).
pub fn build(kind: ContainerKind, disks: &[(&str, &Disk)]) -> Result<Vec<u8>> {
    let mut parts = Vec::new();
    for (name, disk) in disks {
        // Sizes are counted in 512-byte sectors, so in pairs of blocks.
        let (code, blocks) = match disk.geometry() {
            Geometry::Cbm1541 { tracks: 35 } => (2u8, 684),
            Geometry::Cbm1571 => (3, 1368),
            Geometry::Cbm1581 => (4, 3200),
            Geometry::CmdNative { blocks } if blocks % 512 == 0 => (1, blocks as usize),
            _ => return Err(Error::UnsupportedGeometry),
        };
        let used = disk.geometry().total_blocks() as usize * BLOCK;
        let data = disk
            .image_bytes()
            .get(..used)
            .ok_or(Error::UnsupportedGeometry)?;
        parts.push((code, petscii::encode_field(name, 16), blocks, data));
    }
    let total: usize = parts.iter().map(|p| p.2).sum();
    let (first, table_at, table_blocks, mut image) = match kind.track() {
        Some(track) => {
            if total > 80 * track || parts.len() > 31 {
                return Err(Error::DiskFull);
            }
            let mut image = vec![0u8; 81 * track * BLOCK];
            let name = (80 * track + 5) * BLOCK + 0xF0;
            image[name..name + 16].copy_from_slice(FD_NAME);
            (0, (80 * track + 8) * BLOCK, 4, image)
        }
        None => {
            if parts.len() > 254 {
                return Err(Error::DiskFull);
            }
            let mut image = vec![0u8; (HD_SYSTEM * 2 + total) * BLOCK];
            image[HD_SIGNATURE..HD_SIGNATURE + 16].copy_from_slice(HD_MAGIC);
            image[HD_TABLE_AT..HD_TABLE_AT + 2].copy_from_slice(&[1, 0]);
            image[0x5E1..0x5E4].copy_from_slice(&[12, 0, 1]); // device 12, partition 1
            (HD_SYSTEM, HD_STEP, HD_TABLE_BLOCKS, image)
        }
    };
    let entry = |image: &mut [u8], number: usize, code: u8, name: &[u8], at: usize, n: usize| {
        let e = &mut image[table_at + number * ENTRY..][..ENTRY];
        e[2] = code;
        e[5..21].copy_from_slice(name);
        e[0x15..0x18].copy_from_slice(&(at as u32).to_be_bytes()[1..]);
        e[0x1D..0x20].copy_from_slice(&(n as u32).to_be_bytes()[1..]);
    };
    // The table's blocks link on like a directory's.
    for b in 0..table_blocks {
        let link = if b + 1 < table_blocks {
            [1, b as u8 + 1]
        } else {
            [0, 0xFF]
        };
        image[table_at + b * BLOCK..][..2].copy_from_slice(&link);
    }
    let system = petscii::encode_field("SYSTEM", 16);
    let system_size = if kind == ContainerKind::Dhd {
        HD_SYSTEM
    } else {
        0
    };
    entry(&mut image, 0, 0xFF, &system, 0, system_size);
    let mut at = first; // in 512-byte sectors
    for (i, (code, name, blocks, data)) in parts.iter().enumerate() {
        entry(&mut image, i + 1, *code, name, at, blocks / 2);
        image[at * 512..at * 512 + data.len()].copy_from_slice(data);
        at += blocks / 2;
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FileType;

    fn disks() -> Vec<(&'static str, Disk)> {
        let mut out = vec![
            ("GAMES", Disk::format("GAMES", "41")),
            ("WORK", Disk::format_d71("WORK", "71")),
            ("BIG", Disk::format_d81("BIG", "81")),
        ];
        for (i, (name, d)) in out.iter_mut().enumerate() {
            d.write_file(name, FileType::Prg, &vec![i as u8 + 1; 3000])
                .unwrap();
        }
        out
    }

    #[test]
    fn every_partition_of_every_kind_of_image_opens() {
        let disks = disks();
        let parts: Vec<(&str, &Disk)> = disks.iter().map(|(n, d)| (*n, d)).collect();
        for (kind, fits) in [
            (ContainerKind::D1m, 2),
            (ContainerKind::D2m, 3),
            (ContainerKind::D4m, 3),
            (ContainerKind::Dhd, 3),
        ] {
            let image = build(kind, &parts[..fits]).unwrap();
            let t = table(&image).unwrap();
            assert_eq!(t.kind, kind);
            assert_eq!(t.partitions.len(), fits, "{kind:?}");
            // Opened without a number, it's the first partition.
            let first = Disk::load(image.clone()).unwrap();
            assert_eq!(first.partition(), Some(1));
            assert_eq!(first.header().unwrap().name, "GAMES");
            for (i, (name, disk)) in disks[..fits].iter().enumerate() {
                let p = &t.partitions[i];
                assert_eq!((p.number, p.name.as_str()), (i as u8 + 1, *name));
                let d = Disk::load_partition(image.clone(), p.number).unwrap();
                assert_eq!(d.geometry(), disk.geometry());
                assert_eq!(d.partition(), Some(p.number));
                assert!(!d.is_x64() && d.error_table().is_none());
                let used = disk.geometry().total_blocks() as usize * 256;
                assert!(
                    d.image_bytes() == &disk.image_bytes()[..used],
                    "{kind:?} {name}"
                );
                let e = d.find_entry(name).unwrap().unwrap();
                assert_eq!(d.read_entry(&e).unwrap(), vec![i as u8 + 1; 3000]);
                assert!(d.validate().unwrap().is_clean());
            }
        }
    }

    #[test]
    fn writing_to_a_partition_leaves_the_others_as_they_were() {
        let disks = disks();
        let parts: Vec<(&str, &Disk)> = disks.iter().map(|(n, d)| (*n, d)).collect();
        for kind in [ContainerKind::D2m, ContainerKind::Dhd] {
            let image = build(kind, &parts).unwrap();
            let mut d = Disk::load_partition(image.clone(), 2).unwrap();
            d.write_file("NEW", FileType::Seq, &[9; 5000]).unwrap();
            let saved = d.as_bytes().to_vec();
            assert_eq!(saved.len(), image.len());
            // Only partition 2's bytes differ.
            let t = table(&image).unwrap();
            let p = t.get(2).unwrap();
            let within = p.offset..p.offset + p.blocks as usize * 256;
            let outside = (0..image.len()).filter(|i| !within.contains(i));
            assert!(outside.clone().all(|i| saved[i] == image[i]), "{kind:?}");
            assert!(within.clone().any(|i| saved[i] != image[i]));
            let again = Disk::load_partition(saved.clone(), 2).unwrap();
            let e = again.find_entry("NEW").unwrap().unwrap();
            assert_eq!(again.read_entry(&e).unwrap(), vec![9; 5000]);
            // And from there to another partition of the same image.
            let other = again.open_partition(3).unwrap();
            assert_eq!(other.header().unwrap().name, "BIG");
            assert_eq!(other.as_bytes(), &saved[..]);
        }
    }

    #[test]
    fn what_cant_be_opened_or_built_says_so() {
        let disks = disks();
        let parts: Vec<(&str, &Disk)> = disks.iter().map(|(n, d)| (*n, d)).collect();
        // Three disks are more than a D1M's 3200 blocks.
        assert_eq!(build(ContainerKind::D1m, &parts), Err(Error::DiskFull));
        let d80 = Disk::format_d80("PET", "80");
        assert_eq!(
            build(ContainerKind::D2m, &[("PET", &d80)]),
            Err(Error::UnsupportedGeometry)
        );
        let mut image = build(ContainerKind::D2m, &parts[..2]).unwrap();
        assert_eq!(
            Disk::load_partition(image.clone(), 3).err(),
            Some(Error::NoPartition(3))
        );
        assert_eq!(
            Disk::load_partition(Disk::format("A", "B").as_bytes().to_vec(), 1).err(),
            Some(Error::NoPartition(1))
        );
        // A first partition too small for the disk it says it holds is
        // passed over: the image opens at the next one.
        let at = (80 * 80 + 8) * 256;
        let mut small = image.clone();
        small[at + 32 + 0x1D..at + 32 + 0x20].copy_from_slice(&[0, 0, 50]);
        assert_eq!(
            Disk::load_partition(small.clone(), 1).err(),
            Some(Error::NoPartition(1))
        );
        assert_eq!(Disk::load(small).unwrap().partition(), Some(2));
        // A print buffer and a partition that runs off the image.
        image[at + 32 + 2] = 6;
        image[at + 64 + 0x15] = 0x7F;
        let t = table(&image).unwrap();
        assert_eq!(t.partitions.len(), 1);
        assert_eq!(t.partitions[0].kind, PartitionKind::PrintBuffer);
        assert_eq!(t.partitions[0].kind.name(), "print buffer");
        assert!(t.first_disk().is_none());
        assert_eq!(Disk::load(image.clone()).err(), Some(Error::NoPartition(0)));
        assert_eq!(
            Disk::load_partition(image, 1).err(),
            Some(Error::NoPartition(1))
        );
        // No table at all.
        assert!(table(&[0; 4096]).is_none());
        assert!(table(&vec![0; 829_440]).is_none());
    }

    #[test]
    fn damaged_tables_never_panic() {
        let disks = disks();
        let parts: Vec<(&str, &Disk)> = disks.iter().map(|(n, d)| (*n, d)).collect();
        let mut seed = 0x0FD2_4000_u64;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 16) as usize % n
        };
        for kind in [ContainerKind::D1m, ContainerKind::D4m, ContainerKind::Dhd] {
            let good = build(kind, &parts[..2]).unwrap();
            let at = match kind.track() {
                Some(track) => (80 * track + 8) * 256,
                None => 0x10000,
            };
            for _ in 0..400 {
                let mut image = good.clone();
                for _ in 0..1 + rnd(6) {
                    let i = match rnd(3) {
                        0 => 0x5E0 + rnd(32),
                        _ => at + rnd(4 * 32),
                    };
                    image[i] = rnd(256) as u8;
                }
                if let Some(t) = table(&image) {
                    for p in &t.partitions {
                        if let Ok(d) = Disk::load_partition(image.clone(), p.number) {
                            let _ = d.directory();
                            let _ = d.block_map();
                        }
                    }
                }
                let _ = Disk::load(image);
            }
        }
    }
}
