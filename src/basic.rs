//! Turn a tokenized Commodore BASIC program (a PRG file) back into a readable
//! listing, the way the C64's `LIST` command shows it.
//!
//! Written from the documented BASIC V2 program format, not from any existing
//! tool's code. A PRG starts with a two-byte load address; each program line
//! is then a two-byte link to the next line, a two-byte line number, the
//! tokenized text and a `$00` terminator. A link of `$0000` ends the program.
//! Keywords are stored as single bytes `$80`–`$CB`; inside quotes bytes are
//! plain PETSCII, so control codes there are shown as `{CLR}`-style names, as
//! printed magazine listings did.
//!
//! Like `LIST`, the text after `REM` is expanded too (only quotes switch
//! tokenizing off). Every read is bounds-checked; malformed input gives
//! `None`, never a panic.
//!
//! Four other dialects are understood (see [`Dialect`]): BASIC 3.5 (C16,
//! Plus/4) and 4.0 (PET, CBM-II), which add single-byte tokens from `$CC`; the
//! C128's BASIC 7.0, which adds those and two-byte ones behind the prefixes
//! `$CE` and `$FE`; and Simons' BASIC for the C64, whose keywords are two
//! bytes, `$64` followed by `$01`–`$7F`. Their keyword tables were checked
//! token by token against VICE's `petcat` tokenizer, and the first two against
//! the machines' ROMs.

/// BASIC V2 keywords for tokens `$80`–`$CB`, in token order.
pub(crate) const KEYWORDS: [&str; 76] = [
    "END", "FOR", "NEXT", "DATA", "INPUT#", "INPUT", "DIM", "READ", // $80
    "LET", "GOTO", "RUN", "IF", "RESTORE", "GOSUB", "RETURN", "REM", // $88
    "STOP", "ON", "WAIT", "LOAD", "SAVE", "VERIFY", "DEF", "POKE", // $90
    "PRINT#", "PRINT", "CONT", "LIST", "CLR", "CMD", "SYS", "OPEN", // $98
    "CLOSE", "GET", "NEW", "TAB(", "TO", "FN", "SPC(", "THEN", // $A0
    "NOT", "STEP", "+", "-", "*", "/", "^", "AND", // $A8
    "OR", ">", "=", "<", "SGN", "INT", "ABS", "USR", // $B0
    "FRE", "POS", "SQR", "RND", "LOG", "EXP", "COS", "SIN", // $B8
    "TAN", "ATN", "PEEK", "LEN", "STR$", "VAL", "ASC", "CHR$", // $C0
    "LEFT$", "RIGHT$", "MID$", "GO", // $C8
];

/// BASIC 7.0's single-byte tokens `$CC`–`$FD` (`$CE` is a prefix, below).
#[rustfmt::skip]
pub(crate) const V7_KEYWORDS: [&str; 50] = [
    "RGR", "RCLR", "", "JOY", "RDOT", "DEC", "HEX$", "ERR$", // $CC
    "INSTR", "ELSE", "RESUME", "TRAP", "TRON", "TROFF", "SOUND", "VOL", // $D4
    "AUTO", "PUDEF", "GRAPHIC", "PAINT", "CHAR", "BOX", "CIRCLE", "GSHAPE", // $DC
    "SSHAPE", "DRAW", "LOCATE", "COLOR", "SCNCLR", "SCALE", "HELP", "DO", // $E4
    "LOOP", "EXIT", "DIRECTORY", "DSAVE", "DLOAD", "HEADER", "SCRATCH", "COLLECT", // $EC
    "COPY", "RENAME", "BACKUP", "DELETE", "RENUMBER", "KEY", "MONITOR", "USING", // $F4
    "UNTIL", "WHILE", // $FC
];

/// BASIC 3.5's tokens `$CC`–`$FD`: BASIC 7.0's, which grew out of it, but for
/// `$CE`.
pub(crate) const V35_KEYWORDS: [&str; 50] = {
    let mut t = V7_KEYWORDS;
    t[0xCE - 0xCC] = "RLUM";
    t
};

/// BASIC 4.0's tokens from `$CC`. The PET has the first fifteen; the rest are
/// the CBM-II's (BASIC 4.0+).
#[rustfmt::skip]
pub(crate) const V4_KEYWORDS: [&str; 29] = [
    "CONCAT", "DOPEN", "DCLOSE", "RECORD", "HEADER", "COLLECT", "BACKUP", "COPY", // $CC
    "APPEND", "DSAVE", "DLOAD", "CATALOG", "RENAME", "SCRATCH", "DIRECTORY", // $D4
    "DCLEAR", "BANK", "BLOAD", "BSAVE", "KEY", "DELETE", "ELSE", "TRAP", // $DB
    "RESUME", "DISPOSE", "PUDEF", "USING", "ERR$", "INSTR", // $E3
];
const PET_V4: usize = 15;

