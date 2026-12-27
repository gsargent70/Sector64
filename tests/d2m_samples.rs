//! CMD D2M (DNP native partition) BAM checks against a real sample.
//!
//! The native-partition BAM gives blocks-free and feeds validation. c1541
//! reports 5610 blocks free for this disk, which our decode must match. The
//! sample is not committed; point `SECTOR64_SAMPLES` at a directory holding it
//! (or use `~/Downloads/Sector64 Test Files`). Skips when absent.

use std::path::PathBuf;

use sector64::Disk;

fn samples_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("SECTOR64_SAMPLES") {
        let p = PathBuf::from(p);
        return p.is_dir().then_some(p);
    }
    let home = std::env::var("HOME").ok()?;
    let p = PathBuf::from(home).join("Downloads/Sector64 Test Files");
    p.is_dir().then_some(p)
}

#[test]
fn dnp_bam_blocks_free_matches_c1541() {
    let Some(dir) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    let Ok(bytes) = std::fs::read(dir.join("cbm-prog_fd-copy-test-disk.d2m")) else {
        eprintln!("skipping: fd-copy-test-disk.d2m not present");
        return;
    };
    let disk = Disk::load(bytes).expect("load d2m");

    // c1541 reports 5610 free for this native partition.
    assert_eq!(disk.blocks_free().unwrap(), 5610, "blocks free");

    // Validation runs, agrees on the free count, and finds the BAM consistent
    // with every file. (An earlier LSB-first reading of the DNP bitmap made
    // 4/16 and 4/17 look used-but-free; c1541 allocates around them.)
    let report = disk.validate().expect("validate");
    assert_eq!(report.blocks_free, 5610);
    assert!(report.is_clean(), "{report:?}");
    eprintln!(
        "ok: d2m DNP BAM — {} free, {} used, {} used-but-free",
        report.blocks_free,
        report.blocks_used,
        report.used_but_free.len()
    );
}

/// The disk map on both sample D2Ms: the 1581 one is a GEOS disk (VLIR files
/// and info blocks), the DNP one has a file whose first block is zeroed.
#[test]
fn d2m_block_maps() {
    let Some(dir) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    if let Ok(bytes) = std::fs::read(dir.join("cbm-prog_lharc-c-source-port.d2m")) {
        let disk = Disk::load(bytes).expect("load");
        let map = disk.block_map();
        assert!(map.problems.is_empty(), "{:?}", map.problems);
        assert_eq!(map.counts().4, 0, "no conflicts");
        // Every file, GEOS VLIR ones included, owns exactly its block count.
        for (i, e) in map.files.iter().enumerate() {
            assert_eq!(map.blocks_of(i).len(), e.blocks as usize, "{}", e.name);
        }
    }
    if let Ok(bytes) = std::fs::read(dir.join("cbm-prog_fd-copy-test-disk.d2m")) {
        let disk = Disk::load(bytes).expect("load");
        let map = disk.block_map();
        let (_, _, system, orphan, conflict) = map.counts();
        assert_eq!(system, 35, "track 1 blocks 0-34");
        assert_eq!(conflict, 0);
        // "128 BASIC ODER" lists 130 blocks from 1/64, but that block is
        // zeroed (end of chain), so the other 129 are allocated and unowned.
        assert_eq!(map.blocks_of(0), vec![(1, 64)]);
        assert_eq!(orphan, 129);
    }
}

/// The second sample holds two 1581 partitions (FMT-25). Each, written out
/// on its own, is a D81 that `c1541` lists with the same names and block
/// counts and extracts with the same bytes. Skipped without the sample or
/// `c1541`.
#[test]
fn each_partition_of_a_real_d2m_is_a_disk_c1541_reads() {
    let Some(dir) = samples_dir() else {
        eprintln!("skipping: no samples directory");
        return;
    };
    let Ok(bytes) = std::fs::read(dir.join("cbm-prog_lharc-c-source-port.d2m")) else {
        eprintln!("skipping: lharc-c-source-port.d2m not present");
        return;
    };
    let table = sector64::partition::table(&bytes).expect("a partition table");
    assert_eq!(table.kind, sector64::partition::ContainerKind::D2m);
    let listed: Vec<(u8, String, String, u32)> = table
        .partitions
        .iter()
        .map(|p| (p.number, p.kind.name(), p.name.clone(), p.blocks))
        .collect();
    assert_eq!(
        listed,
        [
            (1, "1581".to_string(), "GASS CPORT".to_string(), 3200),
            (2, "1581".to_string(), "GASS RAW/REU".to_string(), 3200),
        ]
    );
    let have_c1541 = std::process::Command::new("c1541")
        .arg("-help")
        .output()
        .is_ok();
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("d2m_partitions");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let mut seen = Vec::new();
    let mut extracted = 0;
    for p in &table.partitions {
        let disk = Disk::load_partition(bytes.clone(), p.number).unwrap();
        assert_eq!(disk.partition(), Some(p.number));
        let files = disk.directory().unwrap();
        assert!(!files.is_empty(), "partition {}", p.number);
        assert!(
            disk.block_map().problems.is_empty(),
            "partition {}",
            p.number
        );
        seen.push(files.iter().map(|e| e.name.clone()).collect::<Vec<_>>());
        if !have_c1541 {
            eprintln!("c1541 not found; skipping the comparison");
            continue;
        }
        let d81 = out.join(format!("p{}.d81", p.number));
        std::fs::write(&d81, disk.image_bytes()).unwrap();
        let list = std::process::Command::new("c1541")
            .arg(&d81)
            .arg("-list")
            .output()
            .unwrap();
        let list = String::from_utf8_lossy(&list.stdout).to_lowercase();
        for e in &files {
            let line = format!("{:<5}\"{}\"", e.blocks, e.name.to_lowercase());
            assert!(
                list.contains(&line),
                "partition {}: {line:?} not in\n{list}",
                p.number
            );
        }
        let free = format!("{} blocks free", disk.blocks_free().unwrap());
        assert!(
            list.contains(&free),
            "partition {}: {free}\n{list}",
            p.number
        );
        // The first plain file, extracted by both.
        let plain = files.iter().find(|e| {
            !disk.is_geos_file(e)
                && matches!(
                    e.file_type,
                    sector64::FileType::Prg | sector64::FileType::Seq
                )
                && e.name
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '.')
        });
        // (GEOS files, and names c1541 can't be given, are left out.)
        if let Some(e) = plain {
            extracted += 1;
            let theirs = out.join("theirs.bin");
            let kind = if e.file_type == sector64::FileType::Seq {
                ",s"
            } else {
                ""
            };
            let o = std::process::Command::new("c1541")
                .arg(&d81)
                .arg("-read")
                .arg(format!("{}{kind}", e.name.to_lowercase()))
                .arg(&theirs)
                .output()
                .unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            assert!(
                std::fs::read(&theirs).unwrap() == disk.read_entry(e).unwrap(),
                "partition {}: {} differs",
                p.number,
                e.name
            );
        }
    }
    assert_ne!(seen[0], seen[1], "two different disks");
    assert!(extracted > 0 || !have_c1541, "no file was compared");
}
