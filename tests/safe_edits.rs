//! Edits that fail leave the disk as it was, and ones that work touch only
//! what they should (the whole-code review of 2026-12-31): 1581 partitions,
//! damaged REL files, wrong free counts, and CMD subdirectories that move.

use sector64::{Disk, Error, FileType};

/// A D81 with a file, and a 1581 partition of 120 blocks whose first block
/// happens to read as a link to that file.
fn with_partition() -> Disk {
    let mut d = Disk::format_d81("PARTS", "P1");
    d.write_file("VICTIM", FileType::Prg, &[7; 254 * 28])
        .unwrap();
    let v = d.find_entry("VICTIM").unwrap().unwrap();
    d.write_file("PART", FileType::Prg, &[1, 8, 0]).unwrap();
    for t in 50..53 {
        for s in 0..40 {
            d.set_allocated(t, s, true).unwrap();
        }
    }
    d.block_mut(50, 0).unwrap()[..2].copy_from_slice(&[v.first_track, v.first_sector]);
    let slot = &mut d.block_mut(40, 3).unwrap()[32..64];
    (slot[2], slot[3], slot[4]) = (0x85, 50, 0);
    slot[30..32].copy_from_slice(&120u16.to_le_bytes());
    d
}

#[test]
fn a_1581_partition_isnt_read_deleted_changed_or_copied_as_a_file() {
    let mut d = with_partition();
    let before = d.as_bytes().to_vec();
    let e = d.find_entry("PART").unwrap().unwrap();
    assert!(d.is_1581_partition(&e));
    assert!(matches!(d.scratch("PART"), Err(Error::CannotEdit(_))));
    assert!(matches!(d.scratch_entry(1), Err(Error::CannotEdit(_))));
    assert!(matches!(d.read_entry(&e), Err(Error::CannotCopy(_))));
    assert!(matches!(d.read_whole(&e), Err(Error::CannotCopy(_))));
    assert!(d.archive_member(&e).is_err());
    assert!(matches!(
        d.rewrite_entry(1, &[0; 10]),
        Err(Error::CannotEdit(_))
    ));
    assert!(matches!(
        d.set_type(1, FileType::Prg),
        Err(Error::CannotEdit(_))
    ));
    assert!(d.as_bytes() == before, "nothing changed");

    for mut to in [Disk::format_d81("TO", "T1"), Disk::format("TO", "T1")] {
        let blank = to.as_bytes().to_vec();
        assert!(matches!(
            to.copy_file_from(&d, &e),
            Err(Error::CannotCopy(_))
        ));
        assert!(to.as_bytes() == blank);
    }
    // A conversion brings the file and names the partition as left behind.
    let c = sector64::convert::convert_disk(&d, sector64::convert::Target::D81).unwrap();
    assert_eq!(c.copied, ["VICTIM"]);
    assert_eq!(c.skipped.len(), 1);
    assert!(c.skipped[0].1.contains("partition"), "{:?}", c.skipped);
    // Its blocks are its area, so the disk is sound.
    assert!(d.validate().unwrap().is_clean());
}

#[test]
fn deleting_a_rel_file_with_broken_side_sectors_changes_nothing() {
    let mut d = Disk::format("REL", "R1");
    d.write_rel("DATA", 100, &[5; 5000]).unwrap();
    let e = d.find_entry("DATA").unwrap().unwrap();
    d.block_mut(e.side_track, e.side_sector).unwrap()[..2].copy_from_slice(&[99, 0]);
    let before = d.as_bytes().to_vec();
    assert!(d.scratch("DATA").is_err());
    assert!(d.as_bytes() == before);
}

#[test]
fn a_write_that_runs_out_of_room_changes_nothing() {
    // The free counts promise room the bitmap doesn't have.
    let mut d = Disk::format("LIAR", "L1");
    d.write_file("FULL", FileType::Prg, &vec![1; 254 * 662])
        .unwrap();
    d.block_mut(18, 0).unwrap()[4] = 21;
    let before = d.as_bytes().to_vec();
    assert_eq!(
        d.write_file("A", FileType::Prg, &[2; 254 * 5]),
        Err(Error::DiskFull)
    );
    assert!(d.as_bytes() == before, "write_file");
    assert_eq!(d.write_rel("R", 50, &[3; 1000]), Err(Error::DiskFull));
    assert!(d.as_bytes() == before, "write_rel");
    let mut src = Disk::format("SRC", "S1");
    src.write_file("B", FileType::Prg, &[4; 254 * 5]).unwrap();
    let e = src.find_entry("B").unwrap().unwrap();
    assert_eq!(d.copy_file_from(&src, &e), Err(Error::DiskFull));
    assert!(d.as_bytes() == before, "copy_file_from");
}
