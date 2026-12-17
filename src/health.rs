//! A disk's health report: what a validate doesn't look at, but someone
//! checking an old dump wants to know.
//!
//! - **Read errors:** the error table some images carry after the disk (a
//!   byte per block; a G64 gets one from the sectors that didn't decode),
//!   with the file each bad block belongs to.
//! - **Tracks 36 to 40** (or 42) of a longer disk: data there, and whether a file
//!   or the BAM knows of it.
//! - **Lost blocks:** marked used in the BAM, but no file has them.
//! - **Interleave:** how far apart each file's blocks are on a track, next
//!   to the drive's own spacing.
//! - **DOS type** in the header, against the drive's own.
//! - **Block counts** in the directory that don't match the file.
//!
//! Some of these are damage, and some are how copy protection works: a
//! loader that checks for a read error it put there on purpose, data on
//! tracks the DOS doesn't use, blocks hidden from the directory. The report
//! lists those as signs of copy protection. They are signs, not proof.

use std::collections::BTreeMap;

use crate::bam::DosFormat;
use crate::blockmap::{BamState, BlockStatus, Owner};
use crate::directory::FileType;
use crate::disk::Disk;
use crate::geometry::Geometry;

/// How a check came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Nothing to see.
    Good,
    /// Worth knowing; not damage.
    Note,
    /// Blocks that can't be read, or the disk disagrees with itself.
    Warning,
}

/// One check of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthCheck {
    pub title: &'static str,
    pub level: Level,
    /// One line on what it found.
    pub summary: String,
    /// Each thing found, one per line.
    pub details: Vec<String>,
}

/// What [`Disk::health`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthReport {
    pub checks: Vec<HealthCheck>,
    /// Signs of copy protection, one line each. Empty when there are none.
    pub protection: Vec<String>,
}

impl HealthReport {
    /// The worst level any check came out at.
    pub fn worst(&self) -> Level {
        let rank = |l: Level| match l {
            Level::Good => 0,
            Level::Note => 1,
            Level::Warning => 2,
        };
        self.checks
            .iter()
            .map(|c| c.level)
            .max_by_key(|&l| rank(l))
            .unwrap_or(Level::Good)
    }

    /// The report as text, a check to a paragraph, then the signs of copy
    /// protection.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for c in &self.checks {
            let mark = match c.level {
                Level::Good => "ok  ",
                Level::Note => "note",
                Level::Warning => "WARN",
            };
            out.push_str(&format!("[{mark}] {}: {}\n", c.title, c.summary));
            for d in &c.details {
                out.push_str(&format!("       {d}\n"));
            }
        }
        if self.protection.is_empty() {
            out.push_str("\nNo signs of copy protection.\n");
        } else {
            out.push_str("\nSigns of copy protection:\n");
            for p in &self.protection {
                out.push_str(&format!("  - {p}\n"));
            }
        }
        out
    }
}

/// The DOS error number and its meaning for an error-table code, or `None`
/// for a block read without error.
pub fn read_error(code: u8) -> Option<(u8, &'static str)> {
    Some(match code {
        0x00 | 0x01 => return None,
        0x02 => (20, "header not found"),
        0x03 => (21, "no sync mark"),
        0x04 => (22, "data block not found"),
        0x05 => (23, "data checksum error"),
        0x06 => (24, "byte decoding error"),
        0x07 => (25, "write verify error"),
        0x08 => (26, "write protected"),
        0x09 => (27, "header checksum error"),
        0x0A => (28, "data block too long"),
        0x0B => (29, "disk ID mismatch"),
        0x0F => (74, "drive not ready"),
        _ => (0, "unknown error code"),
    })
}

/// Sectors as short ranges: `0, 3-5, 9`.
fn ranges(sectors: &[u8]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sectors.len() {
        let mut j = i;
        while j + 1 < sectors.len() && sectors[j + 1] == sectors[j] + 1 {
            j += 1;
        }
        out.push(if i == j {
            sectors[i].to_string()
        } else {
            format!("{}-{}", sectors[i], sectors[j])
        });
        i = j + 1;
    }
    out.join(", ")
}

/// Whether a block holds nothing: all zero, or as a 1541 formats it (`$4B`
/// then `$01`s).
fn is_blank(b: &[u8]) -> bool {
    b.iter().all(|&x| x == 0) || (b[0] == 0x4B && b[1..].iter().all(|&x| x == 0x01))
}

