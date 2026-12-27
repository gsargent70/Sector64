//! Mending REL and GEOS files (DISK-07): each kind of damage on files made
//! on purpose, and VICE's `c1541` reading the mended REL files record for
//! record and finding nothing to change (skipped when it isn't on `PATH`).

use std::process::Command;

use sector64::repair::Fix;
use sector64::{Disk, FileType};

fn records(seed: usize, record_len: usize, count: usize) -> Vec<u8> {
    (0..record_len * count)
        .map(|i| (i * 7 + i / 251 + seed) as u8)
        .collect()
}

/// A disk of each kind with a REL file between two others.
fn disks() -> Vec<(&'static str, Disk, Vec<u8>)> {
    [
        ("d64", Disk::format("REL", "R1"), 300),
        ("d71", Disk::format_d71("REL", "R1"), 1000),
        ("d81", Disk::format_d81("REL", "R1"), 2000),
        ("d82", Disk::format_d82("REL", "R1"), 1200),
    ]
    .into_iter()
    .map(|(kind, mut d, count)| {
        let data = records(count, 100, count);
        d.write_file("BEFORE", FileType::Prg, &[1; 3000]).unwrap();
        d.write_rel("DATA", 100, &data).unwrap();
        d.write_file("AFTER", FileType::Seq, &[2; 3000]).unwrap();
        (kind, d, data)
    })
    .collect()
}

fn rel(d: &Disk) -> Vec<u8> {
    let e = d.find_entry("DATA").unwrap().unwrap();
    d.read_rel(&e).unwrap().records.concat()
}

fn data_chain(d: &Disk) -> Vec<(u8, u8)> {
    let e = d.find_entry("DATA").unwrap().unwrap();
    d.file_block_chain(e.first_track, e.first_sector).unwrap()
}

/// The side sectors, after any super side sector.
fn sides(d: &Disk) -> Vec<(u8, u8)> {
    let e = d.find_entry("DATA").unwrap().unwrap();
    let mut chain = d.file_block_chain(e.side_track, e.side_sector).unwrap();
    if d.block(e.side_track, e.side_sector).unwrap()[2] == 0xFE {
        chain.remove(0);
    }
    chain
}

/// The directory slot of DATA: the second entry of the first directory block.
fn slot(d: &mut Disk) -> &mut [u8] {
    let (t, s) = match d.geometry().tracks() {
        80 => (40, 3),
        77 | 154 => (39, 1),
        _ => (18, 1),
    };
    let b = d.block_mut(t, s).unwrap();
    assert_eq!(&b[32 + 5..32 + 9], b"DATA");
    &mut b[32..64]
}

/// Repair with the plan as offered, which must be one fix reading `text`.
fn mend(kind: &str, d: &mut Disk, text: &str) {
    let plan = d.repair_plan();
    let got: Vec<String> = plan.choices.iter().map(|c| c.fix.to_string()).collect();
    assert_eq!(got[0], text, "{kind}");
    // Side sectors that can no longer be reached are freed as well.
    let rest = &plan.choices[1..];
    assert!(
        rest.len() <= 1 && rest.iter().all(|c| matches!(c.fix, Fix::FreeLost { .. })),
        "{kind}: {got:?}"
    );
    assert!(
        plan.choices.iter().all(|c| c.apply),
        "{kind}: offered switched on"
    );
    d.repair(&plan).unwrap();
    let after = d.repair_plan();
    assert!(after.choices.is_empty(), "{kind}: {after:?}");
    assert!(d.validate().unwrap().is_clean(), "{kind}");
    for (name, byte) in [("BEFORE", 1), ("AFTER", 2)] {
        let e = d.find_entry(name).unwrap().unwrap();
        assert_eq!(d.read_entry(&e).unwrap(), vec![byte; 3000], "{kind}");
    }
}