/// Where a CBM-II puts a BASIC program.
const CBM2_START: u16 = 0x0003;

/// BASIC 7.0 functions behind the `$CE` prefix, from `$CE $02`.
pub(crate) const V7_CE: [&str; 9] = [
    "POT", "BUMP", "PEN", "RSPPOS", "RSPRITE", "RSPCOLOR", "XOR", "RWINDOW", "POINTER",
];

/// BASIC 7.0 statements behind the `$FE` prefix, from `$FE $02`; `$FE $20`
/// and `$FE $22` are unused.
#[rustfmt::skip]
pub(crate) const V7_FE: [&str; 37] = [
    "BANK",
    "FILTER",
    "PLAY",
    "TEMPO",
    "MOVSPR",
    "SPRITE",
    "SPRCOLOR",
    "RREG", // $02
    "ENVELOPE",
    "SLEEP",
    "CATALOG",
    "DOPEN",
    "APPEND",
    "DCLOSE",
    "BSAVE",
    "BLOAD", // $0A
    "RECORD",
    "CONCAT",
    "DVERIFY",
    "DCLEAR",
    "SPRSAV",
    "COLLISION",
    "BEGIN",
    "BEND", // $12
    "WINDOW",
    "BOOT",
    "WIDTH",
    "SPRDEF",
    "QUIT",
    "STASH",
    "",
    "FETCH", // $1A
    "",
    "SWAP",
    "OFF",
    "FAST",
    "SLOW", // $22
];

/// Simons' BASIC keywords `$64 $01`–`$64 $7F`; empty slots are unassigned
/// and listed as `{$64xx}`.
#[rustfmt::skip]
pub(crate) const SIMONS: [&str; 127] = [
    "HIRES", "PLOT", "LINE", "BLOCK", "FCHR", "FCOL", "FILL", // $01
    "REC", "ROT", "DRAW", "CHAR", "HI COL", "INV", "FRAC", "MOVE", // $08
    "PLACE", "UPB", "UPW", "LEFTW", "LEFTB", "DOWNB", "DOWNW", "RIGHTB", // $10
    "RIGHTW", "MULTI", "COLOUR", "MMOB", "BFLASH", "MOB SET", "MUSIC", "FLASH", // $18
    "REPEAT", "PLAY", "", "CENTRE", "ENVELOPE", "CGOTO", "WAVE", "FETCH", // $20
    "AT(", "UNTIL", "", "", "USE", "", "GLOBAL", "", // $28
    "RESET", "PROC", "CALL", "EXEC", "END PROC", "EXIT", "END LOOP", "ON KEY", // $30
    "DISABLE", "RESUME", "LOOP", "DELAY", "", "", "", "", // $38
    "SECURE", "DISAPA", "CIRCLE", "ON ERROR", "NO ERROR", "LOCAL", "RCOMP", "ELSE", // $40
    "RETRACE", "TRACE", "DIR", "PAGE", "DUMP", "FIND", "OPTION", "AUTO", // $48
    "OLD", "JOY", "MOD", "DIV", "", "DUP", "INKEY", "INST", // $50
    "TEST", "LIN", "EXOR", "INSERT", "POT", "PENX", "", "PENY", // $58
    "SOUND", "GRAPHICS", "DESIGN", "RLOCMOB", "CMOB", "BCKGNDS", "PAUSE", "NRM", // $60
    "MOB OFF", "OFF", "ANGL", "ARC", "COLD", "SCRSV", "SCRLD", "TEXT", // $68
    "CSET", "VOL", "DISK", "HRDCPY", "KEY", "PAINT", "LOW COL", "COPY", // $70
    "MERGE", "RENUMBER", "MEM", "DETECT", "CHECK", "DISPLAY", "ERR", "OUT", // $78
];

/// Which BASIC a program is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// Commodore BASIC V2 (C64, VIC-20; also the PET's BASIC 1 and 2).
    V2,
    /// BASIC 3.5 (C16, C116, Plus/4).
    V35,
    /// BASIC 4.0 (PET; with its extra keywords for a program that loads where
    /// a CBM-II's do, $0003).
    V4,
    /// The C128's BASIC 7.0 (a superset of V2).
    V7,
    /// Simons' BASIC, the C64 cartridge (V2 plus `$64`-prefixed keywords).
    Simons,
}

