//! A PRG as assembler source that builds back to the same bytes, for 64tass
//! or ACME.
//!
//! The code is disassembled from where it starts ([`crate::disasm::code_start`]:
//! after a BASIC line's `SYS`, or the load address), with labels for the
//! addresses it uses inside itself and the usual names for KERNAL routines
//! and I/O registers. Anything before that (the BASIC line) is written as
//! bytes. So is anything both assemblers can't be trusted to write back the
//! same way:
//!
//! - an undocumented opcode (each names them differently, or not at all);
//! - an absolute operand below $0100, which both would shorten to zero page;
//! - a branch that only reaches its target by wrapping past $FFFF;
//! - a last instruction cut off by the end of the file.
//!
//! Each such line keeps the instruction as a comment.

use crate::disasm::{code_start, disassemble, label, name_in, with_labels, Line, Mode};

/// Which assembler the source is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assembler {
    /// 64tass (Turbo Assembler's syntax).
    Tass,
    /// ACME.
    Acme,
}

impl Assembler {
    pub const ALL: [Assembler; 2] = [Assembler::Tass, Assembler::Acme];

    /// Its name, as people write it.
    pub fn name(self) -> &'static str {
        match self {
            Assembler::Tass => "64tass",
            Assembler::Acme => "ACME",
        }
    }

    /// How a command line names it: `64tass` or `acme`.
    pub fn parse(s: &str) -> Option<Assembler> {
        Assembler::ALL
            .into_iter()
            .find(|a| a.name().eq_ignore_ascii_case(s))
    }

    /// The command that builds the source back into a PRG.
    pub fn command(self, source: &str, prg: &str) -> String {
        match self {
            Assembler::Tass => format!("64tass -o {prg} {source}"),
            Assembler::Acme => format!("acme -f cbm -o {prg} {source}"),
        }
    }

    fn bytes(self) -> &'static str {
        match self {
            Assembler::Tass => ".byte",
            Assembler::Acme => "!byte",
        }
    }
}

/// Bytes on one `.byte` line.
const PER_LINE: usize = 16;
/// Where instructions start on a line, after the label.
const INDENT: usize = 16;

/// `prg` (load address first) as source for `asm`, headed by a comment
/// naming `name`. `Err` says why it can't be: too short, or running past
/// $FFFF.
pub fn source(prg: &[u8], name: &str, asm: Assembler) -> Result<String, String> {
    let Some(start) = code_start(prg) else {
        return Err("it's too short to have a load address".into());
    };
    let body = &prg[2..];
    if body.is_empty() {
        return Err("it holds nothing after its load address".into());
    }
    let end = usize::from(start.load) + body.len() - 1;
    if end > 0xFFFF {
        return Err(format!(
            "it runs past the end of memory: {} bytes from ${:04X} end at ${end:X}",
            body.len(),
            start.load
        ));
    }
    let code = &prg[start.offset..];
    let (lines, labels) = with_labels(disassemble(code, start.addr, usize::MAX));
    let raw = disassemble(code, start.addr, usize::MAX);

    let mut out = format!(
        "; {name}\n; loads at ${:04X}, {} bytes{}\n; build it with: {}\n\n",
        start.load,
        body.len(),
        if start.from_sys {
            format!("; the code starts at ${:04X}, where SYS goes", start.addr)
                .replacen(';', ",", 1)
        } else {
            String::new()
        },
        asm.command("source.asm", "program.prg"),
    );
    // The names it uses, defined first.
    let mut names: Vec<(String, u16)> = raw
        .iter()
        .filter_map(|l| l.target)
        .filter(|&t| name_in(&raw, t) == crate::names::name_of(t))
        .filter_map(|t| crate::names::named(t).map(|(n, at)| (n.to_string(), at)))
        .collect();
    names.sort_by_key(|&(_, at)| at);
    names.dedup();
    for (name, at) in &names {
        out.push_str(&format!("{name:<INDENT$}= ${at:04X}\n"));
    }
    if !names.is_empty() {
        out.push('\n');
    }
    out.push_str(&format!("{:<INDENT$}* = ${:04X}\n", "", start.load));
    for chunk in body[..start.offset - 2].chunks(PER_LINE) {
        out.push_str(&byte_line(asm, "", chunk, ""));
    }
    for (l, plain) in lines.iter().zip(&raw) {
        let at = if labels.contains(&l.addr) {
            label(l.addr)
        } else {
            String::new()
        };
        if as_bytes(plain) {
            let note = format!(" ; {}", plain.text);
            out.push_str(&byte_line(asm, &at, &l.bytes, &note));
        } else {
            out.push_str(&format!("{at:<INDENT$}{}\n", instruction(l)));
        }
    }
    Ok(out)
}

/// A line's instruction as both assemblers read it: lower-case, and `asl`
/// for `ASL A` (ACME takes `a` for a label).
fn instruction(l: &Line) -> String {
    let op = crate::disasm::opcode(l.bytes[0]);
    let mnemonic = op.mnemonic.to_ascii_lowercase();
    if op.mode == Mode::Accumulator {
        return mnemonic;
    }
    match l.text.split_once(' ') {
        Some((_, operand)) => format!("{mnemonic} {operand}"),
        None => mnemonic,
    }
}