/// `c1541` reads the REL file as `want`, and its validate changes nothing.
fn c1541_agrees(kind: &str, case: &str, d: &Disk, want: &[u8]) {
    if Command::new("c1541").arg("-help").output().is_err() {
        eprintln!("c1541 not found; skipping");
        return;
    }
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("repair_rel");
    std::fs::create_dir_all(&dir).unwrap();
    let img = dir.join(format!("{case}.{kind}"));
    let out = dir.join(format!("{case}-{kind}.bin"));
    std::fs::write(&img, d.as_bytes()).unwrap();
    let run = |args: &[&str]| {
        let o = Command::new("c1541").arg(&img).args(args).output().unwrap();
        assert!(o.status.success(), "{kind} {case}: c1541 {args:?}");
    };
    run(&["-read", "data,l", out.to_str().unwrap()]);
    let theirs = std::fs::read(&out).unwrap();
    assert!(theirs == want, "{kind} {case}: c1541 reads it differently");
    run(&["-validate"]);
    assert!(
        std::fs::read(&img).unwrap() == d.as_bytes(),
        "{kind} {case}: c1541 -validate changed the mended disk"
    );
}

const AGAIN: &str = "\"DATA\": write its side sectors again";

#[test]
fn side_sectors_are_written_again_from_the_data() {
    for (kind, good, data) in disks() {
        let free = good.blocks_free().unwrap();
        let side = sides(&good);
        let last = *side.last().unwrap();

        // A side sector wiped.
        let mut d = good.clone();
        d.block_mut(last.0, last.1).unwrap().fill(0);
        let why = if side.len() == 1 {
            "its side sectors don't list its data blocks"
        } else {
            // Its link went with it, so the others are all that's listed.
            "its side sectors don't list its data blocks"
        };
        mend(kind, &mut d, &format!("{AGAIN} ({why})"));
        assert!(rel(&d) == data, "{kind}");
        assert_eq!(d.blocks_free().unwrap(), free, "{kind}");
        c1541_agrees(kind, "wiped", &d, &data);

        // The side sectors' chain leads off the disk.
        let mut d = good.clone();
        d.block_mut(side[0].0, side[0].1).unwrap()[..2].copy_from_slice(&[99, 0]);
        if kind == "d82" {
            d.block_mut(side[0].0, side[0].1).unwrap()[0] = 200;
        }
        let off = if kind == "d82" { 200 } else { 99 };
        mend(
            kind,
            &mut d,
            &format!(
                "{AGAIN} (its side sectors can't all be read: link to {off}/0 is off the disk)"
            ),
        );
        assert!(rel(&d) == data, "{kind}");
        assert_eq!(d.blocks_free().unwrap(), free, "{kind}");
        c1541_agrees(kind, "link", &d, &data);

        // The directory forgot where they are.
        let mut d = good.clone();
        slot(&mut d)[21..23].fill(0);
        mend(kind, &mut d, &format!("{AGAIN} (it has no side sectors)"));
        assert!(rel(&d) == data, "{kind}");
        c1541_agrees(kind, "lost", &d, &data);

        // And the record length, which the side sectors still know.
        let mut d = good.clone();
        slot(&mut d)[23] = 0;
        mend(
            kind,
            &mut d,
            &format!("{AGAIN} (its record length is missing from the directory)"),
        );
        assert!(rel(&d) == data, "{kind}");

        // One pointer wrong.
        let mut d = good.clone();
        d.block_mut(side[0].0, side[0].1).unwrap()[40] ^= 1;
        mend(
            kind,
            &mut d,
            &format!("{AGAIN} (its side sectors don't list its data blocks)"),
        );
        assert!(rel(&d) == data, "{kind}");
        assert_eq!(d.blocks_free().unwrap(), free, "{kind}");

        // A side sector that doesn't say which it is.
        let mut d = good.clone();
        d.block_mut(last.0, last.1).unwrap()[2] = 5 - (side.len() as u8 - 1) % 6;
        if side.len() % 6 != 3 {
            mend(
                kind,
                &mut d,
                &format!(
                    "{AGAIN} (its side sector {}/{} doesn't say which it is)",
                    last.0, last.1
                ),
            );
            assert!(rel(&d) == data, "{kind}");
        }
    }
}

