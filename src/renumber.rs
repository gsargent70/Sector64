//! Renumber a BASIC program: give its lines new numbers, evenly spaced, and
//! change every line number the program jumps to so it still runs.
//!
//! Written from how BASIC keeps a program: a line number after `GOTO`,
//! `GOSUB`, `THEN` or `RUN` is stored as its digits, so each one is found,
//! looked up and written again. `ON … GOTO` and `ON … GOSUB` take a list of
//! them, and `GO TO` is two tokens. BASIC 3.5 and 7.0 add `ELSE`, `RESUME`,
//! `TRAP` and a `RESTORE` that takes a line; the CBM-II's BASIC 4.0 the
//! first three; BASIC 7.0 `COLLISION type,line`; Simons' BASIC a `RESUME`.
//! Quotes, `REM` and `DATA` are left alone. The result is checked against
//! the `RENUMBER` command of a C128 and a Plus/4 in VICE.

use crate::basic::{parse, Dialect, MAX_LINE_BYTES, MAX_LINE_NUMBER};

/// A renumbered program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renumbered {
    /// The PRG file: the load address, then the program. What followed the
    /// program in the file (see [`crate::basic::tail`]) is left out, since
    /// the program's length may have changed.
    pub prg: Vec<u8>,
    /// Number of program lines.
    pub lines: usize,
    /// How many line numbers after `GOTO` and the like were changed.
    pub references: usize,
    /// Jumps to lines the program hasn't got, which were left as they were.
    pub unresolved: Vec<Unresolved>,
}

/// A jump to a line that isn't in the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unresolved {
    /// The line it's in, by its new number.
    pub line: u16,
    /// That line's number before.
    pub was: u16,
    /// The line number it names.
    pub target: u32,
}

impl std::fmt::Display for Unresolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "line {} (was {}) jumps to {}, which isn't in the program",
            self.line, self.was, self.target
        )
    }
}

/// Why a program can't be renumbered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenumberError {
    /// It isn't a BASIC program.
    NotBasic,
    /// A step of 0 would give every line the same number.
    NoStep,
    /// The last line would get this number, past BASIC's highest (63999).
    TooHigh(u32),
    /// With longer numbers in it, this line (by its old number) would be
    /// longer than BASIC allows.
    LineTooLong(u16),
    /// The program would no longer fit in memory.
    TooBig,
}

impl std::fmt::Display for RenumberError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenumberError::NotBasic => write!(f, "it isn't a BASIC program"),
            RenumberError::NoStep => write!(f, "the step can't be 0"),
            RenumberError::TooHigh(n) => write!(
                f,
                "the last line would be {n}, and line numbers go up to {MAX_LINE_NUMBER}: use a lower start or a smaller step"
            ),
            RenumberError::LineTooLong(n) => write!(
                f,
                "line {n} would be longer than {MAX_LINE_BYTES} bytes with the new numbers in it"
            ),
            RenumberError::TooBig => write!(f, "the program would no longer fit in memory"),
        }
    }
}

impl std::error::Error for RenumberError {}

const DATA: u8 = 0x83;
const GOTO: u8 = 0x89;
const RUN: u8 = 0x8A;
const RESTORE: u8 = 0x8C;
const GOSUB: u8 = 0x8D;
const REM: u8 = 0x8F;
const TO: u8 = 0xA4;
const THEN: u8 = 0xA7;
const GO: u8 = 0xCB;

/// What a token is followed by.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Takes {
    /// One line number.
    Line,
    /// Line numbers with commas between (`ON X GOTO 10,20`).
    List,
}