impl Disk {
    /// Check the disk's health: read errors, tracks 36 to 40, lost blocks,
    /// interleave, DOS type and block counts. See the [module](self) docs.
    pub fn health(&self) -> HealthReport {
        let map = self.block_map();
        let geom = self.geometry();
        let mut checks = Vec::new();
        let mut protection = Vec::new();
        let owner_name = |o: Owner| match o {
            Owner::File(i) => format!("\"{}\"", map.files[i].name),
            Owner::System => "the directory or BAM".to_string(),
            Owner::None => "no file".to_string(),
        };

        // Read errors, from the error table.
        let mut check = HealthCheck {
            title: "Read errors",
            level: Level::Good,
            summary: String::new(),
            details: Vec::new(),
        };
        match self.error_table() {
            None => {
                check.summary = "the image has no error table, so it doesn't say".into();
            }
            Some(table) => {
                // (track, error, owner) -> sectors
                let mut found: BTreeMap<(u8, u8, String), Vec<u8>> = BTreeMap::new();
                let (mut bad, mut in_files, mut unused) = (0, 0, 0);
                let mut files_hit: Vec<String> = Vec::new();
                let mut i = 0;
                for t in 1..=self.track_count() {
                    for s in 0..geom.sector_count(t).unwrap_or(0) as u8 {
                        let code = table.get(i).copied().unwrap_or(1);
                        i += 1;
                        let Some((dos, _)) = read_error(code) else {
                            continue;
                        };
                        let owner = map.get(t, s).map_or(Owner::None, |b| b.owner);
                        bad += 1;
                        match owner {
                            Owner::File(_) => {
                                in_files += 1;
                                let n = owner_name(owner);
                                if !files_hit.contains(&n) {
                                    files_hit.push(n);
                                }
                            }
                            Owner::None => unused += 1,
                            Owner::System => {}
                        }
                        found
                            .entry((t, dos, owner_name(owner)))
                            .or_default()
                            .push(s);
                    }
                }
                if bad == 0 {
                    check.summary = "none in the error table".into();
                } else {
                    check.level = Level::Warning;
                    check.summary = format!(
                        "{bad} block{} the drive couldn't read",
                        if bad == 1 { "" } else { "s" }
                    );
                    for ((t, dos, owner), sectors) in &found {
                        let what = read_error(table_code(*dos)).map_or("", |(_, w)| w);
                        check.details.push(format!(
                            "track {t}, sector{} {}: error {dos}, {what} ({owner})",
                            if sectors.len() == 1 { "" } else { "s" },
                            ranges(sectors)
                        ));
                    }
                    if unused > 0 {
                        protection.push(format!(
                            "read errors on {unused} block{} no file uses: a loader can check \
                             for an error put there on purpose",
                            if unused == 1 { "" } else { "s" }
                        ));
                    }
                    if in_files > 0 {
                        protection.push(format!(
                            "read errors in {}: on purpose, or damage to the files",
                            files_hit.join(", ")
                        ));
                    }
                }
            }
        }
        checks.push(check);

        // What the image of the raw tracks is called, for a disk read from one.
        let raw = self.raw_format().unwrap_or("G64");
        // Tracks 36 to 40 (or 42) of a 40- or 42-track disk.
        if let Geometry::Cbm1541 { tracks } = geom {
            let mut check = HealthCheck {
                title: "Tracks 36-40",
                level: Level::Good,
                summary: String::new(),
                details: Vec::new(),
            };
            let past = self.g64_extras().map_or(&[][..], |x| &x.extra_tracks[..]);
            if tracks <= 35 && !past.is_empty() {
                // A G64 can hold tracks a D64 made from it can't.
                check.level = Level::Note;
                let list: Vec<String> = past.iter().map(|(t, _)| t.to_string()).collect();
                check.summary = format!(
                    "the {raw} has something on track{} {}, past where a 1541 formats",
                    if past.len() == 1 { "" } else { "s" },
                    list.join(", ")
                );
                for &(t, n) in past {
                    check.details.push(match n {
                        0 => format!("track {t}: written, but no sector on it reads"),
                        1 => format!("track {t}: 1 sector reads"),
                        n => format!("track {t}: {n} sectors read"),
                    });
                }
                protection.push(format!(
                    "the {raw} has something on track{} {} (the disk made from it ends at 35)",
                    if past.len() == 1 { "" } else { "s" },
                    list.join(", ")
                ));
            } else if tracks <= 35 {
                check.summary = "35 tracks, as a 1541 formats them".into();
            } else {
                let (mut in_files, mut hidden) = (0, 0);
                let mut hidden_tracks: Vec<u8> = Vec::new();
                for t in 36..=tracks {
                    for s in 0..geom.sector_count(t).unwrap_or(0) as u8 {
                        let owned = map
                            .get(t, s)
                            .is_some_and(|b| matches!(b.owner, Owner::File(_)));
                        if owned {
                            in_files += 1;
                        } else if self.block(t, s).is_ok_and(|b| !is_blank(b)) {
                            hidden += 1;
                            if !hidden_tracks.contains(&t) {
                                hidden_tracks.push(t);
                            }
                        }
                    }
                }
                let bam = match (self.dos(), tracks > 40) {
                    (DosFormat::Cbm, _) => "the BAM covers tracks 1-35 only",
                    (DosFormat::Dolphin, false) => "the BAM covers them (DolphinDOS)",
                    (DosFormat::Speed, false) => "the BAM covers them (SpeedDOS)",
                    (DosFormat::Dolphin, true) => {
                        "the BAM covers 36-40 (DolphinDOS), but no DOS's BAM has 41-42"
                    }
                    (DosFormat::Speed, true) => {
                        "the BAM covers 36-40 (SpeedDOS), but no DOS's BAM has 41-42"
                    }
                };
                check.summary = format!("{tracks} tracks; {bam}");
                if in_files > 0 {
                    check.level = Level::Note;
                    check
                        .details
                        .push(format!("{in_files} blocks there are in files"));
                }
                if hidden > 0 {
                    check.level = Level::Note;
                    let list: Vec<String> = hidden_tracks.iter().map(u8::to_string).collect();
                    check.details.push(format!(
                        "{hidden} blocks there hold data no file uses (track {})",
                        list.join(", ")
                    ));
                    protection.push(format!(
                        "data on tracks past 35 that no file uses ({hidden} blocks)"
                    ));
                }
                if in_files == 0 && hidden == 0 {
                    check.summary.push_str("; nothing is on them");
                }
            }
            checks.push(check);
        }

        // What else a G64 holds: sectors held twice, and half tracks.
        if let Some(x) = self.g64_extras() {
            let mut twice = HealthCheck {
                title: "Sectors held twice",
                level: Level::Good,
                summary: format!("no track of the {raw} holds a sector twice"),
                details: Vec::new(),
            };
            if !x.duplicates.is_empty() {
                let n = x.duplicates.len();
                twice.level = Level::Note;
                twice.summary = format!(
                    "{n} sector{} the {raw} holds more than once; the first copy is the one read",
                    if n == 1 { "" } else { "s" }
                );
                for &(t, s, copies) in &x.duplicates {
                    twice
                        .details
                        .push(format!("track {t}, sector {s}: {copies} copies"));
                }
                protection.push(format!(
                    "{n} sector{} held more than once on a track: a loader can read another \
                     copy than DOS does",
                    if n == 1 { "" } else { "s" }
                ));
            }
            checks.push(twice);
            let mut half = HealthCheck {
                title: "Half tracks",
                level: Level::Good,
                summary: format!("nothing is on the {raw}'s half tracks"),
                details: Vec::new(),
            };
            if !x.half_tracks.is_empty() {
                let list: Vec<String> = x.half_tracks.iter().map(|t| format!("{t}.5")).collect();
                half.level = Level::Note;
                half.summary = format!(
                    "the {raw} has something on half track{} {}",
                    if list.len() == 1 { "" } else { "s" },
                    list.join(", ")
                );
                protection.push(format!(
                    "something on half track{} {}, between the tracks DOS uses",
                    if list.len() == 1 { "" } else { "s" },
                    list.join(", ")
                ));
            }
            checks.push(half);
        }

        // Lost blocks: used in the BAM, by nothing.
        let mut lost: BTreeMap<u8, Vec<u8>> = BTreeMap::new();
        for (ti, row) in map.tracks.iter().enumerate() {
            for (s, b) in row.iter().enumerate() {
                if b.status() == BlockStatus::Orphan && b.bam == BamState::Allocated {
                    lost.entry(ti as u8 + 1).or_default().push(s as u8);
                }
            }
        }
        let n_lost: usize = lost.values().map(Vec::len).sum();
        checks.push(HealthCheck {
            title: "Lost blocks",
            level: if n_lost == 0 {
                Level::Good
            } else {
                Level::Note
            },
            summary: if n_lost == 0 {
                "none: every block the BAM marks used is in a file".into()
            } else {
                format!(
                    "{n_lost} block{} marked used that no file has (Validate / Repair can \
                     free them)",
                    if n_lost == 1 { "" } else { "s" }
                )
            },
            details: lost
                .iter()
                .map(|(t, s)| format!("track {t}, sectors {}", ranges(s)))
                .collect(),
        });
        if n_lost > 0 {
            protection.push(format!(
                "{n_lost} block{} marked used that no file has: a boot loader or \
                 protection can hide data there",
                if n_lost == 1 { "" } else { "s" }
            ));
        }

        // Interleave: the usual distance from one block of a file to the
        // next on the same track.
        let standard = match geom {
            Geometry::Cbm1541 { .. } => Some(10),
            Geometry::Cbm1571 => Some(6),
            Geometry::Cbm1581 => Some(1),
            _ => None,
        };
        if let Some(standard) = standard {
            let mut odd: Vec<String> = Vec::new();
            let mut checked = 0;
            for (i, e) in map.files.iter().enumerate() {
                if e.file_type == FileType::Rel || self.is_vlir(e) {
                    continue;
                }
                let Some(step) = usual_step(self, &map.chains[i]) else {
                    continue;
                };
                checked += 1;
                if step != standard {
                    odd.push(format!("\"{}\": {step}", e.name));
                }
            }
            checks.push(HealthCheck {
                title: "Interleave",
                level: if odd.is_empty() {
                    Level::Good
                } else {
                    Level::Note
                },
                summary: if checked == 0 {
                    "no file is long enough to tell".into()
                } else if odd.is_empty() {
                    format!("every file's blocks are {standard} sectors apart, the drive's own")
                } else {
                    format!(
                        "{} of {checked} file{} not {standard} sectors apart, the drive's own \
                         (another spacing can load faster or slower, or mean a fast loader)",
                        odd.len(),
                        if checked == 1 { " is" } else { "s are" }
                    )
                },
                details: odd,
            });
        }

        // DOS type.
        let usual = match geom {
            Geometry::Cbm1541 { .. } | Geometry::Cbm1571 => Some("2A"),
            Geometry::Cbm1581 => Some("3D"),
            Geometry::Cbm8050 | Geometry::Cbm8250 => Some("2C"),
            Geometry::CmdNative { .. } => None,
        };
        if let (Some(usual), Ok(h)) = (usual, self.header()) {
            let same = h.dos_type == usual;
            checks.push(HealthCheck {
                title: "DOS type",
                level: if same { Level::Good } else { Level::Note },
                summary: if same {
                    format!("\"{usual}\", the drive's own")
                } else {
                    format!("\"{}\", not the drive's \"{usual}\"", h.dos_type)
                },
                details: Vec::new(),
            });
            if !same {
                protection.push(format!(
                    "an unusual DOS type \"{}\" in the header: a drive won't write to it",
                    h.dos_type
                ));
            }
        }

        // Block counts in the directory.
        let mut counts = Vec::new();
        for (i, e) in map.files.iter().enumerate() {
            if self.is_placeholder(e) || e.file_type == FileType::Del && e.blocks == 0 {
                continue;
            }
            let real = map.chains[i].len();
            if usize::from(e.blocks) != real {
                counts.push(format!(
                    "\"{}\": listed as {}, has {real}",
                    e.name, e.blocks
                ));
            }
        }
        checks.push(HealthCheck {
            title: "Block counts",
            level: if counts.is_empty() {
                Level::Good
            } else {
                Level::Note
            },
            summary: if counts.is_empty() {
                "every file is as long as the directory says".into()
            } else {
                format!(
                    "{} file{} a different length from the directory's",
                    counts.len(),
                    if counts.len() == 1 { " has" } else { "s have" }
                )
            },
            details: counts,
        });

        // Broken chains and shared blocks, which Validate / Repair covers.
        let (.., conflict) = map.counts();
        if conflict > 0 || !map.problems.is_empty() {
            checks.push(HealthCheck {
                title: "Structure",
                level: Level::Warning,
                summary: "broken chains or blocks two files share: see Validate / Repair".into(),
                details: map.problems.clone(),
            });
        }

        HealthReport { checks, protection }
    }
}