#[test]
fn a_broken_data_chain_is_linked_again_from_the_side_sectors() {
    for (kind, good, data) in disks() {
        let free = good.blocks_free().unwrap();
        let chain = data_chain(&good);
        let at = chain[chain.len() / 3];
        let lost = chain.len() - chain.len() / 3 - 1;

        // A link that leads off the disk.
        let mut d = good.clone();
        d.block_mut(at.0, at.1).unwrap()[..2].copy_from_slice(&[230, 1]);
        mend(
            kind,
            &mut d,
            &format!(
                "\"DATA\": link {lost} blocks back in from its side sectors, and write those \
                 again (link to 230/1 is off the disk)"
            ),
        );
        assert!(rel(&d) == data, "{kind}");
        assert_eq!(d.blocks_free().unwrap(), free, "{kind}");
        c1541_agrees(kind, "chain", &d, &data);

        // A wiped block, which looks like the end of the file: its records
        // are gone, the ones after it are not.
        let mut d = good.clone();
        d.block_mut(at.0, at.1).unwrap().fill(0);
        mend(
            kind,
            &mut d,
            &format!(
                "\"DATA\": link {lost} blocks back in from its side sectors, and write those \
                 again (its chain ends before the blocks its side sectors list)"
            ),
        );
        let mut want = data.clone();
        let k = chain.len() / 3 * 254;
        want[k..k + 254].fill(0);
        assert!(rel(&d) == want, "{kind}");
        c1541_agrees(kind, "hole", &d, &want);

        // A link into another file: the side sectors still say what's next.
        let mut d = good.clone();
        let e = d.find_entry("AFTER").unwrap().unwrap();
        d.block_mut(at.0, at.1).unwrap()[..2].copy_from_slice(&[e.first_track, e.first_sector]);
        mend(
            kind,
            &mut d,
            &format!(
                "\"DATA\": link {lost} blocks back in from its side sectors, and write those \
                 again (its chain runs into \"AFTER\")"
            ),
        );
        assert!(rel(&d) == data, "{kind}");
        c1541_agrees(kind, "stray", &d, &data);
    }
}

#[test]
fn with_chain_and_side_sectors_both_broken_whole_records_are_kept() {
    for (kind, good, data) in disks() {
        let chain = data_chain(&good);
        let keep = chain.len() / 2;
        let at = chain[keep - 1];
        let mut d = good.clone();
        d.block_mut(at.0, at.1).unwrap()[..2].copy_from_slice(&[230, 1]);
        for (t, s) in sides(&good) {
            d.block_mut(t, s).unwrap().fill(0);
        }
        let whole = keep * 254 / 100 * 100;
        let blocks = whole.div_ceil(254);
        let plan = d.repair_plan();
        let texts: Vec<String> = plan.choices.iter().map(|c| c.fix.to_string()).collect();
        assert_eq!(
            texts[0],
            format!(
                "\"DATA\": keep the first {blocks} blocks, to its last whole record, and write \
                 its side sectors again (link to 230/1 is off the disk)"
            ),
            "{kind}"
        );
        // What's past the break may be the rest of it: not freed unasked.
        let free_lost = plan
            .choices
            .iter()
            .find(|c| matches!(c.fix, Fix::FreeLost { .. }))
            .unwrap();
        assert!(!free_lost.apply, "{kind}");
        d.repair(&plan).unwrap();
        assert!(rel(&d) == data[..whole], "{kind}");
        let mut plan = d.repair_plan();
        assert_eq!(plan.choices.len(), 1, "{kind}: {plan:?}");
        plan.choices[0].apply = true;
        d.repair(&plan).unwrap();
        assert!(d.validate().unwrap().is_clean(), "{kind}");
        assert!(rel(&d) == data[..whole], "{kind}");
        c1541_agrees(kind, "cut", &d, &data[..whole]);
    }
}

