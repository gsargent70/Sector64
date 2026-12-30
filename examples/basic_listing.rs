//! List the BASIC programs on a disk, as LIST would show them:
//!
//! ```text
//! cargo run --example basic_listing games.d64
//! ```

use sector64::{detokenize_basic, Disk};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: basic_listing <disk>")?;
    let disk = Disk::load(std::fs::read(path)?)?;
    for entry in disk.directory()? {
        let Ok(prg) = disk.read_entry(&entry) else {
            continue;
        };
        if let Some(listing) = detokenize_basic(&prg) {
            println!("--- {} ({})", entry.name, listing.dialect.name());
            println!("{}", listing.text);
        }
    }
    Ok(())
}
