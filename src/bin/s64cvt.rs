//! `s64cvt` — describe or extract a GEOS **CVT** (ConVerT) container.
//!
//! Usage:
//!   `s64cvt <file.cvt>`            describe the GEOS file
//!   `s64cvt <file.cvt> <outdir>`   also write each record to <name>.rNN
//!
//! Prints the GEOS file's name, types, structure and (for VLIR) its record
//! index; with an output directory, writes the INFO block and each record's
//! data as separate files.

#[macro_use]
mod common;

use std::path::PathBuf;
use std::process::ExitCode;

use sector64::{geos_type_name, parse_cvt, GeosStructure};

const ABOUT: &str = "describe or extract a GEOS CVT file";
const USAGE: &str = "usage: s64cvt <file.cvt> [outdir]";

fn main() -> ExitCode {
    common::help_and_version("s64cvt", ABOUT, USAGE);
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let out_dir = args.next();
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("s64cvt: cannot read {path}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let info = match parse_cvt(&bytes) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("s64cvt: {e}");
            return ExitCode::FAILURE;
        }
    };

    outln!("name:      \"{}\"", info.name);
    outln!("CBM type:  {}", info.cbm_type.mnemonic());
    outln!(
        "GEOS type: {} ({})",
        info.geos_file_type,
        geos_type_name(info.geos_file_type)
    );
    outln!(
        "structure: {}",
        match info.structure {
            GeosStructure::Sequential => "sequential",
            GeosStructure::Vlir => "VLIR",
        }
    );
    outln!("signature: \"{}\"", info.signature);
    if info.structure == GeosStructure::Vlir {
        let present = info.records.iter().filter(|&&(c, s)| !(c == 0 && s == 0xFF)).count();
        outln!("records:   {} slots, {present} present", info.records.len());
        for (i, &(c, s)) in info.records.iter().enumerate() {
            if !(c == 0 && s == 0xFF) {
                outln!("  [{i:3}] {c} sector(s), last {s} bytes");
            }
        }
    }
    outln!("data:      {} bytes", info.data.len());

    if let Some(dir) = out_dir {
        let base: String = info
            .name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || " .-_".contains(c) { c } else { '_' })
            .collect();
        let base = base.trim();
        let base = if base.is_empty() { "geos" } else { base };
        let dir = PathBuf::from(&dir);
        // Create the output directory if needed, as s64wr3 does.
        if let Err(e) = std::fs::create_dir_all(&dir) {
            eprintln!("s64cvt: cannot create {}: {e}", dir.display());
            return ExitCode::FAILURE;
        }
        let info_path = dir.join(format!("{base}.info"));
        if let Err(e) = std::fs::write(&info_path, &info.info_block) {
            eprintln!("s64cvt: write {}: {e}", info_path.display());
            return ExitCode::FAILURE;
        }
        let mut written = 1;
        for (i, rec) in info.record_data.iter().enumerate() {
            if rec.is_empty() {
                continue; // non-existent record slot
            }
            let rp = dir.join(format!("{base}.r{i:02}"));
            if let Err(e) = std::fs::write(&rp, rec) {
                eprintln!("s64cvt: write {}: {e}", rp.display());
                return ExitCode::FAILURE;
            }
            written += 1;
        }
        outln!("wrote {written} file(s) to {}", dir.display());
    }
    ExitCode::SUCCESS
}