/// The single-byte tokens of `dialect` (for a program loading at `load`)
/// that a line number follows.
fn takes(dialect: Dialect, load: u16, token: u8) -> Option<Takes> {
    let added: &[u8] = match dialect {
        Dialect::V2 | Dialect::Simons => &[],
        // ELSE, RESUME and TRAP; RESTORE takes a line in these two as well.
        Dialect::V35 | Dialect::V7 => &[0xD5, 0xD6, 0xD7, RESTORE],
        // The CBM-II's ELSE, TRAP and RESUME.
        Dialect::V4 if load == 0x0003 => &[0xE1, 0xE2, 0xE3],
        Dialect::V4 => &[],
    };
    match token {
        GOTO | GOSUB => Some(Takes::List),
        THEN | RUN => Some(Takes::Line),
        t if added.contains(&t) => Some(Takes::Line),
        _ => None,
    }
}

/// Renumber `prg` (a PRG file including its load address), written in
/// `dialect`: the first line becomes `start` and each line after it `step`
/// more. Lines keep their order.
pub fn renumber(
    prg: &[u8],
    dialect: Dialect,
    start: u16,
    step: u16,
) -> Result<Renumbered, RenumberError> {
    let program = parse(prg).ok_or(RenumberError::NotBasic)?;
    if step == 0 {
        return Err(RenumberError::NoStep);
    }
    let count = program.lines.len();
    let last = u32::from(start) + u32::from(step) * (count as u32 - 1);
    if last > u32::from(MAX_LINE_NUMBER) {
        return Err(RenumberError::TooHigh(last));
    }
    let new_number = |i: usize| start + step * i as u16;
    // Where a line number is twice, BASIC finds the first.
    let mut map = std::collections::HashMap::new();
    for (i, &(old, _)) in program.lines.iter().enumerate() {
        map.entry(u32::from(old)).or_insert_with(|| new_number(i));
    }

    let mut out = program.load.to_le_bytes().to_vec();
    let mut at = usize::from(program.load);
    let mut references = 0;
    let mut unresolved = Vec::new();
    for (i, &(was, body)) in program.lines.iter().enumerate() {
        let line = new_number(i);
        let mut missing = Vec::new();
        let body = rewrite(
            body,
            dialect,
            program.load,
            &map,
            &mut references,
            &mut missing,
        );
        if body.len() > MAX_LINE_BYTES {
            return Err(RenumberError::LineTooLong(was));
        }
        unresolved.extend(
            missing
                .into_iter()
                .map(|target| Unresolved { line, was, target }),
        );
        at += body.len() + 5;
        let link = u16::try_from(at).map_err(|_| RenumberError::TooBig)?;
        out.extend_from_slice(&link.to_le_bytes());
        out.extend_from_slice(&line.to_le_bytes());
        out.extend_from_slice(&body);
        out.push(0);
    }
    if at + 2 > 0x1_0000 {
        return Err(RenumberError::TooBig);
    }
    out.extend_from_slice(&[0, 0]);
    Ok(Renumbered {
        prg: out,
        lines: count,
        references,
        unresolved,
    })
}

