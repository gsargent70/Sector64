//! The in-memory D64 image and its safe accessors.

use crate::bam::{self, Bam, DosFormat};
use crate::blockmap::Owner;
use crate::directory::{Entry, FileType, SLOTS_PER_SECTOR, SLOT_SIZE};
use crate::error::{Error, Result};
use crate::geometry::{self, Geometry, BLOCK_SIZE, DIRECTORY_FIRST_SECTOR, DIRECTORY_TRACK};
use crate::petscii;

/// A loaded D64 disk image.
#[derive(Clone)]
pub struct Disk {
    data: Vec<u8>,
    /// Track/sector addressing and directory location for this image family.
    geom: Geometry,
    /// Track count, cached from `geom`.
    track_count: u8,
    /// Length of the data area in bytes (excludes any trailing error-info map).
    data_len: usize,
    /// 1541 extended-BAM format; detected at load for 40-track images. Unused
    /// for the 1581.
    dos: DosFormat,
    /// Where the disk starts in `data`: 64 past an X64 file's header, else 0.
    /// The header is kept, so the image saves back as the X64 it came from.
    base: usize,
    /// For a partition of a CMD image, its number. `data` is then the whole
    /// image, and `base` where the partition starts in it.
    part: Option<u8>,
    /// For a disk read from a G64 or NIB: what that held that the disk
    /// can't (sectors held twice, tracks past 35, half tracks).
    g64: Option<crate::g64::G64Extras>,
    /// For the same disk, which of the two it was: "G64" or "NIB".
    raw_format: Option<&'static str>,
    /// The CMD subdirectory file operations act in, as CMD DOS's `CD`
    /// sets it: its header block. `None` for the top directory. See
    /// [`Disk::enter_subdirectory`].
    pub(crate) cwd: Option<(u8, u8)>,
    /// While an edit runs ([`Disk::atomic`]): what each place it changed
    /// held before, in order.
    journal: Option<Vec<(usize, Vec<u8>)>>,
}

/// The signature an X64 file (an old VICE disk image: a 64-byte header, then
/// the disk) starts with.
const X64_MAGIC: [u8; 4] = [0x43, 0x15, 0x41, 0x64];
/// The X64 header's length.
const X64_HEADER: usize = 64;
/// What's refused, where a 1581 partition would be taken for a file.
pub(crate) const PARTITION: &str = "a 1581 partition as a file";

/// The disk header fields from track 18, sector 0.
#[derive(Debug, Clone)]
pub struct Header {
    pub name: String,
    pub id: String,
    pub dos_type: String,
}

/// Result of a read-only consistency check ([`Disk::validate`]).
#[derive(Debug, Clone, Default)]
pub struct ValidationReport {
    /// Free blocks the BAM claims (tracks 1–35).
    pub blocks_free: u16,
    /// Distinct blocks actually occupied by directory file chains.
    pub blocks_used: usize,
    /// Blocks that appear in more than one file's chain (cross-linked).
    pub cross_linked: Vec<(u8, u8)>,
    /// Blocks a file uses but the BAM marks free (tracks 1–35 only).
    pub used_but_free: Vec<(u8, u8)>,
}

impl ValidationReport {
    /// True when no inconsistencies were found.
    pub fn is_clean(&self) -> bool {
        self.cross_linked.is_empty() && self.used_but_free.is_empty()
    }
}

/// A relative file's fixed-length records, read via its side sectors.
#[derive(Debug, Clone)]
pub struct RelFile {
    /// Record length declared in the directory entry.
    pub record_len: u8,
    /// The records, each `record_len` bytes (a short final record indicates a
    /// truncated image).
    pub records: Vec<Vec<u8>>,
}

/// Side-sector data-block pointers start at this offset within a side sector.
const SIDE_SECTOR_POINTER_BASE: usize = 16;

impl Disk {
    /// Load an image from raw bytes, inferring geometry from the length.
    ///
    /// Accepts the standard sizes (35, 40 or 42 tracks, with or without the
    /// trailing per-block error map). The error map, when present, is ignored
    /// for data reads.
    pub fn load(bytes: impl Into<Vec<u8>>) -> Result<Disk> {
        let mut data = bytes.into();
        // A CMD image with a partition table opens at its first partition
        // that holds a disk (one whose table entry is too small for its
        // kind is passed over, so the others can still be reached).
        if let Some(table) = crate::partition::table(&data) {
            let first = table
                .partitions
                .iter()
                .find(|p| crate::partition::geometry(&data, p).is_some())
                .ok_or(Error::NoPartition(0))?
                .number;
            return Disk::load_partition(data, first);
        }
        // An X64 is a disk with a 64-byte header in front: read past it.
        let base = if data.len() > X64_HEADER && data.starts_with(&X64_MAGIC) {
            X64_HEADER
        } else {
            0
        };
        // A G64 or NIB is a GCR bitstream image; decode it to a sector-level D64
        // first, then read it with the ordinary machinery.
        // Where a sector didn't decode, the D64's error table says why.
        let mut g64 = None;
        let raw_format = if data.starts_with(b"GCR-1541") {
            Some("G64")
        } else if crate::nib::is_nib(&data) {
            Some("NIB")
        } else {
            None
        };
        if let Some(format) = raw_format {
            let (d64, errors, extras) = match format {
                "NIB" => crate::nib::to_d64_with_extras(&data)?,
                _ => crate::g64::to_d64_with_extras(&data)?,
            };
            g64 = Some(extras);
            data = d64;
            if errors.iter().any(|&e| e != 1) {
                data.extend_from_slice(&errors);
            }
        }
        let geom = match data.len() - base {
            174848 | 175531 => Geometry::Cbm1541 { tracks: 35 },
            196608 | 197376 => Geometry::Cbm1541 { tracks: 40 },
            205312 | 206114 => Geometry::Cbm1541 { tracks: 42 },
            349696 | 351062 => Geometry::Cbm1571,
            819200 | 822400 => Geometry::Cbm1581,
            533248 | 535331 => Geometry::Cbm8050,
            1066496 | 1070662 => Geometry::Cbm8250,
            // CMD FD-2000 image (.d2m), 6480 blocks. The container holds one
            // partition, either a CMD-native (DNP) one — its header is a 1581-
            // style block at track 1 / sector 1 with DOS version 'H' — or a
            // 1581 one, whose header sits at 1581 track 40 / sector 0 (block
            // 1560) with DOS version 'D'. Probe both to pick the geometry.
            1658880 if base == 0 => {
                if data.get(258) == Some(&b'H') {
                    // The native partition's track count is in its BAM header at
                    // track 1 / sector 2, byte 8 ("last available track"); the
                    // rest of the image (e.g. the D2M system partition) is not
                    // part of the filesystem.
                    // It can't have more than the image has room for.
                    let room = (data.len() / (256 * BLOCK_SIZE)) as u32;
                    let said = data.get(2 * 256 + 8).map_or(0, |&t| u32::from(t));
                    let tracks = if (1..=room).contains(&said) {
                        said
                    } else {
                        room
                    };
                    Geometry::CmdNative {
                        blocks: tracks * 256,
                    }
                } else if data.get(1560 * 256 + 2) == Some(&b'D') {
                    Geometry::Cbm1581 // first 3200 blocks are a 1581 partition
                } else {
                    return Err(Error::UnknownImageSize(data.len()));
                }
            }
            n => return Err(Error::UnknownImageSize(n)),
        };
        let data_len = geom.total_blocks() as usize * BLOCK_SIZE;
        let mut disk = Disk {
            data,
            geom,
            track_count: geom.tracks(),
            data_len,
            dos: DosFormat::Cbm,
            base,
            part: None,
            g64,
            raw_format,
            cwd: None,
            journal: None,
        };
        // For 1541 40- and 42-track images, guess the extended-BAM format
        // from the sector.
        if matches!(geom, Geometry::Cbm1541 { tracks } if tracks > bam::BAM_TRACKS) {
            if let Ok(sector) = disk.block(DIRECTORY_TRACK, 0) {
                disk.dos = bam::detect_dos(sector, disk.track_count);
            }
        }
        Ok(disk)
    }

    /// Open partition `number` of a CMD image (D1M, D2M, D4M or DHD): see
    /// [`crate::partition`]. The disk keeps the whole image, so
    /// [`Disk::as_bytes`] after an edit is the image with that partition
    /// changed. [`Error::NoPartition`] when the image has no such
    /// partition, or it doesn't hold a disk (a print buffer, say).
    pub fn load_partition(bytes: impl Into<Vec<u8>>, number: u8) -> Result<Disk> {
        let data = bytes.into();
        let none = Error::NoPartition(number);
        let table = crate::partition::table(&data).ok_or(none.clone())?;
        let p = table.get(number).ok_or(none.clone())?;
        let geom = crate::partition::geometry(&data, p).ok_or(none)?;
        Ok(Disk {
            geom,
            track_count: geom.tracks(),
            data_len: geom.total_blocks() as usize * BLOCK_SIZE,
            dos: DosFormat::Cbm,
            base: p.offset,
            part: Some(number),
            g64: None,
            raw_format: None,
            cwd: None,
            journal: None,
            data,
        })
    }

    /// Which partition of a CMD image this disk is, if it's one.
    pub fn partition(&self) -> Option<u8> {
        self.part
    }

    /// The partition table of the CMD image this disk is a partition of.
    pub fn partitions(&self) -> Option<crate::partition::Table> {
        self.part.and_then(|_| crate::partition::table(&self.data))
    }

    /// Another partition of the same image, with this disk's changes kept.
    pub fn open_partition(&self, number: u8) -> Result<Disk> {
        Disk::load_partition(self.data.clone(), number)
    }

    /// Create a blank, freshly formatted 35-track disk with the given name and
    /// id, ready for [`Disk::write_file`].
    pub fn format(name: &str, id: &str) -> Disk {
        let track_count = 35u8;
        let data_len = geometry::total_blocks(track_count) as usize * BLOCK_SIZE;
        let mut disk = Disk {
            data: vec![0u8; data_len],
            geom: Geometry::Cbm1541 { tracks: 35 },
            track_count,
            data_len,
            dos: DosFormat::Cbm,
            base: 0,
            part: None,
            g64: None,
            raw_format: None,
            cwd: None,
            journal: None,
        };

        let bam_off = geometry::ts_to_offset(DIRECTORY_TRACK, 0, track_count).unwrap();
        {
            let b = &mut disk.data[bam_off..bam_off + BLOCK_SIZE];
            b[0] = DIRECTORY_TRACK;
            b[1] = DIRECTORY_FIRST_SECTOR;
            b[2] = b'A'; // DOS version
            b[3] = 0;
            // Every track starts fully free.
            for track in 1..=track_count {
                let spt = geometry::sectors_per_track(track, track_count).unwrap();
                let e = 4 + (track as usize - 1) * 4;
                b[e] = spt;
                let mut bits: u32 = 0;
                for s in 0..spt {
                    bits |= 1 << s;
                }
                b[e + 1] = bits as u8;
                b[e + 2] = (bits >> 8) as u8;
                b[e + 3] = (bits >> 16) as u8;
            }
            // Header: name ($90), id ($A2), DOS type "2A".
            b[0x90..0xA0].copy_from_slice(&petscii::encode_field(name, 16));
            b[0xA0] = petscii::PAD;
            b[0xA1] = petscii::PAD;
            let id_bytes = petscii::encode_field(id, 2);
            b[0xA2] = id_bytes[0];
            b[0xA3] = id_bytes[1];
            b[0xA4] = petscii::PAD;
            b[0xA5] = b'2';
            b[0xA6] = b'A';
            b[0xA7] = petscii::PAD;
            b[0xA8] = petscii::PAD;
            b[0xA9] = petscii::PAD;
            b[0xAA] = petscii::PAD;
        }
        // First directory sector: empty, chain-terminated.
        let dir_off =
            geometry::ts_to_offset(DIRECTORY_TRACK, DIRECTORY_FIRST_SECTOR, track_count).unwrap();
        disk.data[dir_off] = 0;
        disk.data[dir_off + 1] = 0xFF;

        // Reserve the BAM and the first directory sector.
        disk.bam_set(DIRECTORY_TRACK, 0, true);
        disk.bam_set(DIRECTORY_TRACK, DIRECTORY_FIRST_SECTOR, true);
        disk
    }