impl Dialect {
    /// Every dialect, with the short name the command line uses.
    pub const ALL: [(Dialect, &'static str); 5] = [
        (Dialect::V2, "v2"),
        (Dialect::V35, "3.5"),
        (Dialect::V4, "4.0"),
        (Dialect::V7, "7.0"),
        (Dialect::Simons, "simons"),
    ];

    /// The dialect `s` names: `v2`, `3.5`, `4.0`, `7.0` or `simons`, in any
    /// case, with or without the `v` and the `.0`.
    pub fn parse(s: &str) -> Option<Dialect> {
        let s = s.to_ascii_lowercase();
        let s = s.strip_prefix('v').unwrap_or(&s);
        let s = s.strip_suffix(".0").unwrap_or(s);
        let is = |name: &str| name.trim_start_matches('v').trim_end_matches(".0") == s;
        Dialect::ALL
            .into_iter()
            .find(|(_, name)| is(name))
            .map(|(d, _)| d)
    }

    /// The single-byte keywords the dialect adds, from `$CC`, for a program
    /// that loads at `load`. An empty one isn't a keyword.
    pub(crate) fn added(self, load: u16) -> &'static [&'static str] {
        match self {
            Dialect::V2 | Dialect::Simons => &[],
            Dialect::V35 => &V35_KEYWORDS,
            Dialect::V4 if load == CBM2_START => &V4_KEYWORDS,
            Dialect::V4 => &V4_KEYWORDS[..PET_V4],
            Dialect::V7 => &V7_KEYWORDS,
        }
    }

    /// The dialect's usual name.
    pub fn name(self) -> &'static str {
        match self {
            Dialect::V2 => "BASIC V2",
            Dialect::V35 => "BASIC 3.5",
            Dialect::V4 => "BASIC 4.0",
            Dialect::V7 => "BASIC 7.0",
            Dialect::Simons => "Simons' BASIC",
        }
    }
}

/// Load addresses where BASIC programs start on Commodore machines: CBM-II
/// ($0003), PET and VIC-20 +3K ($0401), C64 ($0801), unexpanded VIC-20, C16
/// and Plus/4 ($1001), VIC-20 +8K ($1201), C128 ($1C01), and C16, Plus/4 and
/// C128 with a graphics screen ($4001).
const BASIC_STARTS: [u16; 7] = [CBM2_START, 0x0401, 0x0801, 0x1001, 0x1201, 0x1C01, 0x4001];

/// Highest line number BASIC accepts.
pub(crate) const MAX_LINE_NUMBER: u16 = 63999;

/// Longest tokenized line accepted (BASIC's own limit is 255 bytes).
pub(crate) const MAX_LINE_BYTES: usize = 255;

/// A detokenized BASIC program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasicListing {
    /// The PRG's load address (`$0801` on a C64).
    pub load_address: u16,
    /// Number of program lines.
    pub lines: usize,
    /// The listing: one `number text` line per program line, each ending in
    /// `\n`.
    pub text: String,
    /// Bytes after the end-of-program marker (often machine code started by a
    /// `SYS` line).
    pub trailing_bytes: usize,
    /// The dialect the listing was expanded as.
    pub dialect: Dialect,
}

/// Detokenize `prg` (a PRG file including its load address), guessing its
/// dialect from where it loads and the keywords it uses: BASIC 7.0 where a
/// C128 puts BASIC ($1C01, or $4001 with a graphics screen, unless it uses
/// BASIC 3.5's `RLUM`); BASIC 3.5 at $1001, and 4.0 at $0401 or $0003, when it
/// uses keywords they add, all of which that BASIC has (a VIC-20 uses the
/// first two addresses too, and an old PET the second); Simons' BASIC when it
/// uses Simons' `$64` tokens (which typed V2 text can't contain); otherwise
/// V2. Returns `None` when it isn't a well-formed BASIC program.
pub fn detokenize(prg: &[u8]) -> Option<BasicListing> {
    let program = parse(prg)?;
    let dialect = program.dialect();
    Some(program.list(dialect))
}

/// Detokenize `prg` as a given dialect.
pub fn detokenize_as(prg: &[u8], dialect: Dialect) -> Option<BasicListing> {
    Some(parse(prg)?.list(dialect))
}

/// Where a BASIC program's first `SYS` with a plain number jumps (`SYS 2061`,
/// `SYS(49152)`): usually the machine code that follows the BASIC line.
/// `None` when `prg` isn't BASIC or has no such `SYS`.
pub fn sys_address(prg: &[u8]) -> Option<u16> {
    parse(prg)?
        .lines
        .iter()
        .find_map(|(_, body)| line_sys(body))
}

/// Where a program that begins with a `SYS` jumps: machine code with a BASIC
/// line in front to start it. `None` for any other program.
pub fn sys_first(prg: &[u8]) -> Option<u16> {
    let parsed = parse(prg)?;
    let (_, body) = parsed.lines.first()?;
    let start = body.iter().position(|&b| b != b' ')?;
    (body[start] == 0x9E).then(|| line_sys(body)).flatten()
}