/// One line's body with its line numbers looked up in `map`.
fn rewrite(
    body: &[u8],
    dialect: Dialect,
    load: u16,
    map: &std::collections::HashMap<u32, u16>,
    references: &mut usize,
    missing: &mut Vec<u32>,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 8);
    let spaces = |i: usize| body[i..].iter().take_while(|&&b| b == b' ').count();
    let (mut quoted, mut data) = (false, false);
    let mut i = 0;
    while i < body.len() {
        let b = body[i];
        out.push(b);
        i += 1;
        if b == b'"' {
            quoted = !quoted;
        }
        if quoted {
            continue;
        }
        if data {
            data = b != b':';
            continue;
        }
        let mut list = match b {
            REM => {
                out.extend_from_slice(&body[i..]);
                break;
            }
            DATA => {
                data = true;
                continue;
            }
            // A two-byte keyword: the second byte isn't a token of its own.
            0xCE | 0xFE if dialect == Dialect::V7 => {
                let second = body.get(i).copied();
                out.extend(second);
                i += usize::from(second.is_some());
                // COLLISION type,line
                if (b, second) != (0xFE, Some(0x17)) {
                    continue;
                }
                let comma = body[i..].iter().position(|&c| c == b',' || c == b':');
                match comma {
                    Some(n) if body[i + n] == b',' => {
                        out.extend_from_slice(&body[i..=i + n]);
                        i += n + 1;
                        Takes::Line
                    }
                    _ => continue,
                }
            }
            0x64 if dialect == Dialect::Simons => {
                let second = body.get(i).copied().filter(|n| (0x01..=0x7F).contains(n));
                out.extend(second);
                i += usize::from(second.is_some());
                // Simons' RESUME.
                if second != Some(0x39) {
                    continue;
                }
                Takes::Line
            }
            // GO TO
            GO if body.get(i + spaces(i)) == Some(&TO) => {
                let n = spaces(i) + 1;
                out.extend_from_slice(&body[i..i + n]);
                i += n;
                Takes::List
            }
            _ => match takes(dialect, load, b) {
                Some(t) => t,
                None => continue,
            },
        };
        // The numbers that follow.
        loop {
            let gap = spaces(i);
            let digits = body[i + gap..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            if digits == 0 {
                break;
            }
            out.extend_from_slice(&body[i..i + gap]);
            i += gap;
            let old = &body[i..i + digits];
            // Longer than any line number: not one, whatever it is.
            let target = std::str::from_utf8(old)
                .ok()
                .filter(|_| digits <= 9)
                .and_then(|s| s.parse::<u32>().ok());
            match target.and_then(|t| map.get(&t)) {
                Some(new) => {
                    out.extend_from_slice(new.to_string().as_bytes());
                    *references += 1;
                }
                None => {
                    out.extend_from_slice(old);
                    missing.push(target.unwrap_or(u32::MAX));
                }
            }
            i += digits;
            let gap = spaces(i);
            if list == Takes::List && body.get(i + gap) == Some(&b',') {
                out.extend_from_slice(&body[i..=i + gap]);
                i += gap + 1;
            } else {
                break;
            }
            list = Takes::List;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::{detokenize_as, tests::prg};
    use crate::tokenize::tokenize;

    /// Tokenize, renumber and list again.
    fn renumbered(text: &str, dialect: Dialect, start: u16, step: u16) -> String {
        let t = tokenize(text, dialect, None).unwrap();
        let r = renumber(&t.prg, dialect, start, step).unwrap();
        detokenize_as(&r.prg, dialect).unwrap().text
    }

    #[test]
    fn lines_and_the_jumps_to_them_get_new_numbers() {
        let text = "5 GOSUB 200:GOTO7\n7 IF A THEN 5\n200 ON A GOTO 5, 7 ,200:RETURN\n";
        assert_eq!(
            renumbered(text, Dialect::V2, 100, 10),
            "100 GOSUB 120:GOTO110\n110 IF A THEN 100\n120 ON A GOTO 100, 110 ,120:RETURN\n"
        );
    }

    #[test]
    fn go_to_run_and_then_goto_count() {
        let text = "1 GO TO 3\n2 RUN 1\n3 IF A THEN GOTO 2\n4 IFATHENGOSUB1:GOTO2\n";
        assert_eq!(
            renumbered(text, Dialect::V2, 10, 10),
            "10 GO TO 30\n20 RUN 10\n30 IF A THEN GOTO 20\n40 IFATHENGOSUB10:GOTO20\n"
        );
    }

    #[test]
    fn quotes_remarks_data_and_plain_numbers_are_left_alone() {
        let text = "1 PRINT \"GOTO 1\":A=1:POKE 1,1\n2 REM GOTO 1\n3 DATA GOTO 1,1:GOTO 1\n4 RESTORE:FOR I=1 TO 2:NEXT\n";
        assert_eq!(
            renumbered(text, Dialect::V2, 10, 5),
            "10 PRINT \"GOTO 1\":A=1:POKE 1,1\n15 REM GOTO 1\n20 DATA GOTO 1,1:GOTO 10\n25 RESTORE:FOR I=1 TO 2:NEXT\n"
        );
    }

    #[test]
    fn later_basics_have_more_statements_that_take_a_line() {
        let text = "1 TRAP 4:RESTORE 3\n2 IF A THEN 1:ELSE 3\n3 DATA 1\n4 RESUME 2\n";
        let new = "10 TRAP 40:RESTORE 30\n20 IF A THEN 10:ELSE 30\n30 DATA 1\n40 RESUME 20\n";
        assert_eq!(renumbered(text, Dialect::V35, 10, 10), new);
        assert_eq!(renumbered(text, Dialect::V7, 10, 10), new);
        let collide =
            "1 COLLISION 1,2:COLLISION 2:COLLISION 1 , 1:GOTO1\n2 SLEEP 1:BANK 15:RETURN\n";
        assert_eq!(
            renumbered(collide, Dialect::V7, 10, 10),
            "10 COLLISION 1,20:COLLISION 2:COLLISION 1 , 10:GOTO10\n20 SLEEP 1:BANK 15:RETURN\n"
        );
        // V2 has no RESTORE line: the number after it isn't one.
        let v2 = renumbered("1 RESTORE 1\n", Dialect::V2, 10, 10);
        assert_eq!(v2, "10 RESTORE 1\n");
    }

    #[test]
    fn a_jump_to_a_missing_line_is_left_and_reported() {
        let t = tokenize(
            "10 GOTO 20\n30 GOSUB 10:GOTO 99999999999\n",
            Dialect::V2,
            None,
        )
        .unwrap();
        let r = renumber(&t.prg, Dialect::V2, 1, 1).unwrap();
        let text = detokenize_as(&r.prg, Dialect::V2).unwrap().text;
        assert_eq!(text, "1 GOTO 20\n2 GOSUB 1:GOTO 99999999999\n");
        assert_eq!(r.references, 1);
        let found: Vec<_> = r
            .unresolved
            .iter()
            .map(|u| (u.line, u.was, u.target))
            .collect();
        assert_eq!(found, [(1, 10, 20), (2, 30, u32::MAX)]);
    }

    #[test]
    fn it_refuses_what_basic_couldn_t_hold() {
        let two = prg(0x0801, &[(1, b"\x80"), (2, b"\x80")]);
        assert_eq!(
            renumber(&two, Dialect::V2, 10, 0),
            Err(RenumberError::NoStep)
        );
        assert_eq!(
            renumber(&two, Dialect::V2, 63999, 1),
            Err(RenumberError::TooHigh(64000))
        );
        assert!(renumber(&two, Dialect::V2, 63998, 1).is_ok());
        assert_eq!(
            renumber(b"\x01", Dialect::V2, 1, 1),
            Err(RenumberError::NotBasic)
        );
        // A line filled with one-digit jumps: a digit more each won't fit.
        let mut body = vec![0x91, GOTO];
        body.extend(b"1,".repeat(126));
        body.push(b'1');
        assert_eq!(body.len(), 255);
        let long = prg(0x0801, &[(1, &body)]);
        assert!(renumber(&long, Dialect::V2, 9, 1).is_ok());
        assert_eq!(
            renumber(&long, Dialect::V2, 10, 1),
            Err(RenumberError::LineTooLong(1))
        );
    }

    #[test]
    fn links_are_rebuilt_and_what_follows_the_program_is_dropped() {
        let mut p = prg(0x0801, &[(10, b"\x89 20"), (20, b"\x89 10")]);
        p.extend_from_slice(&[0xA9, 0x00, 0x60]);
        let r = renumber(&p, Dialect::V2, 1000, 1000).unwrap();
        assert_eq!(
            r.prg,
            prg(0x0801, &[(1000, b"\x89 2000"), (2000, b"\x89 1000")])
        );
        assert_eq!((r.lines, r.references), (2, 2));
    }
}
