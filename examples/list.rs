//! List what's in a disk image or an archive:
//!
//! ```text
//! cargo run --example list games.d64
//! ```

use sector64::listing::{disk_files, is_disk_image, read_archive};
use sector64::Disk;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: list <file>")?;
    let bytes = std::fs::read(&path)?;
    let files = if is_disk_image(&path) {
        let disk = Disk::load(bytes)?;
        println!("{}: {} blocks free", disk.header()?.name, disk.blocks_free()?);
        disk_files(&disk)?
    } else {
        let ext = path.rsplit('.').next().unwrap_or_default().to_lowercase();
        let archive = read_archive(&ext, &bytes).ok_or("not a kind of file it reads")??;
        println!("{}", archive.label);
        archive.files
    };
    for f in files {
        match f.data {
            Ok(data) => println!("{:>7}  {:<3}  {}", data.len(), f.kind, f.name),
            Err(why) => println!("      -  {:<3}  {}: {why}", f.kind, f.name),
        }
    }
    Ok(())
}