    /// Create a blank 40-track disk (FMT-26). With [`DosFormat::Speed`] or
    /// [`DosFormat::Dolphin`] the BAM covers tracks 36-40 where that DOS
    /// keeps them (`$C0` or `$AC` in 18/0), all free, so files can use them;
    /// with [`DosFormat::Cbm`] they're outside the BAM, as a stock 1541
    /// formats (and VICE's `c1541` makes) a 40-track image.
    pub fn format_40(name: &str, id: &str, dos: DosFormat) -> Disk {
        let mut disk = Disk::format(name, id);
        let tracks = bam::EXTENDED_BAM_TRACKS;
        disk.geom = Geometry::Cbm1541 { tracks };
        disk.track_count = tracks;
        disk.data_len = geometry::total_blocks(tracks) as usize * BLOCK_SIZE;
        disk.data.resize(disk.data_len, 0);
        disk.dos = dos;
        if let Some((count, bitmap, _)) = disk.bam_cell(36) {
            for track in 36..=tracks {
                // Each extended entry is the next four bytes on: 17 free.
                let step = (track as usize - 36) * 4;
                disk.data[count + step] = 17;
                disk.data[bitmap + step..bitmap + step + 3].copy_from_slice(&[0xFF, 0xFF, 0x01]);
            }
        }
        disk
    }

    /// The raw image bytes, for saving back to the file it came from (an
    /// X64 keeps its header).
    pub fn as_bytes(&self) -> &[u8] {
        &self.data
    }

    /// For a disk read from a G64, what the G64 held that the disk can't:
    /// sectors a track holds twice, tracks past 35 and half tracks.
    pub fn g64_extras(&self) -> Option<&crate::g64::G64Extras> {
        self.g64.as_ref()
    }