#[test]
fn a_rel_file_nothing_can_be_made_of_is_only_removed() {
    let (_, good, _) = disks().remove(0);
    // No data at all.
    let mut d = good.clone();
    slot(&mut d)[3..5].copy_from_slice(&[60, 0]);
    let plan = d.repair_plan();
    assert_eq!(
        plan.choices[0].fix.to_string(),
        "\"DATA\": remove from the directory (link to 60/0 is off the disk)"
    );
    assert!(!plan.choices[0].apply);

    // The record length lost in the directory and the side sectors both.
    let mut d = good.clone();
    slot(&mut d)[23] = 0;
    for (t, s) in sides(&good) {
        d.block_mut(t, s).unwrap().fill(0);
    }
    let plan = d.repair_plan();
    assert_eq!(
        plan.choices[0].fix.to_string(),
        "\"DATA\": remove from the directory (its record length is lost, and with it where each \
         record starts)"
    );

    // No room for new side sectors on a full disk.
    let mut d = good.clone();
    slot(&mut d)[21..23].fill(0);
    while d.blocks_free().unwrap() > 0 {
        let n = usize::from(d.blocks_free().unwrap()).min(100) * 254;
        let name = format!("FILL{}", d.blocks_free().unwrap());
        d.write_file(&name, FileType::Seq, &vec![3; n]).unwrap();
    }
    let plan = d.repair_plan();
    let fix = plan
        .choices
        .iter()
        .find(|c| c.fix.to_string().contains("\"DATA\""))
        .unwrap();
    assert_eq!(
        fix.fix.to_string(),
        "\"DATA\": remove from the directory (it has no side sectors, and there's no room to \
         write new side sectors)"
    );
    assert!(!fix.apply);
}

/// A GEOS disk with a VLIR file of three records (one empty) and a
/// sequential GEOS file, built by hand.
fn geos_disk() -> (Disk, Vec<Vec<u8>>) {
    let mut d = Disk::format("GEOS", "G1");
    d.make_geos(false).unwrap();
    d.write_file("PLAIN", FileType::Prg, &[9; 1000]).unwrap();
    let recs: Vec<Vec<u8>> = vec![
        (0..1500u32).map(|i| i as u8).collect(),
        Vec::new(),
        (0..700u32).map(|i| (i * 3) as u8).collect(),
    ];
    let mut starts = Vec::new();
    let mut hide = Vec::new();
    for (i, r) in recs.iter().enumerate() {
        if r.is_empty() {
            starts.push((0, 0xFF));
            continue;
        }
        let name = format!("R{i}");
        d.write_file(&name, FileType::Usr, r).unwrap();
        let e = d.find_entry(&name).unwrap().unwrap();
        starts.push((e.first_track, e.first_sector));
        hide.push(name);
    }
    for name in ["INFO", "INFO2"] {
        d.write_file(name, FileType::Usr, &[0xAA; 254]).unwrap();
        hide.push(name.into());
    }
    d.write_file("MYVLIR", FileType::Usr, &[0; 254]).unwrap();
    d.write_file("MYSEQ", FileType::Usr, &[7; 2000]).unwrap();
    let e = d.find_entry("MYVLIR").unwrap().unwrap();
    let index = d.block_mut(e.first_track, e.first_sector).unwrap();
    index.fill(0);
    index[1] = 0xFF;
    for (i, &(t, s)) in starts.iter().enumerate() {
        index[2 + 2 * i..4 + 2 * i].copy_from_slice(&[t, s]);
    }
    let info: Vec<(u8, u8)> = ["INFO", "INFO2"]
        .iter()
        .map(|n| {
            let e = d.find_entry(n).unwrap().unwrap();
            (e.first_track, e.first_sector)
        })
        .collect();
    let dir = d.block_mut(18, 1).unwrap();
    for o in (0..8).map(|i| i * 32) {
        let name = String::from_utf8_lossy(&dir[o + 5..o + 21]).replace('\u{a0}', "");
        let name = name.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
        if hide.iter().any(|h| h == name) {
            dir[o + 2] = 0;
        } else if name == "MYVLIR" {
            dir[o + 21..o + 25].copy_from_slice(&[info[0].0, info[0].1, 1, 7]);
            dir[o + 30] = 12; // index, info and ten blocks of records
        } else if name == "MYSEQ" {
            dir[o + 21..o + 25].copy_from_slice(&[info[1].0, info[1].1, 0, 7]);
            dir[o + 30] = 9;
        }
    }
    let plan = d.repair_plan();
    assert!(plan.choices.is_empty(), "{plan:?}");
    assert!(d.validate().unwrap().is_clean());
    (d, recs)
}

