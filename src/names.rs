//! The usual names of addresses C64 programs use: the KERNAL's routines, its
//! vectors in RAM, and the registers of the VIC-II, the SID and the two CIAs.
//!
//! The KERNAL's routines are at the same addresses on the VIC-20, C16, Plus/4
//! and C128; the rest is the C64's (and mostly the C128's). The names are
//! those the C64 Programmer's Reference Guide and "Mapping the Commodore 64"
//! use.

/// The KERNAL's jump table.
const KERNAL: [(u16, &str); 39] = [
    (0xFF81, "CINT"),
    (0xFF84, "IOINIT"),
    (0xFF87, "RAMTAS"),
    (0xFF8A, "RESTOR"),
    (0xFF8D, "VECTOR"),
    (0xFF90, "SETMSG"),
    (0xFF93, "SECOND"),
    (0xFF96, "TKSA"),
    (0xFF99, "MEMTOP"),
    (0xFF9C, "MEMBOT"),
    (0xFF9F, "SCNKEY"),
    (0xFFA2, "SETTMO"),
    (0xFFA5, "ACPTR"),
    (0xFFA8, "CIOUT"),
    (0xFFAB, "UNTLK"),
    (0xFFAE, "UNLSN"),
    (0xFFB1, "LISTEN"),
    (0xFFB4, "TALK"),
    (0xFFB7, "READST"),
    (0xFFBA, "SETLFS"),
    (0xFFBD, "SETNAM"),
    (0xFFC0, "OPEN"),
    (0xFFC3, "CLOSE"),
    (0xFFC6, "CHKIN"),
    (0xFFC9, "CHKOUT"),
    (0xFFCC, "CLRCHN"),
    (0xFFCF, "CHRIN"),
    (0xFFD2, "CHROUT"),
    (0xFFD5, "LOAD"),
    (0xFFD8, "SAVE"),
    (0xFFDB, "SETTIM"),
    (0xFFDE, "RDTIM"),
    (0xFFE1, "STOP"),
    (0xFFE4, "GETIN"),
    (0xFFE7, "CLALL"),
    (0xFFEA, "UDTIM"),
    (0xFFED, "SCREEN"),
    (0xFFF0, "PLOT"),
    (0xFFF3, "IOBASE"),
];

/// The vectors from $0314, two bytes each.
#[rustfmt::skip]
const VECTORS: [&str; 16] = [
    "CINV", "CBINV", "NMINV", "IOPEN", "ICLOSE", "ICHKIN", "ICKOUT", "ICLRCH",
    "IBASIN", "IBSOUT", "ISTOP", "IGETIN", "ICLALL", "USRCMD", "ILOAD", "ISAVE",
];

/// The VIC-II's registers, from $D000.
#[rustfmt::skip]
const VIC: [&str; 47] = [
    "SP0X", "SP0Y", "SP1X", "SP1Y", "SP2X", "SP2Y", "SP3X", "SP3Y",
    "SP4X", "SP4Y", "SP5X", "SP5Y", "SP6X", "SP6Y", "SP7X", "SP7Y",
    "MSIGX", "SCROLY", "RASTER", "LPENX", "LPENY", "SPENA", "SCROLX", "YXPAND",
    "VMCSB", "VICIRQ", "IRQMSK", "SPBGPR", "SPMC", "XXPAND", "SPSPCL", "SPBGCL",
    "EXTCOL", "BGCOL0", "BGCOL1", "BGCOL2", "BGCOL3", "SPMC0", "SPMC1", "SP0COL",
    "SP1COL", "SP2COL", "SP3COL", "SP4COL", "SP5COL", "SP6COL", "SP7COL",
];

/// The SID's, from $D400.
#[rustfmt::skip]
const SID: [&str; 29] = [
    "FRELO1", "FREHI1", "PWLO1", "PWHI1", "VCREG1", "ATDCY1", "SUREL1", "FRELO2",
    "FREHI2", "PWLO2", "PWHI2", "VCREG2", "ATDCY2", "SUREL2", "FRELO3", "FREHI3",
    "PWLO3", "PWHI3", "VCREG3", "ATDCY3", "SUREL3", "CUTLO", "CUTHI", "RESON",
    "SIGVOL", "POTX", "POTY", "RANDOM", "ENV3",
];