/// Whether to write `l` as bytes (see the module comment).
fn as_bytes(l: &Line) -> bool {
    let op = crate::disasm::opcode(l.bytes[0]);
    let short = op.mode.bytes() > l.bytes.len();
    let reaches = match op.mode {
        Mode::Relative if !short => {
            let to = i32::from(l.addr) + 2 + i32::from(l.bytes[1] as i8);
            (0..=0xFFFF).contains(&to)
        }
        _ => true,
    };
    let absolute = op.mode.bytes() == 3 && op.mode != Mode::Relative;
    let below_page_one = absolute && l.target.is_some_and(|t| t < 0x100);
    op.undocumented || short || !reaches || below_page_one
}

fn byte_line(asm: Assembler, at: &str, bytes: &[u8], note: &str) -> String {
    let hex: Vec<String> = bytes.iter().map(|b| format!("${b:02X}")).collect();
    format!("{at:<INDENT$}{} {}{note}\n", asm.bytes(), hex.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_comes_out_as_source() {
        // 10 SYS2061, then the code.
        let mut prg = vec![0x01, 0x08, 0x0B, 0x08, 0x0A, 0x00, 0x9E];
        prg.extend(b"2061\0\0\0");
        prg.extend([
            0xA2, 0x00, // LDX #$00
            0xBD, 0x21, 0x08, // LDA $0821,X
            0x20, 0xD2, 0xFF, // JSR CHROUT
            0xE8, // INX
            0xE0, 0x02, // CPX #$02
            0xD0, 0xF5, // BNE $080F
            0x0A, // ASL A
            0xA7, 0x10, // LAX $10 (undocumented)
            0xAD, 0x20, 0x00, // LDA $0020 (absolute)
            0x60, // RTS
            0x48, 0x49, // "HI"
        ]);
        let src = source(&prg, "HELLO", Assembler::Tass).unwrap();
        let body: Vec<&str> = src.lines().skip_while(|l| !l.contains("* =")).collect();
        assert_eq!(
            body,
            [
                "                * = $0801",
                "                .byte $0B,$08,$0A,$00,$9E,$32,$30,$36,$31,$00,$00,$00",
                "                ldx #$00",
                "L080F           lda L0821,X",
                "                jsr CHROUT",
                "                inx",
                "                cpx #$02",
                "                bne L080F",
                "                asl",
                "                .byte $A7,$10 ; LAX $10",
                "                .byte $AD,$20,$00 ; LDA $0020",
                "                rts",
                "L0821           pha",
                "                .byte $49 ; .BYTE $49",
            ]
        );
        assert!(src.contains("CHROUT          = $FFD2\n"), "{src}");
        assert!(src.contains("where SYS goes"), "{src}");
        let acme = source(&prg, "HELLO", Assembler::Acme).unwrap();
        assert!(acme.contains("!byte $A7,$10"), "{acme}");
        assert!(acme.contains("acme -f cbm"), "{acme}");
    }

    #[test]
    fn every_name_used_is_defined() {
        // LOAD, LISTEN, LPENX and LPENY start with L, as labels do.
        let prg = [
            0x00, 0xC0, 0x20, 0xD5, 0xFF, 0x20, 0xB1, 0xFF, 0xAD, 0x13, 0xD0, 0xAD, 0x14, 0xD0,
        ];
        let src = source(&prg, "X", Assembler::Tass).unwrap();
        for def in [
            "LISTEN          = $FFB1",
            "LOAD            = $FFD5",
            "LPENX           = $D013",
            "LPENY           = $D014",
        ] {
            assert!(src.contains(def), "{def} in\n{src}");
        }
    }

    #[test]
    fn what_cant_be_source_says_why() {
        assert!(source(&[1], "X", Assembler::Tass)
            .unwrap_err()
            .contains("too short"));
        assert!(source(&[0, 0x10], "X", Assembler::Tass)
            .unwrap_err()
            .contains("nothing"));
        let past = source(&[0xFF, 0xFF, 0xEA, 0xEA], "X", Assembler::Tass).unwrap_err();
        assert!(past.contains("past the end"), "{past}");
        assert!(source(&[0xFF, 0xFF, 0xEA], "X", Assembler::Tass).is_ok());
    }

    #[test]
    fn a_branch_that_wraps_or_is_cut_off_is_bytes() {
        let src = source(&[0x00, 0xC0, 0xEA, 0xD0], "X", Assembler::Tass).unwrap();
        assert!(src.contains(".byte $D0 ; .BYTE $D0"), "{src}");
        let src = source(&[0x00, 0x00, 0xD0, 0xFC], "X", Assembler::Tass).unwrap();
        assert!(src.contains(".byte $D0,$FC ; BNE $FFFE"), "{src}");
    }

    #[test]
    fn assemblers_are_named_as_commands_name_them() {
        assert_eq!(Assembler::parse("64TASS"), Some(Assembler::Tass));
        assert_eq!(Assembler::parse("acme"), Some(Assembler::Acme));
        assert_eq!(Assembler::parse("ca65"), None);
    }
}