/// The records of MYVLIR, by following its index.
fn vlir(d: &Disk) -> Vec<Vec<u8>> {
    let e = d.find_entry("MYVLIR").unwrap().unwrap();
    let index = d.block(e.first_track, e.first_sector).unwrap().to_vec();
    index[2..8]
        .chunks_exact(2)
        .map(|p| match p[0] {
            0 => Vec::new(),
            t => {
                let chain = d.file_block_chain(t, p[1]).unwrap();
                let mut out = Vec::new();
                for (t, s) in chain {
                    let b = d.block(t, s).unwrap();
                    let end = if b[0] == 0 {
                        usize::from(b[1]) + 1
                    } else {
                        256
                    };
                    out.extend_from_slice(&b[2..end]);
                }
                out
            }
        })
        .collect()
}

fn vlir_starts(d: &Disk) -> Vec<(u8, u8)> {
    let e = d.find_entry("MYVLIR").unwrap().unwrap();
    let index = d.block(e.first_track, e.first_sector).unwrap();
    index[2..8].chunks_exact(2).map(|p| (p[0], p[1])).collect()
}

#[test]
fn a_geos_file_keeps_the_records_that_can_be_read() {
    let (good, recs) = geos_disk();
    let free = good.blocks_free().unwrap();
    let starts = vlir_starts(&good);
    let first = good.file_block_chain(starts[0].0, starts[0].1).unwrap();
    assert_eq!(first.len(), 6);

    // One record's chain breaks after two blocks; another can't be read.
    let mut d = good.clone();
    d.block_mut(first[1].0, first[1].1).unwrap()[..2].copy_from_slice(&[77, 3]);
    let e = d.find_entry("MYVLIR").unwrap().unwrap();
    d.block_mut(e.first_track, e.first_sector).unwrap()[6..8].copy_from_slice(&[40, 0]);
    let plan = d.repair_plan();
    let texts: Vec<(String, bool)> = plan
        .choices
        .iter()
        .map(|c| (c.fix.to_string(), c.apply))
        .collect();
    assert_eq!(
        texts[0],
        (
            "\"MYVLIR\": end 1 record at its last readable block, and empty 1 record that \
             can't be read (link to 77/3 is off the disk)"
                .to_string(),
            true
        )
    );
    // The blocks they lost may be wanted back: not freed unasked.
    assert!(matches!(plan.choices[1].fix, Fix::FreeLost { .. }) && !plan.choices[1].apply);
    d.repair(&plan).unwrap();
    let got = vlir(&d);
    assert!(got[0] == recs[0][..508] && got[1].is_empty() && got[2].is_empty());
    let e = d.find_entry("MYVLIR").unwrap().unwrap();
    assert_eq!(e.blocks, 4, "index, info and two blocks");
    assert!(d.is_vlir(&e));
    let mut plan = d.repair_plan();
    assert_eq!(plan.choices.len(), 1, "{plan:?}");
    plan.choices[0].apply = true;
    d.repair(&plan).unwrap();
    assert!(d.repair_plan().choices.is_empty());
    assert!(d.validate().unwrap().is_clean());
    assert_eq!(d.blocks_free().unwrap(), free + 7);
    let plain = d.find_entry("PLAIN").unwrap().unwrap();
    assert_eq!(d.read_entry(&plain).unwrap(), vec![9; 1000]);

    // A sequential GEOS file ends where its chain breaks.
    let mut d = good.clone();
    let e = d.find_entry("MYSEQ").unwrap().unwrap();
    let chain = d.file_block_chain(e.first_track, e.first_sector).unwrap();
    d.block_mut(chain[2].0, chain[2].1).unwrap()[..2].copy_from_slice(&[77, 3]);
    let plan = d.repair_plan();
    assert_eq!(
        plan.choices[0].fix.to_string(),
        "\"MYSEQ\": keep the first 3 blocks (link to 77/3 is off the disk)"
    );
    d.repair(&plan).unwrap();
    let e = d.find_entry("MYSEQ").unwrap().unwrap();
    assert_eq!(d.read_entry(&e).unwrap(), vec![7; 762]);
    assert_eq!(e.blocks, 4, "three blocks and the info block");
    assert_eq!(vlir(&d), recs, "the other file is untouched");

    // An index that's off the disk leaves nothing to keep.
    let mut d = good.clone();
    let dir = d.block_mut(18, 1).unwrap();
    let o = (0..8)
        .map(|i| i * 32)
        .find(|&o| &dir[o + 5..o + 11] == b"MYVLIR")
        .unwrap();
    dir[o + 3] = 60;
    let plan = d.repair_plan();
    assert!(plan.choices[0]
        .fix
        .to_string()
        .starts_with("\"MYVLIR\": remove from the directory (VLIR index 60/"));
    assert!(!plan.choices[0].apply);
}