/// The first CIA's, from $DC00.
#[rustfmt::skip]
const CIA1: [&str; 16] = [
    "CIAPRA", "CIAPRB", "CIDDRA", "CIDDRB", "TIMALO", "TIMAHI", "TIMBLO", "TIMBHI",
    "TODTEN", "TODSEC", "TODMIN", "TODHRS", "CIASDR", "CIAICR", "CIACRA", "CIACRB",
];

/// The second CIA's, from $DD00.
#[rustfmt::skip]
const CIA2: [&str; 16] = [
    "CI2PRA", "CI2PRB", "C2DDRA", "C2DDRB", "TI2ALO", "TI2AHI", "TI2BLO", "TI2BHI",
    "TO2TEN", "TO2SEC", "TO2MIN", "TO2HRS", "CI2SDR", "CI2ICR", "CI2CRA", "CI2CRB",
];

/// The name at or just below `addr`, and where that is: $0315 is the second
/// byte of the vector at $0314.
pub fn named(addr: u16) -> Option<(&'static str, u16)> {
    let register = |table: &'static [&'static str], first: u16| {
        let name = table.get(usize::from(addr.checked_sub(first)?))?;
        Some((*name, addr))
    };
    match addr {
        0x0314..=0x0333 => {
            let i = (addr - 0x0314) / 2;
            Some((VECTORS[usize::from(i)], 0x0314 + 2 * i))
        }
        0xD000..=0xD02E => register(&VIC, 0xD000),
        0xD400..=0xD41C => register(&SID, 0xD400),
        0xDC00..=0xDC0F => register(&CIA1, 0xDC00),
        0xDD00..=0xDD0F => register(&CIA2, 0xDD00),
        _ => KERNAL
            .iter()
            .find(|(a, _)| *a == addr)
            .map(|&(a, name)| (name, a)),
    }
}

/// What to write for `addr`: `CHROUT`, or `CINV+1`.
pub fn name_of(addr: u16) -> Option<String> {
    let (name, at) = named(addr)?;
    Some(match addr - at {
        0 => name.to_string(),
        n => format!("{name}+{n}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_have_their_usual_names() {
        for (addr, name) in [
            (0xFFD2, "CHROUT"),
            (0xFFE4, "GETIN"),
            (0x0314, "CINV"),
            (0x0315, "CINV+1"),
            (0x0332, "ISAVE"),
            (0xD000, "SP0X"),
            (0xD00F, "SP7Y"),
            (0xD011, "SCROLY"),
            (0xD012, "RASTER"),
            (0xD015, "SPENA"),
            (0xD018, "VMCSB"),
            (0xD019, "VICIRQ"),
            (0xD020, "EXTCOL"),
            (0xD021, "BGCOL0"),
            (0xD027, "SP0COL"),
            (0xD02E, "SP7COL"),
            (0xD404, "VCREG1"),
            (0xD40E, "FRELO3"),
            (0xD418, "SIGVOL"),
            (0xD41B, "RANDOM"),
            (0xDC0D, "CIAICR"),
            (0xDD00, "CI2PRA"),
        ] {
            assert_eq!(name_of(addr).as_deref(), Some(name), "{addr:04X}");
        }
        for addr in [0xFFD3, 0xD02F, 0xD41D, 0x0334, 0x0313, 0xDC10, 0] {
            assert_eq!(name_of(addr), None, "{addr:04X}");
        }
    }

    #[test]
    fn no_name_is_used_twice_or_looks_like_a_label() {
        let mut seen = std::collections::BTreeMap::new();
        for (name, at) in (0..=0xFFFF).filter_map(named) {
            assert_eq!(*seen.entry(name).or_insert(at), at, "{name}");
            let hex = name.len() == 5 && name[1..].bytes().all(|b| b.is_ascii_hexdigit());
            assert!(!(name.starts_with('L') && hex), "{name}");
        }
        assert_eq!(seen.len(), 39 + 16 + 47 + 29 + 16 + 16);
    }
}