/// The number after the first `SYS` token outside quotes in a line, if it
/// is one.
fn line_sys(body: &[u8]) -> Option<u16> {
    let mut quoted = false;
    for (i, &b) in body.iter().enumerate() {
        if b == b'"' {
            quoted = !quoted;
        }
        // $9E is SYS, unless it's the second byte of a BASIC 7.0 two-byte
        // token ($CE xx, $FE xx).
        if quoted || b != 0x9E || (i > 0 && matches!(body[i - 1], 0xCE | 0xFE)) {
            continue;
        }
        let digits: String = body[i + 1..]
            .iter()
            .skip_while(|&&c| c == b' ' || c == b'(')
            .take_while(|c| c.is_ascii_digit())
            .map(|&c| c as char)
            .collect();
        return digits.parse::<u16>().ok();
    }
    None
}

/// A program split into lines, not yet expanded.
pub(crate) struct Program<'a> {
    pub(crate) load: u16,
    pub(crate) lines: Vec<(u16, &'a [u8])>,
    pub(crate) trailing_bytes: usize,
    /// Every line's link is the next one's address.
    links_ok: bool,
}

/// Where a program loads that's certainly BASIC: each line links to the
/// next, which machine code doesn't by chance.
pub(crate) fn linked_at(prg: &[u8]) -> Option<u16> {
    parse(prg).filter(|p| p.links_ok).map(|p| p.load)
}

impl Program<'_> {
    /// The dialect it looks to be written in.
    fn dialect(&self) -> Dialect {
        let bodies = || self.lines.iter().map(|&(_, body)| body);
        // It uses keywords `d` adds, and none that `d` hasn't got.
        let written_in = |d: Dialect| {
            let mut added = bodies().flat_map(added_tokens).peekable();
            let table = d.added(self.load);
            added.peek().is_some()
                && added.all(|(b, _)| {
                    let k = table.get(usize::from(b - 0xCC));
                    k.is_some_and(|k| !k.is_empty())
                })
        };
        // $CE is RLUM in BASIC 3.5, and a 7.0 keyword's first half.
        let rlum = || {
            bodies()
                .flat_map(added_tokens)
                .any(|(b, next)| b == 0xCE && !matches!(next, Some(0x02..=0x0A)))
        };
        match self.load {
            0x4001 if rlum() && written_in(Dialect::V35) => Dialect::V35,
            0x1C01 | 0x4001 => Dialect::V7,
            0x1001 if written_in(Dialect::V35) => Dialect::V35,
            0x0401 | CBM2_START if written_in(Dialect::V4) => Dialect::V4,
            _ if bodies().any(has_simons_tokens) => Dialect::Simons,
            _ => Dialect::V2,
        }
    }

    fn list(&self, dialect: Dialect) -> BasicListing {
        let mut text = String::new();
        for (number, body) in &self.lines {
            text.push_str(&number.to_string());
            text.push(' ');
            list_line(body, dialect, self.load, &mut text);
            text.push('\n');
        }
        BasicListing {
            load_address: self.load,
            lines: self.lines.len(),
            text,
            trailing_bytes: self.trailing_bytes,
            dialect,
        }
    }
}

/// What follows a BASIC program in its file (often machine code a `SYS` line
/// starts): the address those bytes load at, and the bytes. `None` when `prg`
/// isn't BASIC or nothing follows it.
pub fn tail(prg: &[u8]) -> Option<(u16, &[u8])> {
    let p = parse(prg)?;
    let at = prg.len() - p.trailing_bytes;
    let address = u16::try_from(usize::from(p.load) + at - 2).ok()?;
    (p.trailing_bytes > 0).then(|| (address, &prg[at..]))
}

/// Put `tail` after the BASIC program `basic` (a PRG with nothing after its
/// end marker) so that it loads at `address` as it did before: whatever
/// jumps into it still finds it. The gap, if the program is shorter than it
/// was, is filled with zeros. Fails with the number of bytes the program
/// would run into the tail by.
pub fn with_tail(basic: &[u8], address: u16, tail: &[u8]) -> Result<Vec<u8>, usize> {
    let load = usize::from(u16::from_le_bytes([
        basic.first().copied().unwrap_or(0),
        basic.get(1).copied().unwrap_or(0),
    ]));
    let end = load + basic.len().saturating_sub(2);
    let address = usize::from(address);
    if end > address {
        return Err(end - address);
    }
    let mut out = basic.to_vec();
    out.resize(basic.len() + address - end, 0);
    out.extend_from_slice(tail);
    Ok(out)
}