/// The error-table code for a DOS error number (the reverse of
/// [`read_error`]).
fn table_code(dos: u8) -> u8 {
    match dos {
        20..=29 => dos - 18,
        74 => 0x0F,
        _ => 0xFF,
    }
}

/// The most common distance between a file's blocks that follow each other
/// on the same track, or `None` with fewer than two such steps.
fn usual_step(disk: &Disk, chain: &[(u8, u8)]) -> Option<u8> {
    let mut steps: BTreeMap<u8, usize> = BTreeMap::new();
    for w in chain.windows(2) {
        let ((t1, s1), (t2, s2)) = (w[0], w[1]);
        if t1 != t2 {
            continue;
        }
        let spt = disk.geometry().sector_count(t1)? as u8;
        *steps.entry((s2 + spt - s1) % spt).or_default() += 1;
    }
    let (&step, &n) = steps.iter().max_by_key(|&(_, n)| *n)?;
    (n >= 2).then_some(step)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find<'a>(r: &'a HealthReport, title: &str) -> &'a HealthCheck {
        r.checks.iter().find(|c| c.title == title).unwrap()
    }

    #[test]
    fn a_fresh_disk_is_healthy() {
        let r = Disk::format("FRESH", "01").health();
        assert_eq!(r.worst(), Level::Good, "{}", r.to_text());
        assert!(r.protection.is_empty());
        assert!(r.to_text().ends_with("No signs of copy protection.\n"));
    }

    #[test]
    fn read_errors_name_the_file_and_the_error() {
        let mut d = Disk::format("ERRORS", "01");
        d.write_file("GAME", FileType::Prg, &[1; 2000]).unwrap();
        let e = d.find_entry("GAME").unwrap().unwrap();
        let mut img = d.as_bytes().to_vec();
        let mut table = vec![1u8; 683];
        // GAME's first block, and two blocks of track 35 no file uses.
        let first = (1..e.first_track)
            .map(|t| d.geometry().sector_count(t).unwrap() as usize)
            .sum::<usize>()
            + e.first_sector as usize;
        table[first] = 0x05;
        table[683 - 2] = 0x02;
        table[683 - 1] = 0x02;
        img.extend_from_slice(&table);
        let d = Disk::load(img).unwrap();
        assert_eq!(d.error_table().unwrap().len(), 683);
        let r = d.health();
        let c = find(&r, "Read errors");
        assert_eq!(c.level, Level::Warning);
        assert_eq!(c.summary, "3 blocks the drive couldn't read");
        assert!(c.details.contains(&format!(
            "track {}, sector {}: error 23, data checksum error (\"GAME\")",
            e.first_track, e.first_sector
        )));
        assert!(c.details.contains(
            &"track 35, sectors 15-16: error 20, header not found (no file)".to_string()
        ));
        assert_eq!(r.protection.len(), 2, "{:?}", r.protection);
    }

    #[test]
    fn hidden_tracks_lost_blocks_and_an_odd_dos_type_are_signs() {
        let mut img = Disk::format("PROT", "01").as_bytes().to_vec();
        img.resize(196608, 0);
        let mut d = Disk::load(img).unwrap();
        d.block_mut(38, 3).unwrap()[..4].copy_from_slice(b"KEY!");
        d.block_mut(18, 0).unwrap()[0xA5..0xA7].copy_from_slice(b"4A");
        d.write_file("LOADER", FileType::Prg, &[9; 600]).unwrap();
        // Re-laid one block after another, as some fast loaders want it.
        let e = d.find_entry("LOADER").unwrap().unwrap();
        for (t, s) in d.file_block_chain(e.first_track, e.first_sector).unwrap() {
            d.bam_set(t, s, false);
        }
        let tight = [(17, 0), (17, 1), (17, 2)];
        for (i, &(t, s)) in tight.iter().enumerate() {
            d.bam_set(t, s, true);
            let b = d.block_mut(t, s).unwrap();
            (b[0], b[1]) = tight.get(i + 1).copied().unwrap_or((0, 0xFF));
        }
        // A block the BAM marks used but no file has.
        d.write_file("GONE", FileType::Prg, b"x").unwrap();
        d.block_mut(18, 1).unwrap()[32 + 2] = 0; // its slot, without freeing it
        let r = d.health();
        assert_eq!(find(&r, "Tracks 36-40").level, Level::Note);
        assert_eq!(find(&r, "Lost blocks").level, Level::Note);
        assert_eq!(
            find(&r, "DOS type").summary,
            "\"4A\", not the drive's \"2A\""
        );
        assert_eq!(find(&r, "Interleave").details, ["\"LOADER\": 1"]);
        assert_eq!(r.protection.len(), 3, "{:?}", r.protection);
    }

    #[test]
    fn a_wrong_block_count_is_noted() {
        let mut d = Disk::format("COUNTS", "01");
        d.write_file("SHORT", FileType::Prg, &[1; 600]).unwrap();
        d.block_mut(18, 1).unwrap()[30] = 1;
        let r = d.health();
        assert_eq!(
            find(&r, "Block counts").details,
            ["\"SHORT\": listed as 1, has 3"]
        );
    }

    #[test]
    fn sector_ranges_read_short() {
        assert_eq!(ranges(&[0, 3, 4, 5, 9]), "0, 3-5, 9");
        assert_eq!(ranges(&[7]), "7");
    }
}
