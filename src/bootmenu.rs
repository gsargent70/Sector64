//! Boot menus: a small BASIC V2 program, put first on a disk, that lists
//! the disk's programs and loads the one picked.
//!
//! The menu numbers the programs (two columns when there are more than 20,
//! up to 40), asks for a number, then loads it the way a person would: it
//! clears the screen, prints `LOAD"NAME",8,1` at the top and `RUN` (or, for
//! a program that doesn't load where BASIC does, `SYS` to its load
//! address) five lines down, and puts HOME and two RETURNs in the keyboard
//! buffer before it ends. The LOAD's own messages (a blank line,
//! SEARCHING FOR, LOADING and READY., as a C64 in VICE prints them) fill
//! the lines between, so the second RETURN lands on the RUN. It loads from the drive it was
//! loaded from (`PEEK(186)`), so it works from drive 9 too.

use crate::basic::Dialect;
use crate::directory::FileType;
use crate::disk::Disk;
use crate::error::{Error, Result};
use crate::tokenize::tokenize;

/// The most programs a menu lists (two columns of 20).
pub const MENU_MAX: usize = 40;

/// Where C64 BASIC programs load.
const BASIC_START: u16 = 0x0801;

/// A name as BASIC text in quotes: plain characters as they are, anything
/// else (graphics, and the quote mark, which would end the string) as a
/// `{$xx}` byte code; a quote becomes `?`, LOAD's one-character wildcard.
fn quoted_name(raw: &[u8]) -> String {
    raw.iter()
        .take_while(|&&b| b != crate::petscii::PAD)
        .map(|&b| match b {
            b'"' => "?".to_string(),
            0x20..=0x5F => char::from(b).to_string(),
            _ => format!("{{${b:02X}}}"),
        })
        .collect()
}

/// The menu as BASIC V2 text, for `title` and the programs `(name bytes,
/// load address)` in order (at most [`MENU_MAX`]).
pub fn menu_text(title: &[u8], programs: &[([u8; 16], u16)]) -> String {
    let n = programs.len().min(MENU_MAX);
    let mut lines = vec![
        "10 D=PEEK(186):IF D<8 THEN D=8".to_string(),
        format!("20 N={n}:DIM N$(N),A(N):FOR I=1 TO N:READ N$(I),A(I):NEXT"),
        format!("30 PRINT\"{{CLR}}\";\"{}\":PRINT", quoted_name(title)),
        "40 R=N:IF N>20 THEN R=20".into(),
        "50 FOR I=1 TO R:PRINT RIGHT$(STR$(I),2)\" \"N$(I);".to_string()
            + ":IF I+20<=N THEN PRINT TAB(20)RIGHT$(STR$(I+20),2)\" \"N$(I+20);",
        "60 PRINT:NEXT".into(),
        "70 PRINT:INPUT\"WHICH\";K".into(),
        "80 IF K<1 OR K>N THEN 70".into(),
        "90 PRINT\"{CLR}LOAD\"CHR$(34)N$(K)CHR$(34)\",\"MID$(STR$(D),2)\",1\":PRINT:PRINT:PRINT:PRINT"
            .into(),
        "100 IF A(K)=2049 THEN PRINT\"RUN\":GOTO 120".into(),
        "110 PRINT\"SYS\"A(K)".into(),
        "120 POKE 631,19:POKE 632,13:POKE 633,13:POKE 198,3:END".into(),
    ];
    for (i, (name, load)) in programs[..n].iter().enumerate() {
        lines.push(format!(
            "{} DATA \"{}\",{load}",
            1000 + i,
            quoted_name(name)
        ));
    }
    lines.join("\n") + "\n"
}

impl Disk {
    /// Add a boot menu called `name`, first in the directory (so
    /// `LOAD"*",8,1` and autostart pick it), listing every PRG on the disk
    /// in directory order, up to [`MENU_MAX`]. Returns how many it lists.
    pub fn add_boot_menu(&mut self, name: &str) -> Result<usize> {
        if self.find_entry(name)?.is_some() {
            return Err(Error::FileExists);
        }
        let mut programs = Vec::new();
        for e in self.directory()? {
            if e.file_type != FileType::Prg || self.is_placeholder(&e) {
                continue;
            }
            let Ok(data) = self.read_entry(&e) else {
                continue;
            };
            if data.len() < 3 {
                continue;
            }
            programs.push((e.name_raw, u16::from_le_bytes([data[0], data[1]])));
        }
        if programs.is_empty() {
            return Err(Error::FileNotFound);
        }
        let title: Vec<u8> = {
            let h = self.header()?;
            crate::petscii::encode_field(&h.name, 16)
        };
        let text = menu_text(&title, &programs);
        let prg = tokenize(&text, Dialect::V2, Some(BASIC_START))
            .map_err(|_| Error::InvalidContainer)?
            .prg;
        self.atomic(|d| {
            d.write_file(name, FileType::Prg, &prg)?;
            let last = d.directory()?.len() - 1;
            d.move_entry(last, 0)
        })?;
        Ok(programs.len().min(MENU_MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk() -> Disk {
        let mut d = Disk::format("MY GAMES", "G1");
        d.write_file("GAME ONE", FileType::Prg, &[0x01, 0x08, 0, 0])
            .unwrap();
        d.write_file("NOTES", FileType::Seq, b"text").unwrap();
        d.write_file("ML TOOL", FileType::Prg, &[0x00, 0xC0, 0x60])
            .unwrap();
        d.add_separator(crate::SEPARATOR, Some(0)).unwrap();
        d
    }

    #[test]
    fn the_menu_lists_programs_and_goes_first() {
        let mut d = disk();
        assert_eq!(d.add_boot_menu("MENU").unwrap(), 2);
        let dir = d.directory().unwrap();
        assert_eq!(dir[0].name, "MENU");
        let prg = d.read_entry(&dir[0]).unwrap();
        assert_eq!(&prg[..2], &[0x01, 0x08]);
        let listing = crate::basic::detokenize(&prg)
            .expect("a BASIC program")
            .text;
        assert!(listing.contains("1000 DATA \"GAME ONE\",2049"), "{listing}");
        assert!(listing.contains("1001 DATA \"ML TOOL\",49152"), "{listing}");
        assert!(listing.contains("N=2:"), "{listing}");
        assert!(!listing.contains("NOTES"), "only programs");
        assert!(listing.contains("\"MY GAMES\""), "the title: {listing}");
        assert!(d.validate().unwrap().is_clean());
        assert_eq!(d.add_boot_menu("MENU"), Err(Error::FileExists));
    }

    #[test]
    fn names_go_in_quoted_safely_and_long_lists_stop_at_40() {
        let mut raw = [crate::petscii::PAD; 16];
        raw[..5].copy_from_slice(&[b'A', b'"', b'B', 0x61, b'C']);
        assert_eq!(quoted_name(&raw), "A?B{$61}C");
        let many: Vec<([u8; 16], u16)> = (0..45).map(|_| (raw, 2049)).collect();
        let text = menu_text(b"T", &many);
        assert!(text.contains("N=40:"));
        assert_eq!(text.matches(" DATA ").count(), 40);
        assert!(tokenize(&text, Dialect::V2, Some(BASIC_START)).is_ok());
    }

    #[test]
    fn a_disk_with_no_programs_gets_no_menu() {
        let mut d = Disk::format("EMPTY", "E1");
        d.write_file("TEXT", FileType::Seq, b"x").unwrap();
        assert_eq!(d.add_boot_menu("MENU"), Err(Error::FileNotFound));
    }
}