/// Split `prg` into its lines, or `None` when it isn't BASIC.
pub(crate) fn parse(prg: &[u8]) -> Option<Program<'_>> {
    let word =
        |i: usize| -> Option<u16> { Some(u16::from_le_bytes([*prg.get(i)?, *prg.get(i + 1)?])) };
    let load = word(0)?;
    let mut pos = 2;
    let mut lines = Vec::new();
    let mut links_ok = true;
    loop {
        let link = match word(pos) {
            Some(l) => l,
            // Some files stop without the final $0000; accept that once at
            // least one line has been read.
            None if !lines.is_empty() && pos >= prg.len() => break,
            None => return None,
        };
        if link == 0 {
            pos += 2;
            break;
        }
        let number = word(pos + 2)?;
        if number > MAX_LINE_NUMBER {
            return None;
        }
        let body_start = pos + 4;
        let len = prg
            .get(body_start..)?
            .iter()
            .take(MAX_LINE_BYTES + 1)
            .position(|&b| b == 0)?;
        let next = body_start + len + 1;
        // The link should be the next line's address; files moved between
        // machines can be off (LOAD relinks them), so it only counts as a
        // hint below.
        if usize::from(link) != usize::from(load) + next - 2 {
            links_ok = false;
        }
        lines.push((number, &prg[body_start..body_start + len]));
        pos = next;
    }
    // Plenty of non-BASIC data happens to parse for a line or two; insist on
    // either a correct link chain or a usual BASIC start address.
    if lines.is_empty() || !(links_ok || BASIC_STARTS.contains(&load)) {
        return None;
    }
    Some(Program {
        load,
        lines,
        trailing_bytes: prg.len().saturating_sub(pos),
        links_ok,
    })
}

/// The tokens past BASIC V2's (`$CC`–`$FE`) in a line, each with the byte
/// after it. What's typed in quotes, after `REM` or in a `DATA` line is kept
/// as it is, so a shifted letter there can look like one.
fn added_tokens(body: &[u8]) -> impl Iterator<Item = (u8, Option<u8>)> + '_ {
    const DATA: u8 = 0x83;
    const REM: u8 = 0x8F;
    let (mut quoted, mut data, mut rem) = (false, false, false);
    body.iter().enumerate().filter_map(move |(i, &b)| {
        match b {
            _ if rem => return None,
            b'"' => quoted = !quoted,
            _ if quoted => {}
            b':' => data = false,
            DATA => data = true,
            REM => rem = true,
            0xCC..=0xFE if !data => return Some((b, body.get(i + 1).copied())),
            _ => {}
        }
        None
    })
}

/// Whether a line uses a Simons' BASIC keyword outside quotes.
fn has_simons_tokens(body: &[u8]) -> bool {
    let mut quoted = false;
    body.windows(2).any(|w| {
        if w[0] == b'"' {
            quoted = !quoted;
        }
        !quoted && w[0] == 0x64 && (0x01..=0x7F).contains(&w[1])
    })
}

/// Append one line's tokenized body, expanded, to `out`.
fn list_line(body: &[u8], dialect: Dialect, load: u16, out: &mut String) {
    let added = dialect.added(load);
    let mut quoted = false;
    let mut i = 0;
    while i < body.len() {
        let b = body[i];
        if b == b'"' {
            quoted = !quoted;
            out.push('"');
            i += 1;
            continue;
        }
        if quoted {
            // Runs of the same control code collapse to "{5 DOWN}".
            if let Some(name) = control_name(b) {
                let run = body[i..].iter().take_while(|&&c| c == b).count();
                if run > 1 {
                    out.push_str(&format!("{{{run} {name}}}"));
                } else {
                    out.push_str(&format!("{{{name}}}"));
                }
                i += run;
                continue;
            }
            push_char(b, out);
        } else {
            let next = body.get(i + 1).copied();
            match (dialect, b, next) {
                (_, 0x80..=0xCB, _) => out.push_str(KEYWORDS[usize::from(b - 0x80)]),
                (_, 0xFF, _) => out.push('π'),
                (Dialect::V7, 0xCE | 0xFE, Some(n)) => {
                    let table: &[&str] = if b == 0xCE { &V7_CE } else { &V7_FE };
                    match table.get(usize::from(n).wrapping_sub(2)) {
                        Some(k) if !k.is_empty() => out.push_str(k),
                        _ => out.push_str(&format!("{{${b:02X}{n:02X}}}")),
                    }
                    i += 1;
                }
                (Dialect::Simons, 0x64, Some(n @ 0x01..=0x7F)) => {
                    match SIMONS[usize::from(n - 1)] {
                        "" => out.push_str(&format!("{{$64{n:02X}}}")),
                        k => out.push_str(k),
                    }
                    i += 1;
                }
                (_, 0xCC..=0xFE, _) => match added.get(usize::from(b - 0xCC)) {
                    Some(k) if !k.is_empty() => out.push_str(k),
                    // A token the dialect doesn't have.
                    _ => out.push_str(&format!("{{${b:02X}}}")),
                },
                _ => push_char(b, out),
            }
        }
        i += 1;
    }
}