/// Random damage to REL and GEOS files and what describes them: nothing
/// panics, repairing reaches an end, ordinary files that were whole stay
/// so, nothing in use is left free, and what's left of a REL file reads
/// through its side sectors as it does along its chain.
#[test]
fn random_damage_to_rel_and_geos_files() {
    let mut seed = 0x07D1_5C07_u64;
    let mut rnd = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 16) as usize % n
    };
    let rel_disks = disks();
    let (geos, _) = geos_disk();
    for round in 0..800 {
        let mut d = match round % 4 {
            0 => rel_disks[0].1.clone(),
            1 => rel_disks[1].1.clone(),
            2 => rel_disks[2].1.clone(),
            _ => geos.clone(),
        };
        let dir = d.geometry().directory_track();
        // Every block a REL or GEOS file has, and the directory.
        let map = d.block_map();
        let mut theirs: Vec<(u8, u8)> = Vec::new();
        for (i, e) in map.files.iter().enumerate() {
            if e.file_type == FileType::Rel || d.is_geos_file(e) {
                theirs.extend(&map.chains[i]);
            }
        }
        for _ in 0..1 + rnd(5) {
            let (t, s, at) = match rnd(8) {
                0 => (dir, d.geometry().directory_first_sector(), rnd(256)),
                1 => {
                    let (t, s) = theirs[rnd(theirs.len())];
                    (t, s, rnd(256))
                }
                _ => {
                    let (t, s) = theirs[rnd(theirs.len())];
                    (t, s, rnd(4))
                }
            };
            let v = match rnd(3) {
                0 => rnd(256) as u8,
                1 => 0,
                _ => rnd(42) as u8,
            };
            d.block_mut(t, s).unwrap()[at] = v;
        }
        let map = d.block_map();
        let whole: Vec<_> = map
            .files
            .iter()
            .enumerate()
            .filter(|(i, e)| {
                e.closed
                    && matches!(e.file_type, FileType::Prg | FileType::Seq)
                    && !d.is_geos_file(e)
                    && !map.chains[*i].is_empty()
                    && d.read_entry(e).is_ok()
                    && map.chains[*i]
                        .iter()
                        .all(|&(t, s)| !map.get(t, s).unwrap().shared)
            })
            .map(|(_, e)| (e.name_raw, d.read_entry(e).unwrap()))
            .collect();
        let mut left = 10;
        loop {
            let plan = d.repair_plan();
            if !plan.choices.iter().any(|c| c.apply) {
                break;
            }
            d.repair(&plan).unwrap();
            left -= 1;
            assert!(left > 0, "round {round}: {plan:?}");
        }
        let after = d.directory().unwrap();
        for (name, bytes) in whole {
            assert!(
                after
                    .iter()
                    .any(|e| e.name_raw == name && d.read_entry(e).as_ref() == Ok(&bytes)),
                "round {round}: {name:?} changed"
            );
        }
        let map = d.block_map();
        for (t, row) in map.tracks.iter().enumerate() {
            for (s, b) in row.iter().enumerate() {
                assert!(
                    !(b.owner != sector64::Owner::None && b.bam == sector64::BamState::Free),
                    "round {round}: {}/{s} in use but free",
                    t + 1
                );
            }
        }
        // A REL file that repair has nothing more to say about is sound.
        let plan = d.repair_plan();
        for e in after.iter().filter(|e| e.file_type == FileType::Rel) {
            if plan
                .choices
                .iter()
                .any(|c| c.fix.to_string().contains(&format!("\"{}\"", e.name)))
            {
                continue;
            }
            let chain = d.file_block_chain(e.first_track, e.first_sector).unwrap();
            assert_eq!(d.rel_data_blocks(e).unwrap(), chain, "round {round}");
        }
    }
}

