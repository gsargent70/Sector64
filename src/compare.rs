//! Comparing two file listings: which files the two have in common, which
//! of those match byte for byte, and which are on only one side.
//!
//! It works on listings rather than disks, so a disk can be compared with
//! an archive or a T64 as easily as with another disk. Files are paired by
//! name. When a name appears more than once on a side, the first copy on
//! the left pairs with the first on the right, the second with the second,
//! and so on.

use std::collections::HashMap;
use std::fmt;

/// One file in a listing.
#[derive(Clone, Copy, Debug)]
pub struct Item<'a> {
    pub name: &'a str,
    /// The file type's mnemonic (`prg`, `seq`, …), or empty when the format
    /// doesn't record one (LHA, Wraptor); it then matches any type.
    pub kind: &'a str,
    /// The file's bytes, or `None` if they couldn't be read.
    pub data: Option<&'a [u8]>,
}

/// How a paired file differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Diff {
    /// The file types differ (e.g. PRG on one side, SEQ on the other).
    pub kind: bool,
    /// The offset of the first byte that differs, `None` when the bytes are
    /// the same (only the type differs). When one file is a prefix of the
    /// other, it's the shorter one's length.
    pub first: Option<usize>,
}

/// What a row of the comparison found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// On both sides, same type and same bytes.
    Same,
    /// On both sides, but different.
    Differs(Diff),
    /// On both sides, but one or both couldn't be read.
    Unreadable,
    /// Only on the left.
    OnlyLeft,
    /// Only on the right.
    OnlyRight,
}

impl Status {
    /// A one-character mark for listings: `=` same, `*` different, `?`
    /// unreadable, `<` only on the left, `>` only on the right.
    pub fn mark(&self) -> &'static str {
        match self {
            Status::Same => "=",
            Status::Differs(_) => "*",
            Status::Unreadable => "?",
            Status::OnlyLeft => "<",
            Status::OnlyRight => ">",
        }
    }

    /// What was found, in words, given each side's file type (e.g. `type
    /// PRG / SEQ; differs from byte 2`).
    pub fn describe(&self, kinds: [Option<&str>; 2]) -> String {
        match self {
            Status::Same => "same".into(),
            Status::Differs(d) => {
                let mut notes = Vec::new();
                if d.kind {
                    let k = |k: Option<&str>| k.unwrap_or("?").to_uppercase();
                    notes.push(format!("type {} / {}", k(kinds[0]), k(kinds[1])));
                }
                if let Some(at) = d.first {
                    notes.push(format!("differs from byte {at}"));
                }
                notes.join("; ")
            }
            Status::Unreadable => "can't be read to compare".into(),
            Status::OnlyLeft => "only on the left".into(),
            Status::OnlyRight => "only on the right".into(),
        }
    }
}

/// One file name's result: its index in each listing, if present there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub left: Option<usize>,
    pub right: Option<usize>,
    pub status: Status,
}

/// How many rows of each kind a comparison has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub same: usize,
    pub differ: usize,
    pub unreadable: usize,
    pub only_left: usize,
    pub only_right: usize,
}

impl Summary {
    /// Whether the two listings hold exactly the same files.
    pub fn identical(&self) -> bool {
        self.differ + self.unreadable + self.only_left + self.only_right == 0
    }
}

/// A summary line, e.g. `2 differ, 1 only on the left, 14 the same`.
impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.identical() {
            return write!(
                f,
                "Identical: the same {} file(s) on both sides, byte for byte.",
                self.same
            );
        }
        let parts = [
            (self.differ, "differ"),
            (self.only_left, "only on the left"),
            (self.only_right, "only on the right"),
            (self.unreadable, "can't be read"),
            (self.same, "the same"),
        ];
        let parts: Vec<_> = parts
            .iter()
            .filter(|(n, _)| *n > 0)
            .map(|(n, what)| format!("{n} {what}"))
            .collect();
        f.write_str(&parts.join(", "))
    }
}

