//! A directory as a C64 shows it after `LOAD"$",8` and `LIST` (VIEW-17):
//! the header line in reverse video, then each file's blocks, quoted name
//! and type, then the blocks free, all as PETSCII, character by character.
//!
//! [`c64_listing`] gives the lines with each character's reverse flag (for
//! drawing a picture of the screen); [`to_petscii`] gives the bytes a C64
//! would print them with, RVS ON (`$12`) and OFF (`$92`) included, as a
//! PETSCII file for a PETSCII editor or a SEQ on a disk.

use crate::disk::Disk;
use crate::error::Result;
use crate::geometry::Geometry;
use crate::petscii::PAD;

/// One line of the listing: PETSCII characters, and which are in reverse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenLine {
    pub chars: Vec<u8>,
    pub reverse: Vec<bool>,
}

impl ScreenLine {
    fn push(&mut self, bytes: &[u8], reverse: bool) {
        self.chars.extend_from_slice(bytes);
        self.reverse
            .extend(std::iter::repeat_n(reverse, bytes.len()));
    }
}

/// A name's bytes as the listing shows them: up to its first shifted
/// space (the padding).
fn shown_name(raw: &[u8]) -> &[u8] {
    let end = raw.iter().position(|&b| b == PAD).unwrap_or(raw.len());
    &raw[..end]
}

/// The disk's directory (its current one, on a CMD disk with a subdirectory
/// entered) as the C64 lists it.
pub fn c64_listing(disk: &Disk) -> Result<Vec<ScreenLine>> {
    let geom = disk.geometry();
    let (name_at, id_at) = match geom {
        Geometry::Cbm1541 { .. } | Geometry::Cbm1571 => (0x90, 0xA2),
        Geometry::Cbm1581 | Geometry::CmdNative { .. } => (0x04, 0x16),
        Geometry::Cbm8050 | Geometry::Cbm8250 => (0x06, 0x18),
    };
    let h = disk.block(disk.dir_track(), geom.header_sector())?;
    // The name (its padding shown as spaces), the ID, a space, the DOS type.
    let space = |b: u8| if b == PAD { b' ' } else { b };
    let mut head: Vec<u8> = vec![b'"'];
    head.extend(h[name_at..name_at + 16].iter().map(|&b| space(b)));
    head.push(b'"');
    head.push(b' ');
    head.extend(h[id_at..id_at + 2].iter().map(|&b| space(b)));
    head.push(b' ');
    head.extend(h[id_at + 3..id_at + 5].iter().map(|&b| space(b)));
    let mut first = ScreenLine {
        chars: Vec::new(),
        reverse: Vec::new(),
    };
    first.push(b"0 ", false);
    first.push(&head, true);
    let mut lines = vec![first];
    for e in disk.directory()? {
        let mut l = ScreenLine {
            chars: Vec::new(),
            reverse: Vec::new(),
        };
        let blocks = e.blocks.to_string();
        l.push(blocks.as_bytes(), false);
        // The name's quote starts in column 5, as the DOS pads it.
        l.push(
            &vec![b' '; 5usize.saturating_sub(blocks.len()).max(1)],
            false,
        );
        let mut quoted = vec![b'"'];
        quoted.extend_from_slice(shown_name(&e.name_raw));
        quoted.push(b'"');
        quoted.resize(18.max(quoted.len()), b' ');
        l.push(&quoted, false);
        let (splat, lock) = e.flags();
        let ty = e.file_type.mnemonic().to_ascii_uppercase();
        l.push(&[splat as u8], false);
        l.push(ty.as_bytes(), false);
        // The lock mark (or a space), then a space for each digit of the
        // block count: the DOS sends lines of one length.
        l.push(&[lock as u8], false);
        l.push(&vec![b' '; blocks.len()], false);
        lines.push(l);
    }
    let free = match disk.blocks_free() {
        Ok(n) => n,
        Err(crate::Error::UnsupportedGeometry) => 0,
        Err(e) => return Err(e),
    };
    let mut last = ScreenLine {
        chars: Vec::new(),
        reverse: Vec::new(),
    };
    // The DOS pads it with 13 spaces.
    last.push(
        format!("{free} BLOCKS FREE.             ").as_bytes(),
        false,
    );
    lines.push(last);
    Ok(lines)
}

/// The listing as the bytes a C64 prints it with: RVS ON (`$12`) before
/// reversed characters and OFF (`$92`) after them within a line (RETURN
/// ends reverse by itself), and RETURN (`$0D`) after each line. The line
/// text is what the drive sends for `LOAD"$",8`, after the block count
/// and a space, as `LIST` prints it.
pub fn to_petscii(lines: &[ScreenLine]) -> Vec<u8> {
    let mut out = Vec::new();
    for l in lines {
        let mut rev = false;
        for (&c, &r) in l.chars.iter().zip(&l.reverse) {
            if r != rev {
                out.push(if r { 0x12 } else { 0x92 });
                rev = r;
            }
            out.push(c);
        }
        out.push(0x0D);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FileType;

    fn text(l: &ScreenLine) -> String {
        l.chars.iter().map(|&b| b as char).collect()
    }

    #[test]
    fn it_lists_as_the_c64_does() {
        let mut d = Disk::format("TEST DISK", "01");
        d.write_file("PROGRAM", FileType::Prg, &[1; 600]).unwrap();
        d.write_file("NOTES", FileType::Seq, &[2; 3000]).unwrap();
        d.set_locked(1, true).unwrap();
        let lines = c64_listing(&d).unwrap();
        let shown: Vec<String> = lines.iter().map(text).collect();
        assert_eq!(
            shown,
            [
                "0 \"TEST DISK       \" 01 2A",
                "3    \"PROGRAM\"          PRG  ",
                "12   \"NOTES\"            SEQ<  ",
                "649 BLOCKS FREE.             ",
            ]
        );
        // The header's quoted part is reversed; nothing else is.
        assert_eq!(lines[0].reverse.iter().filter(|&&r| r).count(), 24);
        assert!(!lines[0].reverse[1] && lines[0].reverse[2]);
        assert!(lines[1..].iter().all(|l| l.reverse.iter().all(|&r| !r)));

        let bytes = to_petscii(&lines);
        assert!(bytes.starts_with(b"0 \x12\"TEST DISK       \" 01 2A\r3    \"PROGRAM\""));
        assert!(bytes.ends_with(b"649 BLOCKS FREE.             \r"));
    }

    #[test]
    fn graphics_names_and_open_files_show_as_they_are() {
        let mut d = Disk::format_d81("ART", "AR");
        d.write_file("X", FileType::Prg, &[1]).unwrap();
        d.set_name_raw(
            0,
            b"\x60\x61AB\xa0\xa0\xa0\xa0\xa0\xa0\xa0\xa0\xa0\xa0\xa0\xa0",
        )
        .unwrap();
        // Not closed.
        let ((t, s, i), _) = d.entry_slots().unwrap()[0];
        let o = i * 32 + 2;
        let b = d.block_mut(t, s).unwrap();
        b[o] &= 0x7F;
        let lines = c64_listing(&d).unwrap();
        let mut want = b"1    \"\x60\x61AB\"".to_vec();
        want.extend([b' '; 12]);
        want.extend(b"*PRG  ");
        assert_eq!(lines[1].chars, want);
        assert!(text(&lines[2]).trim_end().ends_with("BLOCKS FREE."));
    }
}
