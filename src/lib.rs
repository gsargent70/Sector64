//! A small, clean-room reader for Commodore 1541 **D64** disk images.
//!
//! Written from the publicly documented 1541 format — not derived from any
//! existing tool's code. The design goal beyond "it reads a disk" is that
//! **no attacker-controlled byte can drive an out-of-bounds access**: every
//! track/sector is validated in [`geometry`], every block read checks start
//! *and* length in [`Disk::block`], and the directory walk in
//! [`Disk::directory`] rejects cycles and over-long chains.
//!
//! ```no_run
//! use sector64::Disk;
//! let disk = Disk::load(std::fs::read("disk.d64")?)?;
//! let header = disk.header()?;
//! println!("0 \"{}\" {}", header.name, header.id);
//! for e in disk.directory()? {
//!     println!("{:<4} \"{}\" {}", e.blocks, e.name, e.file_type.mnemonic());
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
#![forbid(unsafe_code)]

mod alloc;
pub mod anyfile;
pub mod arc;
pub mod basic;
pub mod bootmenu;
pub mod build;
pub mod cartridge;
pub mod catalog;
pub mod cmddir;
pub mod blockmap;
pub mod compare;
pub mod bam;
pub mod container;
pub mod convert;
pub mod device;
pub mod crt;
pub mod cvt;
pub mod dat;
pub mod directory;
pub mod diredit;
pub mod dirlisting;
pub mod disasm;
pub mod asm;
pub mod names;
pub mod easyflash;
pub mod error;
pub mod g64;
pub mod nib;
pub mod geometry;
pub mod gfx;
pub mod health;
pub mod inflate;
pub mod lha;
pub mod listing;
pub mod lzhuf;
pub mod tap;
pub mod tapdecode;
pub mod tapwrite;
pub mod tokenize;
pub mod undelete;
pub mod vlir;
pub mod wr3;
pub mod zip;
pub mod partition;
pub mod petscii;
pub mod picture;
pub mod relay;
pub mod relwrite;
pub mod renumber;
pub mod repair;
pub mod rewrite;
pub mod screendump;
pub mod search;
pub mod sid;
pub mod disk;

pub use arc::{parse_arc, parse_sda, ArcEntry, ArcMethod};
pub use basic::{
    detokenize as detokenize_basic, detokenize_as as detokenize_basic_as, sys_address,
    BasicListing, Dialect as BasicDialect,
};
pub use blockmap::{BamState, BlockMap, BlockStatus, MapBlock, Owner};
pub use cvt::{geos_type_name, parse_cvt, CvtInfo, GeosStructure};
pub use bam::{Bam, DosFormat};
pub use container::{
    p00_record_length, parse_lbr, parse_lnx, parse_p00, parse_t64, parse_zipcode, write_lbr,
    write_lnx, write_p00,
    write_t64, write_zipcode, ImportFile,
};
pub use directory::{Entry, FileType};
pub use g64::to_d64 as g64_to_d64;
pub use gfx::{GfxKind, GfxSheet};
pub use picture::{PicFormat, Picture};
pub use lha::{parse_lha, LhaEntry};
pub use tap::{parse_tap, TapImage};
pub use wr3::{decompress_wr3, parse_wr3, Wr3Entry, Wr3File};
pub use disk::{Disk, Header, RelFile, ValidationReport};
pub use diredit::{is_separator, SEPARATOR};
pub use error::{Error, Result};
