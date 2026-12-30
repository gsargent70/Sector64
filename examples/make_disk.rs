//! Make a D64 of some files, each a PRG named after its file:
//!
//! ```text
//! cargo run --example make_disk -- new.d64 "MY DISK" game.prg music.prg
//! ```

use sector64::{build::cbm_name, Disk, FileType};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let usage = "usage: make_disk <new.d64> <disk name> <file>...";
    let (out, name) = (args.next().ok_or(usage)?, args.next().ok_or(usage)?);
    let mut disk = Disk::format(&name, "01");
    for path in args {
        let file = std::path::Path::new(&path);
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        disk.write_file(&cbm_name(&stem), FileType::Prg, &std::fs::read(file)?)?;
    }
    let report = disk.validate()?;
    assert!(report.is_clean());
    std::fs::write(&out, disk.as_bytes())?;
    println!("wrote {out}: {} blocks free", disk.blocks_free()?);
    Ok(())
}