/// Two REL files with broken chains on a full disk, the blocks past each
/// break marked free (as a drive's VALIDATE leaves them): mending the first
/// mustn't write its new side sectors over blocks the second gets back.
#[test]
fn mending_one_rel_file_leaves_the_blocks_another_gets_back() {
    let mut d = Disk::format("REL", "R1");
    let one = records(1, 100, 120);
    let two = records(2, 100, 120);
    d.write_rel("ONE", 100, &one).unwrap();
    d.write_rel("TWO", 100, &two).unwrap();
    let room = d.blocks_free().unwrap() as usize * 254;
    d.write_file("FILL", FileType::Seq, &vec![3; room]).unwrap();
    assert_eq!(d.blocks_free().unwrap(), 0);
    // TWO, on the higher tracks, is listed and so mended first: the blocks
    // ONE gets back come before TWO's old side sector among the free ones.
    let dir = d.block_mut(18, 1).unwrap();
    let (a, b) = dir.split_at_mut(32);
    a[2..32].swap_with_slice(&mut b[2..32]);

    for name in ["ONE", "TWO"] {
        let e = d.find_entry(name).unwrap().unwrap();
        let chain = d.file_block_chain(e.first_track, e.first_sector).unwrap();
        let k = chain.len() / 3;
        d.block_mut(chain[k].0, chain[k].1).unwrap()[..2].copy_from_slice(&[230, 1]);
        // Free in the 1541's BAM: a count and three bitmap bytes a track.
        for &(t, s) in &chain[k + 1..] {
            let bam = d.block_mut(18, 0).unwrap();
            let at = 4 * usize::from(t);
            bam[at] += 1;
            bam[at + 1 + usize::from(s / 8)] |= 1 << (s % 8);
        }
    }

    let plan = d.repair_plan();
    let texts: Vec<String> = plan.choices.iter().map(|c| c.fix.to_string()).collect();
    assert!(
        texts.iter().filter(|t| t.contains("back in from")).count() == 2,
        "{texts:?}"
    );
    d.repair(&plan).unwrap();
    for (name, want) in [("ONE", &one), ("TWO", &two)] {
        let e = d.find_entry(name).unwrap().unwrap();
        assert!(
            &d.read_rel(&e).unwrap().records.concat() == want,
            "{name} reads differently"
        );
    }
    assert!(d.repair_plan().choices.is_empty());
}