    /// For a disk read from an image of the raw tracks, which kind: "G64" or
    /// "NIB" (an NBZ is a packed NIB).
    pub fn raw_format(&self) -> Option<&'static str> {
        self.raw_format
    }

    /// The error table the image carries after the disk, if it has one: a
    /// byte per block in the image's block order (track by track), `$01`
    /// (or `$00`) where the drive read the block, else the code for the
    /// read error it got (`$02` for error 20 up to `$0B` for 29, `$0F` for
    /// 74). A G64 gets one when a sector didn't decode.
    pub fn error_table(&self) -> Option<&[u8]> {
        if self.part.is_some() {
            return None; // what follows a partition is the next one
        }
        let n = self.geom.total_blocks() as usize;
        let table = self.data.get(self.base + self.data_len..)?;
        (table.len() == n).then_some(table)
    }

    /// The disk alone, without an X64 file's header: what a `.d64` (or
    /// other plain image) of it holds. For a partition of a CMD image, the
    /// partition alone.
    pub fn image_bytes(&self) -> &[u8] {
        match self.part {
            Some(_) => &self.data[self.base..self.base + self.data_len],
            None => &self.data[self.base..],
        }
    }

    /// Whether the image came from an X64 file (see [`Disk::as_bytes`]).
    pub fn is_x64(&self) -> bool {
        self.base != 0 && self.part.is_none()
    }

    pub fn track_count(&self) -> u8 {
        self.track_count
    }

    /// The BAM format in use (detected at load; see [`Disk::set_dos`]).
    pub fn dos(&self) -> DosFormat {
        self.dos
    }

    /// Override the BAM format, for when the 40-track DOS is known out of band
    /// and detection guessed wrong (or declined to guess).
    pub fn set_dos(&mut self, dos: DosFormat) {
        self.dos = dos;
    }

    /// The image's geometry (1541 or 1581).
    pub fn geometry(&self) -> Geometry {
        self.geom
    }

    /// Whether this is a GEOS disk: "GEOS format" at `$AD` in the header
    /// block (never on a CMD-native disk).
    pub fn is_geos(&self) -> bool {
        const SIGNATURE: &[u8] = b"GEOS format";
        !matches!(self.geom, Geometry::CmdNative { .. })
            && self
                .block(self.dir_track(), self.geom.header_sector())
                .is_ok_and(|h| h.get(0xAD..0xAD + SIGNATURE.len()) == Some(SIGNATURE))
    }

    pub(crate) fn dir_track(&self) -> u8 {
        self.geom.directory_track()
    }

    pub(crate) fn dir_first(&self) -> u8 {
        self.geom.directory_first_sector()
    }

    /// The first block of the directory file operations act in: the top
    /// directory's, or the current CMD subdirectory's (from its header).
    pub(crate) fn dir_start(&self) -> (u8, u8) {
        match self.cwd.and_then(|(t, s)| self.block(t, s).ok()) {
            Some(h) => (h[0], h[1]),
            None => (self.dir_track(), self.dir_first()),
        }
    }

    /// Create a blank, freshly formatted 1581 (D81, 80-track) disk.
    pub fn format_d81(name: &str, id: &str) -> Disk {
        let geom = Geometry::Cbm1581;
        let data_len = geom.total_blocks() as usize * BLOCK_SIZE;
        let mut disk = Disk {
            data: vec![0u8; data_len],
            geom,
            track_count: geom.tracks(),
            data_len,
            dos: DosFormat::Cbm,
            base: 0,
            part: None,
            g64: None,
            raw_format: None,
            cwd: None,
            journal: None,
        };
        let id_bytes = petscii::encode_field(id, 2);

        // Header, track 40 sector 0.
        {
            let off = geom.ts_to_offset(40, 0).unwrap();
            let b = &mut disk.data[off..off + BLOCK_SIZE];
            b[0] = 40;
            b[1] = 3; // first directory sector
            b[2] = b'D'; // DOS version
            b[0x04..0x14].copy_from_slice(&petscii::encode_field(name, 16));
            b[0x14] = petscii::PAD;
            b[0x15] = petscii::PAD;
            b[0x16] = id_bytes[0];
            b[0x17] = id_bytes[1];
            b[0x18] = petscii::PAD;
            b[0x19] = b'3';
            b[0x1A] = b'D';
            b[0x1B] = petscii::PAD;
            b[0x1C] = petscii::PAD;
        }

        // Two BAM sectors: 40/1 covers tracks 1–40, 40/2 covers 41–80.
        for (sector, next, lo, hi) in [
            (1u8, (40u8, 2u8), 1u8, 40u8),
            (2u8, (0u8, 0xFFu8), 41u8, 80u8),
        ] {
            let off = geom.ts_to_offset(40, sector).unwrap();
            let b = &mut disk.data[off..off + BLOCK_SIZE];
            b[0] = next.0;
            b[1] = next.1;
            b[2] = b'D';
            b[3] = !b'D'; // one's-complement verification byte (0xBB)
            b[4] = id_bytes[0];
            b[5] = id_bytes[1];
            b[6] = 0xC0; // I/O byte: verify writes, check header CRCs (the 1581's default)
            for track in lo..=hi {
                let e = 0x10 + (track - lo) as usize * 6;
                b[e] = 40; // all 40 sectors free
                b[e + 1..e + 6].copy_from_slice(&[0xFF; 5]);
            }
        }

        // First directory sector, empty and terminated.
        let dir_off = geom.ts_to_offset(40, 3).unwrap();
        disk.data[dir_off] = 0;
        disk.data[dir_off + 1] = 0xFF;

        // Reserve the header, both BAM sectors, and the first directory sector.
        for sector in 0..=3u8 {
            disk.bam_set(40, sector, true);
        }
        disk
    }

    /// Create a blank, freshly formatted CBM 8050 (D80) disk.
    pub fn format_d80(name: &str, id: &str) -> Disk {
        Disk::format_8050(Geometry::Cbm8050, name, id)
    }

    /// Create a blank, freshly formatted CBM 8250 (D82, double-sided) disk.
    pub fn format_d82(name: &str, id: &str) -> Disk {
        Disk::format_8050(Geometry::Cbm8250, name, id)
    }

    /// An 8050 or 8250 disk, laid out as VICE's `c1541` formats one: the
    /// header at 39/0, the BAM blocks at 38/0, 38/3 (and 38/6, 38/9 on an
    /// 8250) linked in turn, then the directory at 39/1.
    fn format_8050(geom: Geometry, name: &str, id: &str) -> Disk {
        let data_len = geom.total_blocks() as usize * BLOCK_SIZE;
        let mut disk = Disk {
            data: vec![0u8; data_len],
            geom,
            track_count: geom.tracks(),
            data_len,
            dos: DosFormat::Cbm,
            base: 0,
            part: None,
            g64: None,
            raw_format: None,
            cwd: None,
            journal: None,
        };
        {
            let b = disk.block_mut(39, 0).unwrap();
            b[0] = 38;
            b[1] = 0;
            b[2] = b'C';
            b[0x06..0x16].copy_from_slice(&petscii::encode_field(name, 16));
            b[0x16] = petscii::PAD;
            b[0x17] = petscii::PAD;
            b[0x18..0x1A].copy_from_slice(&petscii::encode_field(id, 2));
            b[0x1A] = petscii::PAD;
            b[0x1B] = b'2';
            b[0x1C] = b'C';
            b[0x1D..0x21].fill(petscii::PAD);
        }
        let tracks = geom.tracks();
        let bam_blocks = usize::from(tracks).div_ceil(50) as u8;
        for k in 0..bam_blocks {
            let lo = k * 50 + 1;
            let hi = (lo + 49).min(tracks);
            let b = disk.block_mut(38, k * 3).unwrap();
            (b[0], b[1]) = if k + 1 < bam_blocks {
                (38, k * 3 + 3)
            } else {
                (39, 1)
            };
            b[2] = b'C';
            b[4] = lo;
            b[5] = hi + 1;
        }
        for track in 1..=tracks {
            let spt = geom.sectors_per_track(track).unwrap();
            let (count, bitmap, _) = disk.bam_cell(track).unwrap();
            disk.data[count] = spt;
            let bits = (1u32 << spt) - 1;
            disk.data[bitmap..bitmap + 4].copy_from_slice(&bits.to_le_bytes());
        }
        {
            let b = disk.block_mut(39, 1).unwrap();
            b[1] = 0xFF;
        }
        disk.bam_set(39, 0, true);
        disk.bam_set(39, 1, true);
        for k in 0..bam_blocks {
            disk.bam_set(38, k * 3, true);
        }
        disk
    }

    /// Create a blank, freshly formatted 1571 (D71, 70-track double-sided) disk.
    pub fn format_d71(name: &str, id: &str) -> Disk {
        let geom = Geometry::Cbm1571;
        let data_len = geom.total_blocks() as usize * BLOCK_SIZE;
        let mut disk = Disk {
            data: vec![0u8; data_len],
            geom,
            track_count: geom.tracks(),
            data_len,
            dos: DosFormat::Cbm,
            base: 0,
            part: None,
            g64: None,
            raw_format: None,
            cwd: None,
            journal: None,
        };

        // Header / side-0 BAM sector (18/0).
        {
            let off = geom.ts_to_offset(18, 0).unwrap();
            let b = &mut disk.data[off..off + BLOCK_SIZE];
            b[0] = 18;
            b[1] = 1;
            b[2] = b'A';
            b[3] = 0x80; // double-sided flag
            b[0x90..0xA0].copy_from_slice(&petscii::encode_field(name, 16));
            b[0xA0] = petscii::PAD;
            b[0xA1] = petscii::PAD;
            let id_bytes = petscii::encode_field(id, 2);
            b[0xA2] = id_bytes[0];
            b[0xA3] = id_bytes[1];
            b[0xA4] = petscii::PAD;
            b[0xA5] = b'2';
            b[0xA6] = b'A';
            b[0xA7] = petscii::PAD;
            b[0xA8] = petscii::PAD;
            b[0xA9] = petscii::PAD;
            b[0xAA] = petscii::PAD;
        }

        // Mark every track fully free (counts + bitmaps, across both BAM areas).
        for track in 1..=70u8 {
            let spt = geom.sectors_per_track(track).unwrap();
            let (count, bitmap, _) = disk.bam_cell(track).unwrap();
            disk.data[count] = spt;
            let mut bits: u32 = 0;
            for s in 0..spt {
                bits |= 1 << s;
            }
            disk.data[bitmap] = bits as u8;
            disk.data[bitmap + 1] = (bits >> 8) as u8;
            disk.data[bitmap + 2] = (bits >> 16) as u8;
        }

        // First directory sector, empty and terminated.
        let dir_off = geom.ts_to_offset(18, 1).unwrap();
        disk.data[dir_off] = 0;
        disk.data[dir_off + 1] = 0xFF;

        // Reserve 18/0, 18/1, and all of track 53 (the side-1 directory track,
        // which a real 1571 reserves whole).
        disk.bam_set(18, 0, true);
        disk.bam_set(18, 1, true);
        for sector in 0..geom.sectors_per_track(53).unwrap() {
            disk.bam_set(53, sector, true);
        }
        disk
    }

    /// Borrow one 256-byte block by track/sector.
    ///
    /// Both the start offset *and* the full block length are checked against
    /// the data area — the explicit fix for the original's start-only gate.
    pub fn block(&self, track: u8, sector: u8) -> Result<&[u8]> {
        let offset = self.geom.ts_to_offset(track, sector)?;
        let end = offset
            .checked_add(BLOCK_SIZE)
            .filter(|&e| e <= self.data_len && self.base + e <= self.data.len())
            .ok_or(Error::Truncated {
                track,
                sector,
                offset,
                data_len: self.data_len,
            })?;
        let (offset, end) = (self.base + offset, self.base + end);
        Ok(&self.data[offset..end])
    }

    /// Parse the disk header (name, id, DOS type) from the header sector.
    pub fn header(&self) -> Result<Header> {
        let b = self.block(self.dir_track(), self.geom.header_sector())?;
        match self.geom {
            Geometry::Cbm1541 { .. } | Geometry::Cbm1571 => Ok(Header {
                name: petscii::field_to_string(&b[0x90..0xA0]),
                id: petscii::field_to_string(&b[0xA2..0xA4]),
                dos_type: petscii::field_to_string(&b[0xA5..0xA7]),
            }),
            // The CMD-native header (at 1/1) uses the same field layout as the
            // 1581's (at 40/0).
            Geometry::Cbm1581 | Geometry::CmdNative { .. } => Ok(Header {
                name: petscii::field_to_string(&b[0x04..0x14]),
                id: petscii::field_to_string(&b[0x16..0x18]),
                dos_type: petscii::field_to_string(&b[0x19..0x1B]),
            }),
            Geometry::Cbm8050 | Geometry::Cbm8250 => Ok(Header {
                name: petscii::field_to_string(&b[0x06..0x16]),
                id: petscii::field_to_string(&b[0x18..0x1A]),
                dos_type: petscii::field_to_string(&b[0x1B..0x1D]),
            }),
        }
    }

    /// Parse the 1541 BAM from track 18, sector 0. **1541 only** — for the 1581
    /// use [`Disk::blocks_free`] and [`Disk::validate`], which handle its
    /// two-sector BAM.
    pub fn bam(&self) -> Result<Bam> {
        Ok(Bam::parse(
            self.block(DIRECTORY_TRACK, 0)?,
            self.track_count,
            self.dos,
        ))
    }

    /// Blocks free, summed from the BAM over every track except the directory
    /// track — the figure a directory footer shows.
    pub fn blocks_free(&self) -> Result<u16> {
        Ok(self.total_free())
    }

    /// Walk the directory chain from 18/1 and return every used entry.
    ///
    /// The walk is hardened against the two things a crafted image can do that
    /// the original did not guard: it bounds-checks each link through
    /// [`Disk::block`], and it rejects a chain that revisits a sector (a cycle)
    /// or runs longer than the disk could possibly hold.
    ///
    /// On a CMD disk with a subdirectory entered
    /// ([`Disk::enter_subdirectory`]), it's that subdirectory's entries.
    pub fn directory(&self) -> Result<Vec<Entry>> {
        self.directory_from(self.dir_start())
    }

    /// The top directory's entries, whichever directory is current.
    pub(crate) fn top_directory(&self) -> Result<Vec<Entry>> {
        self.directory_from((self.dir_track(), self.dir_first()))
    }

    pub(crate) fn directory_from_start(&self, start: (u8, u8)) -> Result<Vec<Entry>> {
        self.directory_from(start)
    }

    fn directory_from(&self, (mut track, mut sector): (u8, u8)) -> Result<Vec<Entry>> {
        let mut entries = Vec::new();
        let mut visited: Vec<(u8, u8)> = Vec::new();
        let max_sectors = self.geom.total_blocks() as usize;

        loop {
            if visited.contains(&(track, sector)) {
                return Err(Error::DirectoryCycle { track, sector });
            }
            if visited.len() >= max_sectors {
                return Err(Error::DirectoryTooLong {
                    visited: visited.len(),
                });
            }
            visited.push((track, sector));

            let block = self.block(track, sector)?;
            let next_track = block[0];
            let next_sector = block[1];

            for i in 0..SLOTS_PER_SECTOR {
                let start = i * SLOT_SIZE;
                let mut slot = [0u8; SLOT_SIZE];
                slot.copy_from_slice(&block[start..start + SLOT_SIZE]);
                let entry = Entry::parse(&slot);
                if entry.is_used() {
                    entries.push(entry);
                }
            }

            if next_track == 0 {
                break; // end of chain
            }
            track = next_track;
            sector = next_sector;
        }
        Ok(entries)
    }

    /// Read the full contents of a file by the start block from its directory
    /// entry.
    ///
    /// A 1541 file is a track/sector linked list: each data block's first two
    /// bytes link to the next block and the remaining 254 are data. The final
    /// block has link-track 0, and its link-sector is the offset of the last
    /// valid byte, so the tail block contributes `link_sector - 1` bytes.
    ///
    /// Like the directory walk, this is hardened: every link is bounds-checked
    /// through [`Disk::block`], a visited-set rejects cycles, and a hard cap
    /// rejects a chain longer than the disk. A start track of 0 (a scratched or
    /// empty entry) yields an empty file rather than an error.
    pub fn read_file(&self, first_track: u8, first_sector: u8) -> Result<Vec<u8>> {
        let chain = self.file_block_chain(first_track, first_sector)?;
        let mut out = Vec::new();
        for (i, &(track, sector)) in chain.iter().enumerate() {
            let block = self.block(track, sector)?;
            if i + 1 == chain.len() {
                // Final block: block[1] indexes the last valid byte, so the data
                // is block[2..=block[1]]. Clamp defensively.
                let end = (block[1] as usize).saturating_add(1).min(BLOCK_SIZE);
                if end > 2 {
                    out.extend_from_slice(&block[2..end]);
                }
            } else {
                out.extend_from_slice(&block[2..BLOCK_SIZE]); // 254 data bytes
            }
        }
        Ok(out)
    }

    /// The ordered list of (track, sector) blocks a file occupies, following
    /// its chain from the start block. A start track of 0 gives an empty chain.
    ///
    /// The returned `Vec` doubles as the visited-set, so a repeated block is a
    /// cycle; the chain is also capped at the disk's block count and every link
    /// is bounds-checked through [`Disk::block`].
    pub fn file_block_chain(&self, first_track: u8, first_sector: u8) -> Result<Vec<(u8, u8)>> {
        let mut chain: Vec<(u8, u8)> = Vec::new();
        if first_track == 0 {
            return Ok(chain);
        }
        let max_blocks = self.geom.total_blocks() as usize;
        let (mut track, mut sector) = (first_track, first_sector);
        loop {
            if chain.contains(&(track, sector)) {
                return Err(Error::FileChainCycle { track, sector });
            }
            if chain.len() >= max_blocks {
                return Err(Error::FileTooLong {
                    blocks: chain.len(),
                });
            }
            let block = self.block(track, sector)?;
            let (next_track, next_sector) = (block[0], block[1]);
            chain.push((track, sector));
            if next_track == 0 {
                break;
            }
            track = next_track;
            sector = next_sector;
        }
        Ok(chain)
    }

    /// Convenience: read the contents of a parsed directory [`Entry`].
    ///
    /// Directory art (a separator: a 0-block entry that points at the
    /// directory itself) holds no data, so it reads as empty rather than as
    /// the directory's blocks. A 1581 partition isn't a file, and is refused.
    pub fn read_entry(&self, entry: &Entry) -> Result<Vec<u8>> {
        if self.is_placeholder(entry) {
            return Ok(Vec::new());
        }
        if self.is_1581_partition(entry) {
            return Err(Error::CannotCopy(PARTITION));
        }
        self.read_file(entry.first_track, entry.first_sector)
    }

    /// Whether `e` is a 1581 partition: `e.blocks` blocks in a row from its
    /// first, which hold files of their own and aren't linked as a file's
    /// are. (On a CMD disk, partitions are the image's: [`Disk::partitions`].)
    pub fn is_1581_partition(&self, e: &Entry) -> bool {
        matches!(self.geom, Geometry::Cbm1581) && e.file_type == FileType::Other(5)
    }

    /// Find the first used directory entry whose display name matches `name`
    /// (case-insensitive).
    pub fn find_entry(&self, name: &str) -> Result<Option<Entry>> {
        let target = name.to_ascii_uppercase();
        Ok(self
            .directory()?
            .into_iter()
            .find(|e| e.name.to_ascii_uppercase() == target))
    }

    /// Read-only consistency check: walk every file's block chain and compare
    /// it against the BAM.
    ///
    /// Reports blocks claimed by more than one file (cross-linked) and blocks a
    /// file occupies that the BAM marks free. Allocation is only compared for
    /// tracks 1–35, since the extended-track BAM is not parsed. A structural
    /// fault that stops a walk (an out-of-range link or a cycle) surfaces as an
    /// `Err` rather than a report entry.
    pub fn validate(&self) -> Result<ValidationReport> {
        let mut used: Vec<(u8, u8)> = Vec::new();
        let mut report = ValidationReport {
            blocks_free: self.total_free(),
            ..Default::default()
        };

        let nested = self.nested_slots().into_iter().map(|(_, e)| e);
        for entry in self.top_directory()?.into_iter().chain(nested) {
            if self.is_placeholder(&entry) {
                continue;
            }
            let blocks = if self.is_1581_partition(&entry) {
                self.run(entry.first_track, entry.first_sector, entry.blocks)
            } else {
                self.file_block_chain(entry.first_track, entry.first_sector)?
            };
            for bs in blocks {
                if used.contains(&bs) {
                    if !report.cross_linked.contains(&bs) {
                        report.cross_linked.push(bs);
                    }
                } else {
                    used.push(bs);
                }
            }
        }

        for &(track, sector) in &used {
            // A block used by a file but marked free is an inconsistency. Tracks
            // the BAM does not cover (extended tracks under an unknown DOS)
            // return an error from bam_is_allocated and are skipped here.
            if self.bam_is_allocated(track, sector) == Ok(false) {
                report.used_but_free.push((track, sector));
            }
        }

        report.blocks_used = used.len();
        Ok(report)
    }

    /// The side-sector block chain of a REL file (track 18 directory entry).
    ///
    /// Guarded exactly like the data chain: each link is bounds-checked and a
    /// visited-set rejects a cycle.
    pub fn side_sector_chain(&self, entry: &Entry) -> Result<Vec<(u8, u8)>> {
        if entry.file_type != FileType::Rel {
            return Err(Error::NotRelativeFile);
        }
        if entry.side_track == 0 {
            return Err(Error::MissingSideSectors);
        }
        let mut chain: Vec<(u8, u8)> = Vec::new();
        let max_blocks = self.geom.total_blocks() as usize;
        let (mut track, mut sector) = (entry.side_track, entry.side_sector);
        loop {
            if chain.contains(&(track, sector)) {
                return Err(Error::FileChainCycle { track, sector });
            }
            if chain.len() >= max_blocks {
                return Err(Error::FileTooLong {
                    blocks: chain.len(),
                });
            }
            let block = self.block(track, sector)?;
            let (next_track, next_sector) = (block[0], block[1]);
            chain.push((track, sector));
            if next_track == 0 {
                break;
            }
            track = next_track;
            sector = next_sector;
        }
        Ok(chain)
    }

    /// The ordered data-block pointers a REL file's side sectors index.
    ///
    /// Each side sector lists up to 120 (track, sector) data-block pointers
    /// from offset 16; a zero track byte terminates the list. A super side
    /// sector in front is passed over. The returned
    /// pointers are capped at the disk's block count but are only verified when
    /// read.
    pub fn rel_data_blocks(&self, entry: &Entry) -> Result<Vec<(u8, u8)>> {
        let mut side = self.side_sector_chain(entry)?;
        // A super side sector (1581, 8250, CMD) comes first: it lists the
        // groups of side sectors and links to the first, so the chain goes
        // on through every side sector after it.
        if self.block(entry.side_track, entry.side_sector)?[2] == 0xFE {
            side.remove(0);
        }
        let mut blocks: Vec<(u8, u8)> = Vec::new();
        let max_blocks = self.geom.total_blocks() as usize;
        'outer: for &(t, s) in &side {
            let ss = self.block(t, s)?;
            let mut off = SIDE_SECTOR_POINTER_BASE;
            while off + 1 < BLOCK_SIZE {
                let (dt, ds) = (ss[off], ss[off + 1]);
                if dt == 0 {
                    break 'outer; // end of the data-block list
                }
                if blocks.len() >= max_blocks {
                    return Err(Error::FileTooLong {
                        blocks: blocks.len(),
                    });
                }
                blocks.push((dt, ds));
                off += 2;
            }
        }
        Ok(blocks)
    }

    /// Read a relative file's records, located through its side sectors.
    ///
    /// Assembles the packed record stream from the indexed data blocks (254
    /// bytes per block, the final block truncated at its last-used byte) and
    /// splits it into `record_len`-byte records.
    pub fn read_rel(&self, entry: &Entry) -> Result<RelFile> {
        if entry.file_type != FileType::Rel {
            return Err(Error::NotRelativeFile);
        }
        let record_len = entry.rel_record_len;
        if record_len == 0 {
            return Err(Error::InvalidRecordLength);
        }
        let blocks = self.rel_data_blocks(entry)?;
        let mut stream: Vec<u8> = Vec::new();
        for (i, &(t, s)) in blocks.iter().enumerate() {
            let b = self.block(t, s)?;
            let end = if i + 1 == blocks.len() && b[0] == 0 {
                (b[1] as usize).saturating_add(1).clamp(2, BLOCK_SIZE)
            } else {
                BLOCK_SIZE
            };
            stream.extend_from_slice(&b[2..end]);
        }
        let records = stream
            .chunks(record_len as usize)
            .map(<[u8]>::to_vec)
            .collect();
        Ok(RelFile {
            record_len,
            records,
        })
    }

    // --- writing -------------------------------------------------------------

    /// Mutable borrow of one 256-byte block, with the same start+length check
    /// as [`Disk::block`].
    pub fn block_mut(&mut self, track: u8, sector: u8) -> Result<&mut [u8]> {
        let offset = self.geom.ts_to_offset(track, sector)?;
        let end = offset
            .checked_add(BLOCK_SIZE)
            .filter(|&e| e <= self.data_len && self.base + e <= self.data.len())
            .ok_or(Error::Truncated {
                track,
                sector,
                offset,
                data_len: self.data_len,
            })?;
        let (offset, end) = (self.base + offset, self.base + end);
        self.note(offset, BLOCK_SIZE);
        Ok(&mut self.data[offset..end])
    }

    /// Run the edit `f`: all of it happens or, if it fails, none of it. An
    /// edit can hold others. Only the blocks it touches are kept meanwhile,
    /// not a copy of the disk, so it costs little on a large image.
    pub(crate) fn atomic<T>(&mut self, f: impl FnOnce(&mut Disk) -> Result<T>) -> Result<T> {
        let outermost = self.journal.is_none();
        let from = self.journal.get_or_insert_with(Vec::new).len();
        let cwd = self.cwd;
        let done = f(self);
        if done.is_err() {
            let undone = self
                .journal
                .as_mut()
                .map_or_else(Vec::new, |j| j.split_off(from));
            for (at, was) in undone.into_iter().rev() {
                self.data[at..at + was.len()].copy_from_slice(&was);
            }
            self.cwd = cwd;
        }
        if outermost {
            self.journal = None;
        }
        done
    }

    /// Before `len` bytes at `at` change: keep them, if an edit is running.
    fn note(&mut self, at: usize, len: usize) {
        if let Some(j) = &mut self.journal {
            j.push((at, self.data[at..at + len].to_vec()));
        }
    }

    /// Byte offsets of a track's BAM entry: (free-count byte, bitmap start,
    /// bitmap length). `None` when the track's BAM is not represented (e.g.
    /// 1541 extended tracks under an unknown DOS).
    fn bam_cell(&self, track: u8) -> Option<(usize, usize, usize)> {
        if track == 0 || track > self.track_count {
            return None;
        }
        match self.geom {
            Geometry::Cbm1541 { .. } => {
                let bam_off = self.base + self.geom.ts_to_offset(18, 0).ok()?;
                if track <= bam::BAM_TRACKS {
                    let base = bam_off + 4 + (track as usize - 1) * 4;
                    Some((base, base + 1, 3))
                } else if track > bam::EXTENDED_BAM_TRACKS {
                    // Tracks 41-42: no DOS's BAM has room for them.
                    None
                } else {
                    let ext = match self.dos {
                        DosFormat::Dolphin => 0xAC,
                        DosFormat::Speed => 0xC0,
                        DosFormat::Cbm => return None,
                    };
                    let base = bam_off + ext + (track as usize - 36) * 4;
                    Some((base, base + 1, 3))
                }
            }
            Geometry::Cbm1571 => {
                let bam_off = self.base + self.geom.ts_to_offset(18, 0).ok()?;
                if track <= 35 {
                    // Side 0: identical to the 1541 BAM.
                    let base = bam_off + 4 + (track as usize - 1) * 4;
                    Some((base, base + 1, 3))
                } else {
                    // Side 1: free counts live at $DD in 18/0, bitmaps in 53/0.
                    let count = bam_off + 0xDD + (track as usize - 36);
                    let bitmap =
                        self.base + self.geom.ts_to_offset(53, 0).ok()? + (track as usize - 36) * 3;
                    Some((count, bitmap, 3))
                }
            }
            Geometry::Cbm1581 => {
                let (sector, idx) = if track <= 40 {
                    (1u8, track as usize - 1)
                } else {
                    (2u8, track as usize - 41)
                };
                let sec_off = self.base + self.geom.ts_to_offset(40, sector).ok()?;
                let base = sec_off + 0x10 + idx * 6;
                Some((base, base + 1, 5))
            }
            // 8050 / 8250: BAM blocks on track 38 (sectors 0, 3, 6, 9), each
            // covering 50 tracks from offset 6, 5 bytes a track: the free
            // count, then a 4-byte bitmap.
            Geometry::Cbm8050 | Geometry::Cbm8250 => {
                let i = track as usize - 1;
                let sec_off = self.base + self.geom.ts_to_offset(38, (i / 50 * 3) as u8).ok()?;
                let base = sec_off + 6 + (i % 50) * 5;
                Some((base, base + 1, 4))
            }
            // CMD-native (DNP): a 32-byte bitmap per track (bit set = free,
            // MSB-first; see `bam_bit`), with no per-track free-count byte. The map lives on
            // track 1 — sector 2 covers tracks 1-7 from offset $20, and each
            // later sector covers 8 tracks from offset 0.
            Geometry::CmdNative { .. } => {
                let t = track as usize;
                let (sector, within) = if (1..=7).contains(&t) {
                    (2usize, 0x20 + (t - 1) * 32)
                } else {
                    (3 + (t - 8) / 8, ((t - 8) % 8) * 32)
                };
                let base = self.base + self.geom.ts_to_offset(1, sector as u8).ok()? + within;
                // No count byte: report the bitmap itself for both fields.
                Some((base, base, 32))
            }
        }
    }

    /// The mask for `sector`'s bit within its BAM byte. CBM formats number
    /// sectors from the least significant bit; CMD native (DNP) from the most
    /// significant, so bit 7 of a track's first byte is sector 0.
    fn bam_bit(&self, sector: usize) -> u8 {
        if matches!(self.geom, Geometry::CmdNative { .. }) {
            0x80 >> (sector % 8)
        } else {
            1 << (sector % 8)
        }
    }

    /// Whether (track, sector) is currently free in the BAM.
    pub(crate) fn bam_is_free(&self, track: u8, sector: u8) -> bool {
        match self.bam_cell(track) {
            Some((_, bitmap, _)) => {
                let byte = self.data[bitmap + (sector / 8) as usize];
                byte & self.bam_bit(sector as usize) != 0
            }
            None => false,
        }
    }

    /// Whether (track, sector) is allocated, bounds-checked. Errors for an
    /// out-of-range track/sector or a track the BAM does not cover.
    pub(crate) fn bam_is_allocated(&self, track: u8, sector: u8) -> Result<bool> {
        let spt = self
            .geom
            .sector_count(track)
            .ok_or(Error::InvalidTrackSector { track, sector })?;
        if (sector as u16) >= spt {
            return Err(Error::InvalidTrackSector { track, sector });
        }
        let (_, bitmap, _) = self
            .bam_cell(track)
            .ok_or(Error::InvalidTrackSector { track, sector })?;
        let byte = self.data[bitmap + (sector / 8) as usize];
        Ok(byte & self.bam_bit(sector as usize) == 0)
    }

    /// Mark (track, sector) allocated (`true`) or free (`false`) in the BAM,
    /// keeping the per-track free count in step.
    pub(crate) fn bam_set(&mut self, track: u8, sector: u8, allocated: bool) {
        let Some((count, bitmap, _)) = self.bam_cell(track) else {
            return;
        };
        // CMD-native has no per-track free-count byte — only the bitmap.
        let has_count = !matches!(self.geom, Geometry::CmdNative { .. });
        let byte_idx = bitmap + (sector / 8) as usize;
        let bit = self.bam_bit(sector as usize);
        let currently_free = self.data[byte_idx] & bit != 0;
        if allocated == currently_free {
            self.note(byte_idx, 1);
            self.note(count, 1);
        }
        if allocated && currently_free {
            self.data[byte_idx] &= !bit;
            if has_count {
                self.data[count] = self.data[count].saturating_sub(1);
            }
        } else if !allocated && !currently_free {
            self.data[byte_idx] |= bit;
            if has_count {
                self.data[count] = self.data[count].saturating_add(1);
            }
        }
    }

    /// Mark one block used (`true`) or free (`false`) in the BAM, as the
    /// Disk Map's BAM editing does (DISK-14), keeping the track's free
    /// count in step. Nothing else changes: freeing a block a file uses
    /// leaves the file as it is (Validate then reports it). Errors for a
    /// block that doesn't exist or a track the BAM doesn't cover.
    pub fn set_allocated(&mut self, track: u8, sector: u8, allocated: bool) -> Result<()> {
        self.bam_is_allocated(track, sector)?;
        self.bam_set(track, sector, allocated);
        Ok(())
    }

    /// The free-count byte the BAM records for a track.
    fn free_count(&self, track: u8) -> Option<u8> {
        self.bam_cell(track).map(|(count, _, _)| self.data[count])
    }

    /// The free blocks in a track's bitmap, if it has a count byte to match.
    fn track_free_bits(&self, track: u8) -> Option<u8> {
        if matches!(self.geom, Geometry::CmdNative { .. }) {
            return None;
        }
        self.bam_cell(track)?;
        let n = self.geom.sector_count(track)?;
        let free = (0..n).filter(|&s| self.bam_is_free(track, s as u8)).count();
        Some(free as u8)
    }

    /// Whether a track's free count disagrees with its bitmap.
    pub(crate) fn track_miscounted(&self, track: u8) -> bool {
        self.track_free_bits(track)
            .is_some_and(|n| self.free_count(track) != Some(n))
    }

    /// Set a track's free count from its bitmap.
    pub(crate) fn recount_track(&mut self, track: u8) {
        if let (Some(n), Some((count, ..))) = (self.track_free_bits(track), self.bam_cell(track)) {
            self.note(count, 1);
            self.data[count] = n;
        }
    }

    /// Blocks free across every track except the directory track.
    fn total_free(&self) -> u16 {
        let dir = self.dir_track();
        // CMD-native has no per-track free-count byte: count free bits in each
        // track's 32-byte bitmap (over its real sector count).
        if matches!(self.geom, Geometry::CmdNative { .. }) {
            let mut n = 0u32;
            for track in 1..=self.track_count {
                if track == dir {
                    continue;
                }
                let (Some((_, bitmap, _)), Some(spt)) =
                    (self.bam_cell(track), self.geom.sector_count(track))
                else {
                    continue;
                };
                for s in 0..spt as usize {
                    if self
                        .data
                        .get(bitmap + s / 8)
                        .is_some_and(|b| b & self.bam_bit(s) != 0)
                    {
                        n += 1;
                    }
                }
            }
            return n.min(u16::MAX as u32) as u16;
        }
        let mut n = 0u16;
        for track in 1..=self.track_count {
            if track != dir {
                if let Some(c) = self.free_count(track) {
                    n = n.saturating_add(c as u16);
                }
            }
        }
        n
    }

    /// Free data blocks available: every track's but the directory
    /// track's, except on a CMD native partition, whose files go on its
    /// directory track too (though, as `c1541` counts them, its blocks
    /// free leave that track out).
    pub(crate) fn count_free_data_blocks(&self) -> usize {
        let mut n = self.total_free() as usize;
        if matches!(self.geom, Geometry::CmdNative { .. }) {
            let dir = self.dir_track();
            let spt = self.geom.sector_count(dir).unwrap_or(0);
            n += (64..spt)
                .filter(|&s| self.bam_is_free(dir, s as u8))
                .count();
        }
        n
    }

    /// Find a free directory slot, extending the directory chain with a new
    /// sector if every existing one is full. Returns (track, sector, slot).
    pub(crate) fn find_dir_slot(&mut self) -> Result<(u8, u8, usize)> {
        let (mut track, mut sector) = self.dir_start();
        let mut visited: Vec<(u8, u8)> = Vec::new();
        loop {
            if visited.contains(&(track, sector)) {
                return Err(Error::DirectoryCycle { track, sector });
            }
            visited.push((track, sector));

            let (next_track, next_sector, empty_slot) = {
                let block = self.block(track, sector)?;
                let slot = (0..SLOTS_PER_SECTOR).find(|&i| block[i * SLOT_SIZE + 2] == 0);
                (block[0], block[1], slot)
            };
            if let Some(slot) = empty_slot {
                return Ok((track, sector, slot));
            }
            if next_track == 0 {
                // Extend: allocate a new directory sector and link to it.
                // A subdirectory's can be anywhere, and its entry counts it.
                let (nt, ns) = if self.cwd.is_some() {
                    let at = self.allocate_data_block(Some((track, sector)))?;
                    self.count_subdirectory_block();
                    at
                } else {
                    self.allocate_dir_block(sector)?
                };
                {
                    let b = self.block_mut(track, sector)?;
                    b[0] = nt;
                    b[1] = ns;
                }
                {
                    let b = self.block_mut(nt, ns)?;
                    b.fill(0);
                    b[0] = 0;
                    b[1] = 0xFF;
                }
                return Ok((nt, ns, 0));
            }
            track = next_track;
            sector = next_sector;
        }
    }

    /// Write a new file to the disk: allocate its data chain, update the BAM,
    /// and add a directory entry. Files are written closed.
    ///
    /// Returns [`Error::DiskFull`] (without modifying the disk) if there is not
    /// enough space for the data.
    pub fn write_file(&mut self, name: &str, file_type: FileType, data: &[u8]) -> Result<()> {
        self.atomic(|d| d.write_file_steps(name, file_type, data))
    }

    fn write_file_steps(&mut self, name: &str, file_type: FileType, data: &[u8]) -> Result<()> {
        let n_blocks = data.len().div_ceil(254).max(1);
        if self.count_free_data_blocks() < n_blocks {
            return Err(Error::DiskFull);
        }

        // Reserve the directory slot first (may consume a directory-track block).
        let (dt, ds, slot) = self.find_dir_slot()?;

        // Allocate the data blocks, as the drive lays them out. (There can
        // be fewer than the check above found: it goes by the free counts,
        // which can be wrong.)
        let blocks = self.allocate_chain(n_blocks)?;

        self.write_chain(&blocks, data)?;

        // Write the directory entry.
        let mut entry = [0u8; SLOT_SIZE - 2];
        entry[0] = 0x80 | file_type.to_nibble();
        (entry[1], entry[2]) = blocks[0];
        entry[3..19].copy_from_slice(&petscii::encode_field(name, 16));
        entry[28..30].copy_from_slice(&(n_blocks as u16).to_le_bytes());
        self.write_slot((dt, ds, slot), &entry)
    }

    /// Write `data` into `blocks` as one chain: each block links to the
    /// next, and the last says which of its bytes is the last used. There
    /// must be `data.len().div_ceil(254).max(1)` blocks.
    pub(crate) fn write_chain(&mut self, blocks: &[(u8, u8)], data: &[u8]) -> Result<()> {
        for (i, &(t, s)) in blocks.iter().enumerate() {
            let last = i + 1 == blocks.len();
            let next = if last { (0u8, 0xFFu8) } else { blocks[i + 1] };
            let start = i * 254;
            let b = self.block_mut(t, s)?;
            b.fill(0);
            if last {
                let remaining = &data[start..];
                b[0] = 0;
                b[1] = (remaining.len() + 1) as u8; // index of last used byte
                b[2..2 + remaining.len()].copy_from_slice(remaining);
            } else {
                b[0] = next.0;
                b[1] = next.1;
                b[2..256].copy_from_slice(&data[start..start + 254]);
            }
        }
        Ok(())
    }

    /// Fill directory slot `at` with an entry's 30 bytes (the slot past its
    /// two link bytes, which are left alone).
    pub(crate) fn write_slot(
        &mut self,
        (dt, ds, slot): (u8, u8, usize),
        entry: &[u8; SLOT_SIZE - 2],
    ) -> Result<()> {
        let o = slot * SLOT_SIZE;
        self.block_mut(dt, ds)?[o + 2..o + SLOT_SIZE].copy_from_slice(entry);
        Ok(())
    }

    /// Locate the directory slot of the first used entry matching `name`
    /// (case-insensitive), as (track, sector, slot).
    pub(crate) fn entry_location(&self, name: &str) -> Result<Option<(u8, u8, usize)>> {
        let target = name.to_ascii_uppercase();
        let (mut track, mut sector) = self.dir_start();
        let mut visited: Vec<(u8, u8)> = Vec::new();
        loop {
            if visited.contains(&(track, sector)) {
                return Err(Error::DirectoryCycle { track, sector });
            }
            visited.push((track, sector));
            let block = self.block(track, sector)?;
            let (next_track, next_sector) = (block[0], block[1]);
            for i in 0..SLOTS_PER_SECTOR {
                let o = i * SLOT_SIZE;
                if block[o + 2] == 0 {
                    continue; // unused slot
                }
                let mut slot = [0u8; SLOT_SIZE];
                slot.copy_from_slice(&block[o..o + SLOT_SIZE]);
                let entry = Entry::parse(&slot);
                if entry.is_used() && entry.name.to_ascii_uppercase() == target {
                    return Ok(Some((track, sector, i)));
                }
            }
            if next_track == 0 {
                return Ok(None);
            }
            track = next_track;
            sector = next_sector;
        }
    }

    /// Delete a file: free its data blocks (and side sectors, for REL, or the
    /// info block and every VLIR record, for GEOS) in the BAM and mark its
    /// directory slot reusable. Returns the number of blocks
    /// freed. The directory itself is not shrunk, matching CBM DOS.
    ///
    /// Refuses ([`Error::CannotEdit`]) a 1581 partition: the files in it
    /// would be lost. The disk is unchanged when it refuses or fails.
    pub fn scratch(&mut self, name: &str) -> Result<usize> {
        let at = self.entry_location(name)?.ok_or(Error::FileNotFound)?;
        self.scratch_at(at)
    }

    /// [`Disk::scratch`] directory entry `index` (in [`Disk::directory`]'s
    /// order) rather than the first with a name: separators share theirs.
    pub fn scratch_entry(&mut self, index: usize) -> Result<usize> {
        let at = self.entry_slots()?.get(index).ok_or(Error::FileNotFound)?.0;
        self.scratch_at(at)
    }

    fn scratch_at(&mut self, at: (u8, u8, usize)) -> Result<usize> {
        self.atomic(|d| d.scratch_steps(at))
    }

    fn scratch_steps(&mut self, (dt, ds, slot): (u8, u8, usize)) -> Result<usize> {
        let entry = {
            let b = self.block(dt, ds)?;
            let mut s = [0u8; SLOT_SIZE];
            s.copy_from_slice(&b[slot * SLOT_SIZE..slot * SLOT_SIZE + SLOT_SIZE]);
            Entry::parse(&s)
        };
        // As CMD DOS's RD, only an empty subdirectory goes: its files'
        // blocks would be lost with it.
        if self.is_subdirectory(&entry) && !self.subdirectory(&entry).is_empty() {
            return Err(Error::SubdirectoryNotEmpty);
        }
        if self.is_1581_partition(&entry) {
            return Err(Error::CannotEdit(PARTITION));
        }

        let mut freed = 0usize;
        // Directory art points at the directory itself, whose blocks aren't
        // its to free.
        let chain = if self.is_placeholder(&entry) {
            Vec::new()
        } else {
            self.file_block_chain(entry.first_track, entry.first_sector)?
        };
        for (t, s) in chain {
            self.bam_set(t, s, false);
            freed += 1;
        }
        if entry.file_type == FileType::Rel && entry.side_track != 0 {
            for (t, s) in self.side_sector_chain(&entry)? {
                self.bam_set(t, s, false);
                freed += 1;
            }
        }

        // Clear the file-type byte, which marks the slot free for reuse.
        self.block_mut(dt, ds)?[slot * SLOT_SIZE + 2] = 0;

        // A GEOS file's info block and records. A record whose chain is
        // broken keeps its blocks, and so does anything another file or the
        // DOS uses, which the map shows now that this entry is gone.
        let (extra, _) = self.geos_extra_blocks(&entry);
        if !extra.is_empty() {
            let map = self.block_map();
            let others = self.geos_blocks_in_use(&map.files);
            for (t, s) in extra {
                let unused = map.get(t, s).is_some_and(|b| b.owner == Owner::None)
                    && !others.contains(&(t, s));
                if unused && self.bam_is_allocated(t, s) == Ok(true) {
                    self.bam_set(t, s, false);
                    freed += 1;
                }
            }
        }
        Ok(freed)
    }

    /// Copy the file `entry` from the disk `src` onto this one, with the same
    /// name (byte for byte), type and lock flag. The copy is written closed.
    ///
    /// A REL file gets side sectors of its own, built for this disk (see
    /// [`Disk::write_rel`]). A GEOS file keeps its info block and, for VLIR,
    /// every record, but only onto a GEOS disk ([`Error::CannotCopy`]
    /// otherwise: a disk that isn't GEOS doesn't know a VLIR file's records
    /// are in use, and validating it frees them). Refuses
    /// ([`Error::FileExists`]) a name already on this disk, and
    /// ([`Error::DiskFull`]) a file that doesn't fit; either way this disk is
    /// left unchanged.
    ///
    /// A CMD subdirectory isn't a file: [`Disk::copy_subdirectory_from`]
    /// copies one.
    pub fn copy_file_from(&mut self, src: &Disk, entry: &Entry) -> Result<()> {
        self.atomic(|d| d.copy_file_steps(src, entry))
    }

    fn copy_file_steps(&mut self, src: &Disk, entry: &Entry) -> Result<()> {
        if src.is_subdirectory(entry) {
            return Err(Error::CannotCopy("a CMD subdirectory as a file"));
        }
        if src.is_1581_partition(entry) {
            return Err(Error::CannotCopy(PARTITION));
        }
        // Directory art copies as directory art, at the end; its name can
        // repeat, as separators' names do.
        if src.is_placeholder(entry) {
            let last = self.entry_slots()?.len().checked_sub(1);
            self.add_separator(entry.name_raw, last)?;
            return Ok(());
        }
        if self.entry_location(&entry.name)?.is_some() {
            return Err(Error::FileExists);
        }
        if src.is_geos_file(entry) {
            // Its own entry, raw name and lock flag included, comes along.
            return self.copy_geos_from(src, entry);
        }
        if entry.file_type == FileType::Rel {
            let rel = src.read_rel(entry)?;
            self.write_rel(&entry.name, rel.record_len, &rel.records.concat())?;
        } else {
            let data = src.read_entry(entry)?;
            self.write_file(&entry.name, entry.file_type, &data)?;
        }
        // Keep the exact name bytes (the text form may not round-trip) and
        // the lock flag.
        let (dt, ds, slot) = self
            .entry_location(&entry.name)?
            .ok_or(Error::FileNotFound)?;
        let b = self.block_mut(dt, ds)?;
        let o = slot * SLOT_SIZE;
        b[o + 5..o + 21].copy_from_slice(&entry.name_raw);
        if entry.locked {
            b[o + 2] |= 0x40;
        }
        Ok(())
    }

    /// Rename a file in place, leaving its data untouched.
    pub fn rename(&mut self, old: &str, new: &str) -> Result<()> {
        let at = self.entry_location(old)?.ok_or(Error::FileNotFound)?;
        self.rename_at(at, new)
    }

    /// [`Disk::rename`] directory entry `index` (in [`Disk::directory`]'s
    /// order) rather than the first with a name: separators share theirs.
    pub fn rename_entry(&mut self, index: usize, new: &str) -> Result<()> {
        let at = self.entry_slots()?.get(index).ok_or(Error::FileNotFound)?.0;
        self.rename_at(at, new)
    }

    fn rename_at(&mut self, (dt, ds, slot): (u8, u8, usize), new: &str) -> Result<()> {
        let name = petscii::encode_field(new, 16);
        let b = self.block_mut(dt, ds)?;
        let o = slot * SLOT_SIZE;
        b[o + 5..o + 21].copy_from_slice(&name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal valid 35-track image with a header and one directory
    /// sector holding a single PRG entry, chain-terminated.
    fn synthetic() -> Vec<u8> {
        let mut img = vec![0u8; 174848];
        let put = |img: &mut [u8], t: u8, s: u8, f: &dyn Fn(&mut [u8])| {
            let off = geometry::ts_to_offset(t, s, 35).unwrap();
            f(&mut img[off..off + BLOCK_SIZE]);
        };
        // BAM / header at 18/0.
        put(&mut img, 18, 0, &|b| {
            b[0] = 18;
            b[1] = 1; // first dir sector
            b[2] = b'A';
            b[0x90..0xA0].copy_from_slice(b"MY DISK\xA0\xA0\xA0\xA0\xA0\xA0\xA0\xA0\xA0");
            b[0xA2] = b'I';
            b[0xA3] = b'D';
            b[0xA5] = b'2';
            b[0xA6] = b'A';
            // Give track 1 five free blocks so blocks_free has something to sum.
            b[4] = 5;
        });
        // Directory sector 18/1: terminated chain, one PRG in slot 0.
        put(&mut img, 18, 1, &|b| {
            b[0] = 0; // no next dir sector
            b[1] = 0xFF;
            b[2] = 0x82; // closed PRG
            b[3] = 17;
            b[4] = 0;
            b[5..9].copy_from_slice(b"GAME");
            b[9..21].fill(petscii::PAD);
            b[30] = 10;
        });
        img
    }

    #[test]
    fn set_allocated_marks_one_block_and_keeps_the_count() {
        for mut d in [
            Disk::format("A", "01"),
            Disk::format_d81("A", "01"),
            Disk::format_d80("A", "01"),
        ] {
            let free = d.blocks_free().unwrap();
            d.set_allocated(1, 3, true).unwrap();
            assert_eq!(d.blocks_free().unwrap(), free - 1);
            assert!(d.bam_is_allocated(1, 3).unwrap());
            assert!(!d.track_miscounted(1));
            // Again changes nothing.
            d.set_allocated(1, 3, true).unwrap();
            assert_eq!(d.blocks_free().unwrap(), free - 1);
            d.set_allocated(1, 3, false).unwrap();
            assert_eq!(d.blocks_free().unwrap(), free);
            assert!(d.set_allocated(1, 200, true).is_err());
            assert!(d.set_allocated(0, 0, true).is_err());
        }
    }

    #[test]
    fn loads_and_reads_header() {
        let disk = Disk::load(synthetic()).unwrap();
        assert_eq!(disk.track_count(), 35);
        let h = disk.header().unwrap();
        assert_eq!(h.name, "MY DISK");
        assert_eq!(h.id, "ID");
        assert_eq!(disk.blocks_free().unwrap(), 5);
    }

    #[test]
    fn walks_directory() {
        let disk = Disk::load(synthetic()).unwrap();
        let dir = disk.directory().unwrap();
        assert_eq!(dir.len(), 1);
        assert_eq!(dir[0].name, "GAME");
        assert_eq!(dir[0].blocks, 10);
    }

    #[test]
    fn rejects_bad_size() {
        assert_eq!(
            Disk::load(vec![0u8; 123]).err(),
            Some(Error::UnknownImageSize(123))
        );
    }

    #[test]
    fn detects_directory_cycle() {
        let mut img = synthetic();
        // Make 18/1 link back to itself.
        let off = geometry::ts_to_offset(18, 1, 35).unwrap();
        img[off] = 18;
        img[off + 1] = 1;
        let disk = Disk::load(img).unwrap();
        assert!(matches!(
            disk.directory(),
            Err(Error::DirectoryCycle { .. })
        ));
    }

    #[test]
    fn rejects_out_of_range_link() {
        let mut img = synthetic();
        // Point the chain at a non-existent track 99.
        let off = geometry::ts_to_offset(18, 1, 35).unwrap();
        img[off] = 99;
        img[off + 1] = 9;
        let disk = Disk::load(img).unwrap();
        assert!(matches!(
            disk.directory(),
            Err(Error::InvalidTrackSector {
                track: 99,
                sector: 9
            })
        ));
    }

    fn put(img: &mut [u8], t: u8, s: u8, f: &dyn Fn(&mut [u8])) {
        let off = geometry::ts_to_offset(t, s, 35).unwrap();
        f(&mut img[off..off + BLOCK_SIZE]);
    }

    #[test]
    fn reads_file_chain() {
        let mut img = synthetic();
        // GAME (in synthetic) starts at 17/0; build a two-block chain there.
        put(&mut img, 17, 0, &|b| {
            b[0] = 17;
            b[1] = 1; // link to 17/1
            b[2..].fill(0xAA); // 254 data bytes
        });
        put(&mut img, 17, 1, &|b| {
            b[0] = 0; // final block
            b[1] = 5; // last valid byte index -> block[2..6] = 4 bytes
            b[2..6].copy_from_slice(b"END!");
        });
        let disk = Disk::load(img).unwrap();
        let data = disk.read_file(17, 0).unwrap();
        assert_eq!(data.len(), 254 + 4);
        assert!(data[..254].iter().all(|&x| x == 0xAA));
        assert_eq!(&data[254..], b"END!");
    }

    #[test]
    fn find_and_read_entry() {
        let mut img = synthetic();
        // Single final block at 17/0 holding "HI".
        put(&mut img, 17, 0, &|b| {
            b[0] = 0;
            b[1] = 3; // block[2..4] = 2 bytes
            b[2..4].copy_from_slice(b"HI");
        });
        let disk = Disk::load(img).unwrap();
        let entry = disk.find_entry("game").unwrap().expect("GAME present");
        assert_eq!(disk.read_entry(&entry).unwrap(), b"HI");
    }

    #[test]
    fn file_chain_cycle_rejected() {
        let mut img = synthetic();
        put(&mut img, 17, 0, &|b| {
            b[0] = 17;
            b[1] = 0; // self-loop
        });
        let disk = Disk::load(img).unwrap();
        assert!(matches!(
            disk.read_file(17, 0),
            Err(Error::FileChainCycle {
                track: 17,
                sector: 0
            })
        ));
    }

    #[test]
    fn empty_start_is_empty_file() {
        let disk = Disk::load(synthetic()).unwrap();
        assert!(disk.read_file(0, 0).unwrap().is_empty());
    }

    #[test]
    fn validate_flags_unallocated_block() {
        let mut img = synthetic();
        // GAME (at 17/0) occupies one block.
        put(&mut img, 17, 0, &|b| {
            b[0] = 0;
            b[1] = 3;
            b[2..4].copy_from_slice(b"HI");
        });
        // Mark track 17, sector 0 as FREE in the BAM (bit set) so the file's
        // block contradicts the map.
        let bam_off = geometry::ts_to_offset(18, 0, 35).unwrap();
        let entry17 = bam_off + 4 + (17 - 1) * 4;
        img[entry17 + 1] |= 0x01; // sector 0 bit -> free
        let disk = Disk::load(img).unwrap();
        let report = disk.validate().unwrap();
        assert_eq!(report.blocks_used, 1);
        assert!(report.cross_linked.is_empty());
        assert_eq!(report.used_but_free, vec![(17, 0)]);
        assert!(!report.is_clean());
    }

    /// FMT-26: a blank 40-track disk keeps tracks 36-40 where its DOS
    /// does, opens again as that DOS, and files run onto those tracks.
    #[test]
    fn format_40_keeps_the_extended_bam_where_each_dos_does() {
        for (dos, at, other) in [
            (DosFormat::Speed, 0xC0, 0xAC),
            (DosFormat::Dolphin, 0xAC, 0xC0),
        ] {
            let mut disk = Disk::format_40("forty", "40", dos);
            assert_eq!(disk.as_bytes().len(), 196608);
            assert_eq!(disk.blocks_free().unwrap(), 664 + 5 * 17);
            let bam = disk.block(18, 0).unwrap().to_vec();
            for t in 0..5 {
                let e = at + t * 4;
                assert_eq!(
                    &bam[e..e + 4],
                    &[17, 0xFF, 0xFF, 0x01],
                    "{dos:?} track {}",
                    36 + t
                );
            }
            assert!(bam[other..other + 20].iter().all(|&b| b == 0), "{dos:?}");
            let again = Disk::load(disk.as_bytes().to_vec()).unwrap();
            assert_eq!(again.dos(), dos);
            assert_eq!(again.blocks_free().unwrap(), 749);
            // A file bigger than tracks 1-35 can hold runs onto 36-40.
            let data: Vec<u8> = (0..700 * 254).map(|i| (i * 7 % 251) as u8).collect();
            disk.write_file("BIG", FileType::Prg, &data).unwrap();
            let e = &disk.directory().unwrap()[0];
            assert_eq!(disk.read_file(e.first_track, e.first_sector).unwrap(), data);
            let on_extra = (36..=40u8)
                .flat_map(|t| (0..17u8).map(move |s| (t, s)))
                .filter(|&(t, s)| disk.bam_is_allocated(t, s).unwrap())
                .count();
            assert!(on_extra > 0, "{dos:?}: nothing went past track 35");
            assert_eq!(disk.blocks_free().unwrap(), 749 - 700);
            assert!(disk.validate().unwrap().is_clean(), "{dos:?}");
            let again = Disk::load(disk.as_bytes().to_vec()).unwrap();
            assert_eq!(again.dos(), dos);
            assert!(again.validate().unwrap().is_clean());
        }
        // Stock DOS: tracks 36-40 stay outside the BAM, as c1541 makes it.
        let disk = Disk::format_40("forty", "40", DosFormat::Cbm);
        assert_eq!(disk.blocks_free().unwrap(), 664);
        assert_eq!(
            Disk::load(disk.as_bytes().to_vec()).unwrap().dos(),
            DosFormat::Cbm
        );
    }

    /// FMT-26: a 42-track image opens; its DOS's BAM covers 36-40, and
    /// 41-42 are outside every BAM, so a write never lands there.
    #[test]
    fn a_42_track_image_opens_and_keeps_writes_off_41_and_42() {
        for errors in [false, true] {
            let mut img = Disk::format_40("forty-two", "42", DosFormat::Speed)
                .as_bytes()
                .to_vec();
            img.resize(205312, 0);
            if errors {
                img.extend(std::iter::repeat_n(1u8, 802));
            }
            let mut disk = Disk::load(img).unwrap();
            assert_eq!(disk.geometry(), Geometry::Cbm1541 { tracks: 42 });
            assert_eq!(disk.dos(), DosFormat::Speed);
            assert_eq!(disk.blocks_free().unwrap(), 749);
            assert!(disk.bam_is_allocated(41, 0).is_err(), "41 isn't in the BAM");
            let data = vec![0x55u8; 749 * 254];
            disk.write_file("ALL", FileType::Prg, &data).unwrap();
            assert_eq!(disk.blocks_free().unwrap(), 0);
            for t in 41..=42u8 {
                for s in 0..17u8 {
                    assert!(disk.block(t, s).unwrap().iter().all(|&b| b == 0), "{t}/{s}");
                }
            }
            assert!(matches!(
                disk.write_file("MORE", FileType::Prg, &[1, 2]),
                Err(Error::DiskFull)
            ));
            assert!(disk.validate().unwrap().is_clean());
        }
    }

    /// FMT-26: on a full 40-track disk both extended BAM regions are all
    /// zeros, so nothing tells SpeedDOS, DolphinDOS and stock DOS apart: it
    /// opens as stock DOS. That's safe: the blocks on 36-40 count as in use,
    /// it validates clean, and a write still finds no room.
    #[test]
    fn a_full_extended_disk_opens_as_stock_dos_and_stays_whole() {
        let mut disk = Disk::format_40("full", "ff", DosFormat::Speed);
        let data: Vec<u8> = (0..749 * 254).map(|i| (i % 249) as u8).collect();
        disk.write_file("ALL", FileType::Prg, &data).unwrap();
        let mut again = Disk::load(disk.as_bytes().to_vec()).unwrap();
        assert_eq!(again.dos(), DosFormat::Cbm);
        let e = &again.directory().unwrap()[0];
        assert_eq!(
            again.read_file(e.first_track, e.first_sector).unwrap(),
            data
        );
        assert!(again.validate().unwrap().is_clean());
        assert!(matches!(
            again.write_file("MORE", FileType::Prg, &[1]),
            Err(Error::DiskFull)
        ));
    }

    /// A 40-track image whose extended BAM is in the DolphinDOS location.
    fn synthetic40() -> Vec<u8> {
        let mut img = vec![0u8; 196608];
        let off = geometry::ts_to_offset(18, 0, 40).unwrap();
        let b = &mut img[off..off + BLOCK_SIZE];
        b[0] = 18;
        b[1] = 1;
        b[2] = b'A';
        b[0x90..0xA0].copy_from_slice(b"BIG DISK\xA0\xA0\xA0\xA0\xA0\xA0\xA0\xA0");
        // Dolphin extended BAM at 0xAC: tracks 36-40 all free (17 sectors each).
        for t in 0..5 {
            let base = 0xAC + t * 4;
            b[base] = 17;
            b[base + 1] = 0xFF;
            b[base + 2] = 0xFF;
            b[base + 3] = 0x01;
        }
        // Empty, terminated directory.
        let doff = geometry::ts_to_offset(18, 1, 40).unwrap();
        img[doff] = 0;
        img[doff + 1] = 0xFF;
        img
    }

    #[test]
    fn detects_and_counts_40_track() {
        let disk = Disk::load(synthetic40()).unwrap();
        assert_eq!(disk.track_count(), 40);
        assert_eq!(disk.dos(), DosFormat::Dolphin);
        // Tracks 1-35 all zero free; 36-40 contribute 17 each -> 85 free.
        assert_eq!(disk.blocks_free().unwrap(), 85);
        let bam = disk.bam().unwrap();
        assert_eq!(bam.is_allocated(40, 0), Ok(false)); // marked free
        assert_eq!(bam.free_count(40), Some(17));
    }

    #[test]
    fn set_dos_overrides_detection() {
        let mut disk = Disk::load(synthetic40()).unwrap();
        disk.set_dos(DosFormat::Cbm); // pretend we don't trust detection
        assert_eq!(disk.blocks_free().unwrap(), 0); // extended tracks no longer counted
        assert!(disk.bam().unwrap().is_allocated(40, 0).is_err());
    }

    /// Build a REL file: record length 4, two records "AAAA"/"BBBB" in one data
    /// block at 1/0, indexed by a single side sector at 1/1.
    fn rel_entry_and_image() -> (Vec<u8>, Entry) {
        let mut img = synthetic();
        // Data block 1/0: final block, 8 bytes of record data.
        put(&mut img, 1, 0, &|b| {
            b[0] = 0; // last data block
            b[1] = (2 + 8 - 1) as u8; // last valid byte index = 9
            b[2..10].copy_from_slice(b"AAAABBBB");
        });
        // Side sector 1/1: ss #0, record length 4, one data-block pointer (1/0).
        put(&mut img, 1, 1, &|b| {
            b[0] = 0; // no next side sector
            b[1] = 0xFF;
            b[2] = 0; // side-sector number
            b[3] = 4; // record length
            b[4] = 1; // side-sector group: ss0 at 1/1
            b[5] = 1;
            b[SIDE_SECTOR_POINTER_BASE] = 1; // data block pointer: 1/0
            b[SIDE_SECTOR_POINTER_BASE + 1] = 0;
        });
        let entry = Entry {
            file_type: FileType::Rel,
            closed: true,
            locked: false,
            name: "DATA".into(),
            name_raw: [0; 16],
            first_track: 1,
            first_sector: 0,
            side_track: 1,
            side_sector: 1,
            rel_record_len: 4,
            blocks: 2,
        };
        (img, entry)
    }

    #[test]
    fn reads_rel_side_sectors_and_records() {
        let (img, entry) = rel_entry_and_image();
        let disk = Disk::load(img).unwrap();
        assert_eq!(disk.side_sector_chain(&entry).unwrap(), vec![(1, 1)]);
        assert_eq!(disk.rel_data_blocks(&entry).unwrap(), vec![(1, 0)]);
        let rel = disk.read_rel(&entry).unwrap();
        assert_eq!(rel.record_len, 4);
        assert_eq!(rel.records, vec![b"AAAA".to_vec(), b"BBBB".to_vec()]);
    }

    #[test]
    fn rel_on_non_rel_is_rejected() {
        let disk = Disk::load(synthetic()).unwrap();
        let prg = disk.find_entry("game").unwrap().unwrap(); // GAME is a PRG
        assert_eq!(disk.read_rel(&prg).err(), Some(Error::NotRelativeFile));
    }

    #[test]
    fn blank_format_is_consistent() {
        let disk = Disk::format("my disk", "42");
        assert_eq!(disk.track_count(), 35);
        assert_eq!(disk.blocks_free().unwrap(), 664);
        assert_eq!(disk.header().unwrap().name, "MY DISK");
        assert_eq!(disk.header().unwrap().id, "42");
        assert!(disk.directory().unwrap().is_empty());
        assert!(disk.validate().unwrap().is_clean());
    }

    #[test]
    fn write_then_read_back() {
        let mut disk = Disk::format("my disk", "42");
        let alpha = vec![0xABu8; 300]; // 2 blocks
        let beta: Vec<u8> = (0..1000u32).map(|x| x as u8).collect(); // 4 blocks
        disk.write_file("alpha", FileType::Prg, &alpha).unwrap();
        disk.write_file("beta", FileType::Seq, &beta).unwrap();

        // Reload from the raw bytes to prove it is all in the image.
        let disk = Disk::load(disk.as_bytes().to_vec()).unwrap();
        let dir = disk.directory().unwrap();
        assert_eq!(dir.len(), 2);

        let a = disk.find_entry("alpha").unwrap().unwrap();
        assert_eq!(a.file_type, FileType::Prg);
        assert_eq!(disk.read_entry(&a).unwrap(), alpha);
        let b = disk.find_entry("beta").unwrap().unwrap();
        assert_eq!(b.file_type, FileType::Seq);
        assert_eq!(disk.read_entry(&b).unwrap(), beta);

        assert!(disk.validate().unwrap().is_clean());
        assert_eq!(disk.blocks_free().unwrap(), 664 - 6); // 2 + 4 data blocks
    }

    #[test]
    fn write_spills_to_second_directory_sector() {
        let mut disk = Disk::format("d", "01");
        for i in 0..12u8 {
            disk.write_file(&format!("f{i}"), FileType::Prg, &[i; 10])
                .unwrap();
        }
        let disk = Disk::load(disk.as_bytes().to_vec()).unwrap();
        assert_eq!(disk.directory().unwrap().len(), 12); // needs 2 directory sectors
        assert!(disk.validate().unwrap().is_clean());
    }

    #[test]
    fn disk_full_is_reported_without_mutation() {
        let mut disk = Disk::format("d", "01");
        let before = disk.blocks_free().unwrap();
        let too_big = vec![0u8; 664 * 254 + 1];
        assert_eq!(
            disk.write_file("big", FileType::Prg, &too_big).err(),
            Some(Error::DiskFull)
        );
        assert_eq!(disk.blocks_free().unwrap(), before); // unchanged
        assert!(disk.directory().unwrap().is_empty());
    }

    #[test]
    fn scratch_frees_blocks_and_hides_entry() {
        let mut disk = Disk::format("d", "01");
        disk.write_file("keep", FileType::Prg, &[1u8; 300]).unwrap(); // 2 blocks
        disk.write_file("gone", FileType::Prg, &[2u8; 600]).unwrap(); // 3 blocks
        let before = disk.blocks_free().unwrap();

        assert_eq!(disk.scratch("gone").unwrap(), 3);
        assert_eq!(disk.blocks_free().unwrap(), before + 3);
        assert_eq!(disk.scratch("missing").err(), Some(Error::FileNotFound));

        let disk = Disk::load(disk.as_bytes().to_vec()).unwrap();
        assert!(disk.find_entry("gone").unwrap().is_none());
        assert!(disk.find_entry("keep").unwrap().is_some());
        assert!(disk.validate().unwrap().is_clean());
    }

    #[test]
    fn scratched_slot_is_reused() {
        let mut disk = Disk::format("d", "01");
        disk.write_file("a", FileType::Prg, &[0u8; 10]).unwrap();
        disk.scratch("a").unwrap();
        disk.write_file("b", FileType::Prg, &[0u8; 10]).unwrap();
        let dir = disk.directory().unwrap();
        assert_eq!(dir.len(), 1); // reused the freed slot
        assert_eq!(dir[0].name, "B");
    }

    #[test]
    fn rename_changes_name_only() {
        let mut disk = Disk::format("d", "01");
        let data = vec![7u8; 500];
        disk.write_file("oldname", FileType::Prg, &data).unwrap();
        disk.rename("oldname", "newname").unwrap();
        assert_eq!(disk.rename("missing", "x").err(), Some(Error::FileNotFound));

        let disk = Disk::load(disk.as_bytes().to_vec()).unwrap();
        assert!(disk.find_entry("oldname").unwrap().is_none());
        let e = disk.find_entry("newname").unwrap().unwrap();
        assert_eq!(disk.read_entry(&e).unwrap(), data); // data intact
    }

    #[test]
    fn d81_format_write_read_roundtrip() {
        let mut disk = Disk::format_d81("big disk", "99");
        assert_eq!(disk.track_count(), 80);
        assert_eq!(disk.geometry(), Geometry::Cbm1581);
        assert_eq!(disk.blocks_free().unwrap(), 3160);
        assert_eq!(disk.header().unwrap().name, "BIG DISK");
        assert_eq!(disk.header().unwrap().id, "99");
        assert_eq!(disk.header().unwrap().dos_type, "3D");

        let data: Vec<u8> = (0..2000u32).map(|x| (x * 7) as u8).collect(); // 8 blocks
        disk.write_file("payload", FileType::Prg, &data).unwrap();
        disk.write_file("second", FileType::Seq, &[0xEE; 50])
            .unwrap();

        let disk = Disk::load(disk.as_bytes().to_vec()).unwrap();
        assert_eq!(disk.geometry(), Geometry::Cbm1581);
        assert_eq!(disk.directory().unwrap().len(), 2);
        let e = disk.find_entry("payload").unwrap().unwrap();
        assert_eq!(disk.read_entry(&e).unwrap(), data);
        assert!(disk.validate().unwrap().is_clean());
        assert_eq!(disk.blocks_free().unwrap(), 3160 - 8 - 1);
    }

    #[test]
    fn d81_bam_is_bounds_checked() {
        let disk = Disk::format_d81("d", "01");
        assert!(disk.block(80, 39).is_ok()); // last block
        assert!(disk.block(80, 40).is_err()); // sector out of range
        assert!(disk.block(81, 0).is_err()); // track out of range
    }

    #[test]
    fn d71_format_write_read_roundtrip() {
        let mut disk = Disk::format_d71("double", "71");
        assert_eq!(disk.track_count(), 70);
        assert_eq!(disk.geometry(), Geometry::Cbm1571);
        assert_eq!(disk.blocks_free().unwrap(), 1328); // matches c1541's blank D71
        assert_eq!(disk.header().unwrap().name, "DOUBLE");
        assert_eq!(disk.header().unwrap().id, "71");

        // Larger than side 0's 664-block capacity, so it must spill to side 1.
        let data: Vec<u8> = (0..175_000u32).map(|x| (x * 3) as u8).collect();
        let n_blocks = data.len().div_ceil(254); // 690 blocks
        disk.write_file("big", FileType::Prg, &data).unwrap();

        let disk = Disk::load(disk.as_bytes().to_vec()).unwrap();
        assert_eq!(disk.geometry(), Geometry::Cbm1571);
        let e = disk.find_entry("big").unwrap().unwrap();
        let chain = disk
            .file_block_chain(e.first_track, e.first_sector)
            .unwrap();
        assert!(
            chain.iter().any(|&(t, _)| t > 35),
            "file should reach side 1"
        );
        assert_eq!(disk.read_entry(&e).unwrap(), data);
        assert!(disk.validate().unwrap().is_clean());
        assert_eq!(disk.blocks_free().unwrap(), 1328 - n_blocks as u16);
    }

    #[test]
    fn d80_and_d82_write_read_and_map() {
        for mut disk in [Disk::format_d80("PET", "80"), Disk::format_d82("PET", "82")] {
            let free = disk.blocks_free().unwrap();
            assert_eq!(free, if disk.track_count() == 77 { 2052 } else { 4133 });
            let data: Vec<u8> = (0..5000u32).map(|i| (i * 7) as u8).collect();
            disk.write_file("PROGRAM", FileType::Prg, &data).unwrap();
            assert_eq!(disk.blocks_free().unwrap(), free - 20);
            let e = disk.find_entry("PROGRAM").unwrap().unwrap();
            assert_eq!(disk.read_entry(&e).unwrap(), data);
            assert!(disk.validate().unwrap().is_clean());
            assert!(disk.repair_plan().choices.is_empty());
            assert!(disk.block_map().problems.is_empty());
            disk.set_header("RENAMED", "R2").unwrap();
            let h = disk.header().unwrap();
            assert_eq!(
                (h.name.as_str(), h.id.as_str(), h.dos_type.as_str()),
                ("RENAMED", "R2", "2C")
            );
            // With an error map on the end, it still loads.
            let mut bytes = disk.as_bytes().to_vec();
            bytes.resize(bytes.len() + disk.geometry().total_blocks() as usize, 1);
            assert_eq!(Disk::load(bytes).unwrap().header().unwrap().name, "RENAMED");
        }
    }

    #[test]
    fn an_x64_is_read_past_its_header_and_saved_with_it() {
        let mut d = Disk::format_d81("INNER", "81");
        d.write_file("A", FileType::Prg, &[1, 8, 2]).unwrap();
        let mut header = X64_MAGIC.to_vec();
        header.extend([1, 2, 8, 80]);
        header.resize(X64_HEADER, 0);
        let mut x64 = header.clone();
        x64.extend_from_slice(d.as_bytes());
        let mut disk = Disk::load(x64).unwrap();
        assert!(disk.is_x64());
        assert_eq!(disk.geometry(), Geometry::Cbm1581);
        assert_eq!(disk.header().unwrap().name, "INNER");
        disk.write_file("B", FileType::Seq, b"hello").unwrap();
        assert_eq!(&disk.as_bytes()[..X64_HEADER], &header[..]);
        let inner = Disk::load(disk.image_bytes().to_vec()).unwrap();
        assert!(!inner.is_x64());
        let b = inner.find_entry("B").unwrap().unwrap();
        assert_eq!(inner.read_entry(&b).unwrap(), b"hello");
        // A header with no disk of a known size behind it isn't one, and a
        // D2M's size isn't taken from an X64.
        assert!(Disk::load(header.clone()).is_err());
        let mut odd = header;
        odd.resize(X64_HEADER + 1658880, 0);
        assert!(Disk::load(odd).is_err());
    }

    #[test]
    fn d71_side1_bounds() {
        let disk = Disk::format_d71("d", "01");
        assert!(disk.block(70, 16).is_ok()); // last track, 17 sectors (0..16)
        assert!(disk.block(70, 17).is_err());
        assert!(disk.block(71, 0).is_err());
    }

    /// A minimal 25-track CMD-native D2M: header 1/1, BAM from 1/2, an empty
    /// directory at 1/34. `alloc` lists the blocks the BAM marks in use.
    fn dnp_image(alloc: &[(u8, u8)]) -> Disk {
        let mut d = vec![0u8; 1_658_880];
        let at = |t: usize, s: usize| ((t - 1) * 256 + s) * 256;
        d[at(1, 1)..at(1, 1) + 3].copy_from_slice(&[1, 34, b'H']);
        d[at(1, 2) + 8] = 25; // last track
        d[at(1, 34) + 1] = 0xFF; // directory: end of chain
        for t in 1..=25usize {
            let bitmap = if t <= 7 {
                at(1, 2) + 0x20 + (t - 1) * 32
            } else {
                at(1, 3 + (t - 8) / 8) + ((t - 8) % 8) * 32
            };
            d[bitmap..bitmap + 32].fill(0xFF);
            for &(at_t, s) in alloc {
                if at_t as usize == t {
                    // DNP numbers sectors from bit 7.
                    d[bitmap + s as usize / 8] &= !(0x80 >> (s % 8));
                }
            }
        }
        Disk::load(d).unwrap()
    }

    #[test]
    fn dnp_bam_numbers_sectors_from_bit_7() {
        // Track 1 blocks 0-34 (boot, header, BAM, directory) plus a file's
        // worth of blocks at the start of track 2.
        let used: Vec<(u8, u8)> = (0..35)
            .map(|s| (1, s))
            .chain((0..10).map(|s| (2, s)))
            .collect();
        let mut disk = dnp_image(&used);
        assert_eq!(disk.bam_is_allocated(1, 34), Ok(true));
        assert_eq!(disk.bam_is_allocated(1, 35), Ok(false));
        assert_eq!(disk.bam_is_allocated(2, 9), Ok(true));
        assert_eq!(disk.bam_is_allocated(2, 10), Ok(false));
        // Directory track excluded: 24 tracks of 256, less the 10 used.
        assert_eq!(disk.blocks_free().unwrap(), 24 * 256 - 10);

        disk.write_file("NEW", FileType::Prg, &[7u8; 254 * 20])
            .unwrap();
        let e = disk.find_entry("NEW").unwrap().unwrap();
        let chain = disk
            .file_block_chain(e.first_track, e.first_sector)
            .unwrap();
        assert_eq!(chain.len(), 20);
        for b in &chain {
            assert!(!used.contains(b), "new file took in-use block {b:?}");
            assert_eq!(disk.bam_is_allocated(b.0, b.1), Ok(true));
        }
        // From the first free block on track 1, which (as c1541 counts)
        // blocks free leaves out.
        assert_eq!(chain[0], (1, 64));
        assert_eq!(chain[19], (1, 83));
        assert_eq!(disk.blocks_free().unwrap(), 24 * 256 - 10);
        assert!(disk.validate().unwrap().is_clean());
    }

    /// Set bits in the type byte of `name`'s directory slot, or store the
    /// GEOS info-block pointer (bytes 21/22).
    fn patch_slot(disk: &mut Disk, name: &str, f: impl Fn(&mut [u8])) {
        let (t, s, slot) = disk.entry_location(name).unwrap().unwrap();
        f(&mut disk.block_mut(t, s).unwrap()[slot * SLOT_SIZE..][..SLOT_SIZE]);
    }

    #[test]
    fn copy_file_from_keeps_name_bytes_type_and_lock() {
        let mut src = Disk::format("source", "s1");
        let prg: Vec<u8> = (0..1000u32).map(|i| (i * 7) as u8).collect();
        src.write_file("GAME", FileType::Prg, &prg).unwrap();
        src.write_file("NOTES", FileType::Seq, b"HELLO").unwrap();
        // A shifted-space in the name and a locked flag.
        patch_slot(&mut src, "GAME", |e| {
            e[2] |= 0x40;
            e[9] = 0xA0;
            e[10] = b'X';
        });
        let entries = src.directory().unwrap();
        let mut dst = Disk::format_d81("target", "t1");
        let free = dst.blocks_free().unwrap();
        for e in &entries {
            dst.copy_file_from(&src, e).unwrap();
        }
        let copied = dst.directory().unwrap();
        assert_eq!(copied.len(), 2);
        for (a, b) in entries.iter().zip(&copied) {
            assert_eq!(
                (a.name_raw, a.file_type, a.locked, a.blocks),
                (b.name_raw, b.file_type, b.locked, b.blocks)
            );
            assert_eq!(src.read_entry(a).unwrap(), dst.read_entry(b).unwrap());
        }
        assert_eq!(dst.blocks_free().unwrap(), free - 4 - 1);
        assert!(dst.validate().unwrap().is_clean());

        // Again: both names are taken now, and nothing changes.
        let before = dst.as_bytes().to_vec();
        assert!(matches!(
            dst.copy_file_from(&src, &entries[1]),
            Err(Error::FileExists)
        ));
        assert_eq!(dst.as_bytes(), &before[..]);
    }

    #[test]
    fn a_file_in_a_freed_first_slot_keeps_the_directory_chain() {
        // Nine files take a second directory block; the first slot of the
        // first block holds that block's link, which a new file there keeps.
        let mut d = Disk::format("dir", "01");
        for i in 0..9 {
            d.write_file(&format!("F{i}"), FileType::Prg, b"x").unwrap();
        }
        d.scratch("F0").unwrap();
        d.write_file("NEW", FileType::Prg, b"y").unwrap();
        let names: Vec<String> = d.directory().unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names.len(), 9, "{names:?}");
        assert_eq!(names[0], "NEW");
    }

    #[test]
    fn copy_file_from_refuses_broken_rel_geos_and_overfull_copies() {
        let mut src = Disk::format_d81("source", "s1");
        src.write_file("REL", FileType::Prg, b"x").unwrap();
        src.write_file("BIG", FileType::Prg, &vec![1u8; 254 * 700])
            .unwrap();
        patch_slot(&mut src, "REL", |e| e[2] = 0x84);
        let mut dst = Disk::format("target", "t1");
        let before = dst.as_bytes().to_vec();
        let entries = src.directory().unwrap();
        // A REL entry with no record length or side sectors has no records
        // to copy.
        assert!(matches!(
            dst.copy_file_from(&src, &entries[0]),
            Err(Error::InvalidRecordLength)
        ));
        assert!(matches!(
            dst.copy_file_from(&src, &entries[1]),
            Err(Error::DiskFull)
        ));
        assert_eq!(dst.as_bytes(), &before[..]);

        // On a GEOS disk, a file with an info block is a GEOS file, which
        // only goes onto a GEOS disk; a plain PRG next to it still copies.
        let mut geos = Disk::format("geos", "g1");
        geos.block_mut(18, 0).unwrap()[0xAD..0xAD + 11].copy_from_slice(b"GEOS format");
        geos.write_file("DESKTOP", FileType::Usr, b"geos").unwrap();
        geos.write_file("PLAIN", FileType::Prg, b"plain").unwrap();
        patch_slot(&mut geos, "DESKTOP", |e| (e[21], e[22]) = (19, 5));
        assert!(geos.is_geos() && !src.is_geos());
        let entries = geos.directory().unwrap();
        assert!(matches!(
            dst.copy_file_from(&geos, &entries[0]),
            Err(Error::CannotCopy("GEOS files onto a disk that isn't GEOS"))
        ));
        dst.copy_file_from(&geos, &entries[1]).unwrap();
        assert_eq!(dst.directory().unwrap()[0].name, "PLAIN");
    }
}