/// Compare two listings. The rows follow the left listing's order, with the
/// files only on the right after them in the right listing's order.
pub fn compare(left: &[Item], right: &[Item]) -> Vec<Row> {
    // Each name's right-hand indices, in order, consumed as left copies pair
    // with them.
    let mut by_name: HashMap<&str, std::collections::VecDeque<usize>> = HashMap::new();
    for (i, item) in right.iter().enumerate() {
        by_name.entry(item.name).or_default().push_back(i);
    }
    let mut paired = vec![false; right.len()];
    let mut rows = Vec::with_capacity(left.len().max(right.len()));
    for (li, l) in left.iter().enumerate() {
        let ri = by_name.get_mut(l.name).and_then(|q| q.pop_front());
        let status = match ri {
            None => Status::OnlyLeft,
            Some(ri) => {
                paired[ri] = true;
                pair_status(l, &right[ri])
            }
        };
        rows.push(Row {
            name: l.name.to_string(),
            left: Some(li),
            right: ri,
            status,
        });
    }
    for (ri, r) in right.iter().enumerate() {
        if !paired[ri] {
            rows.push(Row {
                name: r.name.to_string(),
                left: None,
                right: Some(ri),
                status: Status::OnlyRight,
            });
        }
    }
    rows
}

fn pair_status(l: &Item, r: &Item) -> Status {
    let (Some(a), Some(b)) = (l.data, r.data) else {
        return Status::Unreadable;
    };
    let first = a
        .iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .or_else(|| (a.len() != b.len()).then(|| a.len().min(b.len())));
    let typed = !l.kind.is_empty() && !r.kind.is_empty();
    let kind = typed && !l.kind.eq_ignore_ascii_case(r.kind);
    if first.is_none() && !kind {
        Status::Same
    } else {
        Status::Differs(Diff { kind, first })
    }
}

/// Count the rows of each kind.
pub fn summarize(rows: &[Row]) -> Summary {
    let mut s = Summary::default();
    for r in rows {
        match r.status {
            Status::Same => s.same += 1,
            Status::Differs(_) => s.differ += 1,
            Status::Unreadable => s.unreadable += 1,
            Status::OnlyLeft => s.only_left += 1,
            Status::OnlyRight => s.only_right += 1,
        }
    }
    s
}

/// One 16-byte row of a hex diff: each side's bytes at `offset`, `None`
/// past the end of that side's file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HexRow {
    pub offset: usize,
    pub left: [Option<u8>; 16],
    pub right: [Option<u8>; 16],
}

impl HexRow {
    /// Whether byte `i` of the row differs between the sides (one side
    /// having it and the other not counts).
    pub fn differs(&self, i: usize) -> bool {
        self.left[i] != self.right[i]
    }

    /// Whether any byte of the row differs.
    pub fn changed(&self) -> bool {
        (0..16).any(|i| self.differs(i))
    }
}

/// A piece of a hex diff: a row to show, or rows left out because they
/// match and are far from any difference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HexPiece {
    Row(HexRow),
    /// `rows` matching rows starting at `offset`.
    Same {
        offset: usize,
        rows: usize,
    },
}

/// Two files side by side, 16 bytes a row: every row that differs, with
/// `context` matching rows around it, and each run of matching rows
/// further away as one [`HexPiece::Same`]. Two identical files give one
/// `Same` piece (none if both are empty).
pub fn hex_diff(left: &[u8], right: &[u8], context: usize) -> Vec<HexPiece> {
    let rows = left.len().max(right.len()).div_ceil(16);
    let row = |r: usize| {
        let at = |d: &[u8], i: usize| d.get(r * 16 + i).copied();
        HexRow {
            offset: r * 16,
            left: std::array::from_fn(|i| at(left, i)),
            right: std::array::from_fn(|i| at(right, i)),
        }
    };
    let changed: Vec<bool> = (0..rows).map(|r| row(r).changed()).collect();
    // A row is shown when a changed row is within `context` of it.
    let mut shown = vec![false; rows];
    for (r, _) in changed.iter().enumerate().filter(|(_, &c)| c) {
        let lo = r.saturating_sub(context);
        let hi = (r + context).min(rows - 1);
        shown[lo..=hi].iter_mut().for_each(|s| *s = true);
    }
    let mut out = Vec::new();
    let mut r = 0;
    while r < rows {
        if shown[r] {
            out.push(HexPiece::Row(row(r)));
            r += 1;
        } else {
            let start = r;
            while r < rows && !shown[r] {
                r += 1;
            }
            out.push(HexPiece::Same {
                offset: start * 16,
                rows: r - start,
            });
        }
    }
    out
}