/// A printable PETSCII byte as text, or `{$xx}` for anything else.
fn push_char(b: u8, out: &mut String) {
    match b {
        0x20..=0x5F => out.push(crate::petscii::char_of(b)),
        0xC1..=0xDA => out.push(crate::petscii::char_of(b)),
        // A shifted space looks like a space; as a no-break one it can be told
        // apart when the listing is tokenized again.
        0xA0 => out.push('\u{A0}'),
        _ => out.push_str(&format!("{{${b:02X}}}")),
    }
}

/// The usual listing name for a PETSCII control code.
fn control_name(b: u8) -> Option<&'static str> {
    Some(match b {
        0x05 => "WHT",
        0x08 => "DISH",
        0x09 => "ENSH",
        0x0D => "RETURN",
        0x0E => "SWLC",
        0x11 => "DOWN",
        0x12 => "RVS ON",
        0x13 => "HOME",
        0x14 => "DEL",
        0x1C => "RED",
        0x1D => "RIGHT",
        0x1E => "GRN",
        0x1F => "BLU",
        0x81 => "ORNG",
        0x85 => "F1",
        0x86 => "F3",
        0x87 => "F5",
        0x88 => "F7",
        0x89 => "F2",
        0x8A => "F4",
        0x8B => "F6",
        0x8C => "F8",
        0x8D => "SHIFT RETURN",
        0x8E => "SWUC",
        0x90 => "BLK",
        0x91 => "UP",
        0x92 => "RVS OFF",
        0x93 => "CLR",
        0x94 => "INST",
        0x95 => "BRN",
        0x96 => "LRED",
        0x97 => "GRY1",
        0x98 => "GRY2",
        0x99 => "LGRN",
        0x9A => "LBLU",
        0x9B => "GRY3",
        0x9C => "PUR",
        0x9D => "LEFT",
        0x9E => "YEL",
        0x9F => "CYN",
        _ => return None,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Build a PRG at `load` from `(line number, tokenized body)` pairs, with
    /// correct links and the `$0000` end marker.
    pub(crate) fn prg(load: u16, lines: &[(u16, &[u8])]) -> Vec<u8> {
        let mut out = load.to_le_bytes().to_vec();
        for (n, body) in lines {
            let next = load as usize + (out.len() - 2) + 4 + body.len() + 1;
            out.extend_from_slice(&(next as u16).to_le_bytes());
            out.extend_from_slice(&n.to_le_bytes());
            out.extend_from_slice(body);
            out.push(0);
        }
        out.extend_from_slice(&[0, 0]);
        out
    }

    #[test]
    fn keyword_table_covers_80_to_cb() {
        assert_eq!(KEYWORDS.len(), 0xCB - 0x80 + 1);
        assert_eq!(KEYWORDS[0x99 - 0x80], "PRINT");
        assert_eq!(KEYWORDS[0x9E - 0x80], "SYS");
        assert_eq!(KEYWORDS[0xC7 - 0x80], "CHR$");
    }

    #[test]
    fn lists_a_simple_program() {
        // 10 PRINT "HELLO"
        // 20 GOTO 10
        let p = prg(0x0801, &[(10, b"\x99 \"HELLO\""), (20, b"\x89 10")]);
        let l = detokenize(&p).unwrap();
        assert_eq!(l.text, "10 PRINT \"HELLO\"\n20 GOTO 10\n");
        assert_eq!((l.load_address, l.lines, l.trailing_bytes), (0x0801, 2, 0));
    }

    #[test]
    fn quotes_switch_off_tokens_and_name_control_codes() {
        // 10 PRINT "{CLR}{5 DOWN}"; CHR$(147)  — $99 inside quotes is a
        // control code (LGRN), not PRINT.
        let p = prg(
            0x0801,
            &[(10, b"\x99\"\x93\x11\x11\x11\x11\x11\x99\";\xC7(147)")],
        );
        assert_eq!(
            detokenize(&p).unwrap().text,
            "10 PRINT\"{CLR}{5 DOWN}{LGRN}\";CHR$(147)\n"
        );
    }

    #[test]
    fn rem_text_is_expanded_like_list() {
        // C64 LIST expands tokens after REM too (only quotes stop it).
        let p = prg(0x0801, &[(1, b"\x8f \x99")]);
        assert_eq!(detokenize(&p).unwrap().text, "1 REM PRINT\n");
    }

    #[test]
    fn counts_machine_code_after_a_sys_stub() {
        // 10 SYS2061, then 3 bytes of 6502 code.
        let mut p = prg(0x0801, &[(10, b"\x9e2061")]);
        p.extend_from_slice(&[0xA9, 0x00, 0x60]);
        let l = detokenize(&p).unwrap();
        assert_eq!(l.text, "10 SYS2061\n");
        assert_eq!(l.trailing_bytes, 3);
    }

    #[test]
    fn pi_and_unknown_bytes() {
        let p = prg(0x0801, &[(5, b"A=\xff:B=\xcc")]);
        assert_eq!(detokenize(&p).unwrap().text, "5 A=π:B={$CC}\n");
    }

    #[test]
    fn rejects_non_basic() {
        assert_eq!(detokenize(&[]), None);
        assert_eq!(detokenize(&[0x01, 0x08]), None);
        // Machine code at $C000.
        assert_eq!(
            detokenize(&[0x00, 0xC0, 0xA9, 0x00, 0x8D, 0x20, 0xD0, 0x60]),
            None
        );
        // Line number above 63999.
        let mut p = prg(0x0801, &[(10, b"\x80")]);
        p[4..6].copy_from_slice(&64000u16.to_le_bytes());
        assert_eq!(detokenize(&p), None);
        // Unterminated line.
        assert_eq!(
            detokenize(&[0x01, 0x08, 0x10, 0x08, 0x0A, 0x00, 0x99]),
            None
        );
    }

    #[test]
    fn odd_load_address_needs_a_correct_link_chain() {
        let good = prg(0x3000, &[(10, b"\x80")]);
        assert!(detokenize(&good).is_some());
        let mut bad = good.clone();
        bad[2] ^= 0x40; // break the link
        assert_eq!(detokenize(&bad), None);
        // At $0801 a wrong link is tolerated (LOAD would relink it).
        let mut moved = prg(0x0801, &[(10, b"\x80")]);
        moved[2] ^= 0x40;
        assert!(detokenize(&moved).is_some());
    }

    #[test]
    fn dialect_tables_have_their_token_ranges() {
        assert_eq!(V7_KEYWORDS.len(), 0xFD - 0xCC + 1);
        assert_eq!(V7_KEYWORDS[0xD5 - 0xCC], "ELSE");
        assert_eq!(V7_KEYWORDS[0xFD - 0xCC], "WHILE");
        assert_eq!(V7_CE[0x0A - 2], "POINTER");
        assert_eq!(V7_FE[0x26 - 2], "SLOW");
        assert_eq!(SIMONS.len(), 0x7F);
        assert_eq!(SIMONS[0x01 - 1], "HIRES");
        assert_eq!(SIMONS[0x7F - 1], "OUT");
    }

    #[test]
    fn c128_programs_list_as_basic_7() {
        // 10 GRAPHIC 1,1:DO:LOOP UNTIL JOY(1)
        // 20 BANK 0:FAST:X=POT(1)
        let p = prg(
            0x1C01,
            &[
                (10, b"\xde 1,1:\xeb:\xec \xfc \xcf(1)"),
                (20, b"\xfe\x02 0:\xfe\x25:X=\xce\x02(1)"),
            ],
        );
        let l = detokenize(&p).unwrap();
        assert_eq!(l.dialect, Dialect::V7);
        assert_eq!(
            l.text,
            "10 GRAPHIC 1,1:DO:LOOP UNTIL JOY(1)\n20 BANK 0:FAST:X=POT(1)\n"
        );
        // Unused two-byte tokens show their bytes.
        let p = prg(0x1C01, &[(1, b"\xfe\x20:\xce\x7f")]);
        assert_eq!(detokenize(&p).unwrap().text, "1 {$FE20}:{$CE7F}\n");
        // The same bytes as V2: tokens it doesn't have.
        let p = prg(0x0801, &[(10, b"\xde 1")]);
        assert_eq!(detokenize(&p).unwrap().text, "10 {$DE} 1\n");
        let as7 = detokenize_as(&p, Dialect::V7).unwrap();
        assert_eq!(
            (as7.text.as_str(), as7.dialect),
            ("10 GRAPHIC 1\n", Dialect::V7)
        );
    }

    #[test]
    fn c16_and_pet_programs_are_told_apart_from_vic_20_ones() {
        let guess = |load, body: &[u8]| {
            let l = detokenize(&prg(load, &[(10, body)])).unwrap();
            (
                l.dialect,
                l.text.trim_start_matches("10 ").trim().to_string(),
            )
        };
        let is = |d: Dialect, t: &str| (d, t.to_string());
        use Dialect::{V2, V35, V4, V7};
        // $CE is a keyword by itself in 3.5 and half of one in 7.0.
        assert_eq!(
            guess(0x1001, b"\x99\xce(1):\xeb"),
            is(V35, "PRINTRLUM(1):DO")
        );
        assert_eq!(
            guess(0x4001, b"\x99\xce(1):\xeb"),
            is(V35, "PRINTRLUM(1):DO")
        );
        assert_eq!(guess(0x4001, b"\x99\xce\x02(1)"), is(V7, "PRINTPOT(1)"));
        assert_eq!(guess(0x4001, b"\xce\x02:\xce("), is(V35, "RLUM{$02}:RLUM("));
        assert_eq!(guess(0x4001, b"\xce(1):\xfe\x02").0, V7);
        assert_eq!(guess(0x4001, b"\xeb").0, V7);
        assert_eq!(
            guess(0x0401, b"\xda:\xd6\"A\""),
            is(V4, "DIRECTORY:DLOAD\"A\"")
        );
        // The CBM-II has more than the PET.
        assert_eq!(guess(0x0003, b"\xe1:\xe8"), is(V4, "ELSE:INSTR"));
        assert_eq!(guess(0x0401, b"\xcd:\xe1"), is(V2, "{$CD}:{$E1}"));
        // A VIC-20's: only V2's keywords, and shifted letters (P is $D0) in
        // quotes, remarks and DATA, where they're no keywords.
        for load in [0x0401, 0x1001, 0x1201] {
            for body in [
                &b"\x99\"HI\""[..],
                b"\x99\"\xd0\"",
                b"\x8f \xd0: \xd0",
                b"\x83 \xd0,\xd0",
                b"A\xb2\xff",
            ] {
                assert_eq!(guess(load, body).0, V2, "{load:04X} {body:02X?}");
            }
        }
        // The keyword after the DATA line's end counts.
        assert_eq!(guess(0x1001, b"\x83 \xd0:\xeb").0, V35);
        let forced = detokenize_as(&prg(0x0401, &[(1, b"\xcc:\xdb")]), V4).unwrap();
        assert_eq!(forced.text, "1 CONCAT:{$DB}\n");
    }

    #[test]
    fn dialects_are_named_on_the_command_line() {
        for (d, name) in Dialect::ALL {
            assert_eq!(Dialect::parse(name), Some(d));
        }
        for (s, d) in [
            ("2", Dialect::V2),
            ("V3.5", Dialect::V35),
            ("4", Dialect::V4),
            ("v7", Dialect::V7),
            ("SIMONS", Dialect::Simons),
        ] {
            assert_eq!(Dialect::parse(s), Some(d), "{s}");
        }
        for s in ["", "v", "3", "5", ".0", "simon"] {
            assert_eq!(Dialect::parse(s), None, "{s}");
        }
    }

    #[test]
    fn simons_tokens_are_detected_outside_quotes_only() {
        // 10 HIRES 0,1:PRINT AT(1,2)"X":CIRCLE 160,100,50,50,1
        let p = prg(
            0x0801,
            &[(
                10,
                b"\x64\x01 0,1:\x99\x64\x28 1,2)\"X\":\x64\x42 160,100,50,50,1",
            )],
        );
        let l = detokenize(&p).unwrap();
        assert_eq!(l.dialect, Dialect::Simons);
        assert_eq!(
            l.text,
            "10 HIRES 0,1:PRINTAT( 1,2)\"X\":CIRCLE 160,100,50,50,1\n"
        );
        // $64 followed by a token byte inside quotes is just text.
        let p = prg(0x0801, &[(10, b"\x99\"\x64\x01\"")]);
        assert_eq!(detokenize(&p).unwrap().dialect, Dialect::V2);
        // Unassigned Simons slots show their bytes.
        let p = prg(0x0801, &[(10, b"\x64\x22")]);
        assert_eq!(detokenize(&p).unwrap().text, "10 {$6422}\n");
    }

    #[test]
    fn missing_end_marker_is_tolerated() {
        let mut p = prg(0x0801, &[(10, b"\x80")]);
        p.truncate(p.len() - 2);
        assert_eq!(detokenize(&p).unwrap().text, "10 END\n");
    }

    #[test]
    fn sys_address_finds_the_first_plain_sys() {
        // 10 SYS 2061 (the usual one-line stub)
        let stub = prg(0x0801, &[(10, b"\x9e 2061")]);
        assert_eq!(sys_address(&stub), Some(2061));
        // SYS(49152) after a quoted "\x9e" and a SYS with an expression.
        let p = prg(
            0x0801,
            &[(10, b"\x99\"\x9e 1\":\x9e\xc2(1)"), (20, b"\x9e(49152)")],
        );
        assert_eq!(sys_address(&p), Some(49152));
        // A BASIC 7.0 two-byte token ending in $9E isn't SYS.
        assert_eq!(sys_address(&prg(0x1C01, &[(10, b"\xfe\x9e 5")])), None);
        assert_eq!(sys_address(&prg(0x0801, &[(10, b"\x9e 70000")])), None);
        assert_eq!(sys_address(&[0x00, 0xC0, 0xA9, 0x00]), None);
    }
}