/// How many byte positions differ between two files, counting each byte
/// one has past the other's end.
pub fn bytes_differing(left: &[u8], right: &[u8]) -> usize {
    let common = left.iter().zip(right).filter(|(a, b)| a != b).count();
    common + left.len().abs_diff(right.len())
}

/// A hex diff as text, for a terminal: each row as `OFFSET  left hex |
/// right hex`, a line of `^^` under the bytes that differ, and each run
/// of matching rows left out as `… N matching bytes from OFFSET`.
pub fn hex_diff_text(pieces: &[HexPiece]) -> String {
    let side = |bytes: &[Option<u8>; 16]| {
        let mut s = String::new();
        for (i, b) in bytes.iter().enumerate() {
            if i == 8 {
                s.push(' ');
            }
            match b {
                Some(b) => s.push_str(&format!("{b:02X} ")),
                None => s.push_str("   "),
            }
        }
        s
    };
    let marks = |row: &HexRow| {
        let mut s = String::new();
        for i in 0..16 {
            if i == 8 {
                s.push(' ');
            }
            s.push_str(if row.differs(i) { "^^ " } else { "   " });
        }
        s
    };
    let mut out = String::new();
    for p in pieces {
        match p {
            HexPiece::Row(row) => {
                let line = format!(
                    "{:06X}  {}| {}",
                    row.offset,
                    side(&row.left),
                    side(&row.right)
                );
                out.push_str(line.trim_end());
                out.push('\n');
                let m = format!("        {}| {}", marks(row), marks(row));
                if row.changed() {
                    out.push_str(m.trim_end());
                    out.push('\n');
                }
            }
            HexPiece::Same { rows, offset } => {
                out.push_str(&format!(
                    "        … {} matching bytes from {offset:06X}\n",
                    rows * 16
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item<'a>(name: &'a str, kind: &'a str, data: &'a [u8]) -> Item<'a> {
        Item {
            name,
            kind,
            data: Some(data),
        }
    }

    #[test]
    fn pairs_by_name_and_reports_each_kind_of_difference() {
        let left = [
            item("SAME", "prg", b"abc"),
            item("EDITED", "prg", b"abcd"),
            item("LONGER", "seq", b"ab"),
            item("RETYPED", "prg", b"xy"),
            item("GONE", "prg", b"1"),
        ];
        let right = [
            item("NEW", "usr", b"2"),
            item("RETYPED", "seq", b"xy"),
            item("LONGER", "seq", b"abc"),
            item("EDITED", "prg", b"abXd"),
            item("SAME", "PRG", b"abc"),
        ];
        let rows = compare(&left, &right);
        let got: Vec<_> = rows
            .iter()
            .map(|r| (r.name.as_str(), r.left, r.right, r.status))
            .collect();
        let differs = |kind, first| Status::Differs(Diff { kind, first });
        assert_eq!(
            got,
            [
                ("SAME", Some(0), Some(4), Status::Same),
                ("EDITED", Some(1), Some(3), differs(false, Some(2))),
                ("LONGER", Some(2), Some(2), differs(false, Some(2))),
                ("RETYPED", Some(3), Some(1), differs(true, None)),
                ("GONE", Some(4), None, Status::OnlyLeft),
                ("NEW", None, Some(0), Status::OnlyRight),
            ]
        );
        let s = summarize(&rows);
        assert_eq!(
            s,
            Summary {
                same: 1,
                differ: 3,
                unreadable: 0,
                only_left: 1,
                only_right: 1
            }
        );
        assert!(!s.identical());
    }

    #[test]
    fn repeated_names_pair_in_order_and_unreadable_files_are_flagged() {
        let bad = Item {
            name: "BAD",
            kind: "prg",
            data: None,
        };
        let left = [item("DUP", "prg", b"1"), item("DUP", "prg", b"2"), bad];
        let right = [item("DUP", "prg", b"1"), item("BAD", "prg", b"x")];
        let rows = compare(&left, &right);
        assert_eq!(rows[0].status, Status::Same);
        assert_eq!((rows[1].right, rows[1].status), (None, Status::OnlyLeft));
        assert_eq!(rows[2].status, Status::Unreadable);
        assert_eq!(rows.len(), 3);
    }

    #[test]
    fn a_format_without_types_matches_any_type() {
        let status = |l, r| compare(&[item("A", l, b"1")], &[item("A", r, b"1")])[0].status;
        assert_eq!(status("", "seq"), Status::Same);
        assert_eq!(status("prg", ""), Status::Same);
        assert_ne!(status("prg", "seq"), Status::Same);
    }

    fn rows(pieces: &[HexPiece]) -> Vec<String> {
        pieces
            .iter()
            .map(|p| match p {
                HexPiece::Row(r) => format!("{:X}{}", r.offset, if r.changed() { "*" } else { "" }),
                HexPiece::Same { offset, rows } => format!("{offset:X}+{rows}"),
            })
            .collect()
    }

    #[test]
    fn a_hex_diff_shows_the_changed_rows_with_context() {
        let a: Vec<u8> = (0..=255).collect();
        let mut b = a.clone();
        b[0x45] = 0;
        b[0x46] = 0;
        b[0xF0] ^= 1;
        let d = hex_diff(&a, &b, 1);
        assert_eq!(rows(&d), ["0+3", "30", "40*", "50", "60+8", "E0", "F0*"]);
        let HexPiece::Row(r) = &d[2] else { panic!() };
        let changed: Vec<usize> = (0..16).filter(|&i| r.differs(i)).collect();
        assert_eq!(changed, [5, 6]);
        assert_eq!(bytes_differing(&a, &b), 3);
    }

    #[test]
    fn a_hex_diff_of_files_of_different_lengths_marks_the_extra_bytes() {
        let a = [1u8; 20];
        let b = [1u8; 40];
        let d = hex_diff(&a, &b, 0);
        assert_eq!(rows(&d), ["0+1", "10*", "20*"]);
        let HexPiece::Row(r) = &d[1] else { panic!() };
        assert_eq!(r.left[3], Some(1));
        assert_eq!(r.left[4], None);
        assert!(!r.differs(3) && r.differs(4));
        assert_eq!(bytes_differing(&a, &b), 20);
        // The same files: one matching run; empty files: nothing.
        assert_eq!(rows(&hex_diff(&a, &a, 2)), ["0+2"]);
        assert!(hex_diff(&[], &[], 2).is_empty());
    }

    #[test]
    fn a_hex_diff_as_text_marks_the_changed_bytes() {
        let a = [0u8; 48];
        let mut b = a;
        b[0x29] = 0xAB;
        let text = hex_diff_text(&hex_diff(&a, &b, 0));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "        … 32 matching bytes from 000000");
        assert!(lines[1].starts_with("000020  00 00 00 00 00 00 00 00  00 00 00"));
        assert!(lines[1].contains("| 00 00 00 00 00 00 00 00  00 AB"));
        let at = lines[1].find("AB").unwrap();
        assert_eq!(&lines[2][at..at + 2], "^^");
        assert_eq!(lines.len(), 3);
    }

    #[test]
    fn identical_listings() {
        let a = [item("A", "prg", b"1"), item("B", "seq", b"")];
        let s = summarize(&compare(&a, &a));
        assert!(s.identical() && s.same == 2);
        assert!(summarize(&compare(&[], &[])).identical());
    }
}
