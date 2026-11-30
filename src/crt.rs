//! Reader for **CRT** cartridge images, the format VICE and other
//! emulators use for cartridges.
//!
//! Written from the documented layout:
//! - a header: a 16-byte signature naming the machine (`C64 CARTRIDGE`, or
//!   C128, CBM-II, VIC-20 or Plus/4), the header's length, the format
//!   version, the hardware type (which cartridge board it is: plain ROM,
//!   Ocean, EasyFlash and so on, each with its own way of switching banks),
//!   the EXROM and GAME lines the cartridge pulls (which decide where a C64
//!   maps it), a hardware revision, and a 32-character name;
//! - then **CHIP** packets, one per ROM (or RAM, Flash or EEPROM) chip or
//!   bank: its type, bank number, load address and size, then its bytes.
//!
//! Numbers in a CRT are big-endian. Every field access is bounds-checked;
//! a packet that's cut short or doesn't add up ends the list with a note.
//! Checked against VICE's `cartconv` (tests/cartconv_crt.rs).

use crate::error::{Error, Result};

/// The machines a CRT can be for, by signature.
const MACHINES: [(&[u8; 16], &str); 5] = [
    (b"C64 CARTRIDGE   ", "C64"),
    (b"C128 CARTRIDGE  ", "C128"),
    (b"CBM2 CARTRIDGE  ", "CBM-II"),
    (b"VIC20 CARTRIDGE ", "VIC-20"),
    (b"PLUS4 CARTRIDGE ", "Plus/4"),
];

/// One CHIP packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    /// 0 ROM, 1 RAM, 2 Flash, 3 EEPROM.
    pub kind: u16,
    pub bank: u16,
    /// Where the machine sees it.
    pub load: u16,
    pub data: Vec<u8>,
}

impl Chip {
    /// The chip type as a word.
    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            0 => "ROM",
            1 => "RAM",
            2 => "Flash",
            3 => "EEPROM",
            _ => "unknown",
        }
    }
}

/// A parsed CRT image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crt {
    /// `C64`, `C128`, `CBM-II`, `VIC-20` or `Plus/4`.
    pub machine: &'static str,
    /// Format version (major, minor).
    pub version: (u8, u8),
    /// The hardware type ID (see [`hardware_name`]).
    pub hardware: u16,
    /// The hardware revision (format 1.1 and later; 0 otherwise).
    pub revision: u8,
    /// The EXROM and GAME lines (0 = pulled low, active).
    pub exrom: u8,
    pub game: u8,
    /// The cartridge's name, as text.
    pub name: String,
    pub chips: Vec<Chip>,
    /// Problems found (a damaged packet, bytes left over).
    pub notes: Vec<String>,
}

fn be16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Whether bytes start like a CRT image.
pub fn is_crt(bytes: &[u8]) -> bool {
    MACHINES.iter().any(|(sig, _)| bytes.starts_with(*sig))
}

/// Parse a CRT image.
pub fn parse_crt(bytes: &[u8]) -> Result<Crt> {
    let machine = MACHINES
        .iter()
        .find(|(sig, _)| bytes.starts_with(*sig))
        .map(|(_, m)| *m)
        .ok_or(Error::InvalidContainer)?;
    if bytes.len() < 0x40 {
        return Err(Error::InvalidContainer);
    }
    let header_len = be32(bytes, 0x10).ok_or(Error::InvalidContainer)? as usize;
    let name: String = bytes[0x20..0x40]
        .iter()
        .take_while(|&&b| b != 0)
        .map(|&b| {
            if (0x20..0x7F).contains(&b) {
                b as char
            } else {
                '?'
            }
        })
        .collect();
    let mut crt = Crt {
        machine,
        version: (bytes[0x14], bytes[0x15]),
        hardware: be16(bytes, 0x16).unwrap_or(0),
        revision: if (bytes[0x14], bytes[0x15]) >= (1, 1) {
            bytes[0x1A]
        } else {
            0
        },
        exrom: bytes[0x18],
        game: bytes[0x19],
        name: name.trim_end().to_string(),
        chips: Vec::new(),
        notes: Vec::new(),
    };
    // Some images give a header length of 0x20 (the field's older
    // meaning); the packets still start after the name.
    let mut at = header_len.max(0x40);
    while at < bytes.len() {
        if bytes.get(at..at + 4) != Some(b"CHIP") {
            crt.notes.push(format!(
                "{} byte(s) at ${at:06X} aren't a CHIP packet",
                bytes.len() - at
            ));
            break;
        }
        let (Some(len), Some(kind), Some(bank), Some(load), Some(size)) = (
            be32(bytes, at + 4),
            be16(bytes, at + 8),
            be16(bytes, at + 10),
            be16(bytes, at + 12),
            be16(bytes, at + 14),
        ) else {
            crt.notes
                .push(format!("the CHIP packet at ${at:06X} is cut short"));
            break;
        };
        let (len, size) = (len as usize, usize::from(size));
        let Some(data) = bytes.get(at + 16..at + 16 + size) else {
            crt.notes.push(format!(
                "the CHIP packet at ${at:06X} (bank {bank}) is cut short: {size} bytes \
                 promised, {} there",
                bytes.len().saturating_sub(at + 16)
            ));
            break;
        };
        if len < 16 + size {
            crt.notes.push(format!(
                "the CHIP packet at ${at:06X} (bank {bank}) is shorter ({len} bytes) than \
                 its data"
            ));
            break;
        }
        crt.chips.push(Chip {
            kind,
            bank,
            load,
            data: data.to_vec(),
        });
        at += len;
    }
    Ok(crt)
}

impl Crt {
    /// The hardware type's name.
    pub fn hardware_name(&self) -> &'static str {
        hardware_name(self.machine, self.hardware)
    }

    /// How a C64 maps the cartridge, from its EXROM and GAME lines.
    pub fn mode(&self) -> Option<&'static str> {
        if self.machine != "C64" {
            return None;
        }
        Some(match (self.exrom != 0, self.game != 0) {
            (false, false) => "16K game",
            (false, true) => "8K game",
            (true, false) => "Ultimax",
            (true, true) => "off at start",
        })
    }

    /// All the chips' bytes, in the order they're stored.
    pub fn total_size(&self) -> usize {
        self.chips.iter().map(|c| c.data.len()).sum()
    }
}

/// A readable account of a CRT, for the preview.
pub fn describe(crt: &Crt) -> String {
    let mut s = String::new();
    let name = if crt.name.is_empty() {
        "(none)".to_string()
    } else {
        format!("\"{}\"", crt.name)
    };
    s += &format!("Cartridge: {name}\n");
    s += &format!(
        "Machine:   {} (CRT version {}.{})\n",
        crt.machine, crt.version.0, crt.version.1
    );
    s += &format!("Hardware:  {} (ID {}", crt.hardware_name(), crt.hardware);
    if crt.revision != 0 {
        s += &format!(", revision {}", crt.revision);
    }
    s += ")\n";
    if let Some(mode) = crt.mode() {
        s += &format!(
            "Mode:      {mode} (EXROM {}, GAME {})\n",
            crt.exrom, crt.game
        );
    }
    let total = crt.total_size();
    let size = if total.is_multiple_of(1024) {
        format!("{} KiB", total / 1024)
    } else {
        format!("{total} bytes")
    };
    s += &format!("Chips:     {}, {size} in all\n\n", crt.chips.len());
    s += "bank  type     load   size\n";
    for c in &crt.chips {
        s += &format!(
            "{:>4}  {:<6}  ${:04X}  ${:04X}\n",
            c.bank,
            c.kind_name(),
            c.load,
            c.data.len()
        );
    }
    for n in &crt.notes {
        s += &format!("\nNote: {n}");
    }
    s
}

/// The name of a cartridge hardware type, by machine and ID: the types
/// VICE's `cartconv --types` lists. `unknown` otherwise.
pub fn hardware_name(machine: &str, id: u16) -> &'static str {
    match machine {
        "C64" => c64_hardware(id),
        "C128" => match id {
            0 => "Generic cartridge",
            1 => "Warp Speed 128",
            2 => "Partner 128",
            3 => "Comal 80 (C128)",
            4 => "Magic Desk 128",
            5 => "GMod2-C128",
            _ => "unknown",
        },
        "VIC-20" => match id {
            0 => "Generic cartridge",
            1 => "Mega-Cart",
            2 => "Behr Bonz",
            4 => "UltiMem",
            5 => "Final Expansion",
            6 => "Rabbit Tape",
            7 => "Super Expander",
            8 => "Mikro Assembler",
            10 => "Minimon",
            _ => "unknown",
        },
        _ if id == 0 => "Generic cartridge",
        _ => "unknown",
    }
}

fn c64_hardware(id: u16) -> &'static str {
    match id {
        0 => "Generic cartridge",
        1 => "Action Replay V5",
        2 => "KCS Power Cartridge",
        3 => "The Final Cartridge III",
        4 => "Simons' BASIC",
        5 => "Ocean",
        6 => "Expert Cartridge",
        7 => "Fun Play",
        8 => "Super Games",
        9 => "Atomic Power",
        10 => "Epyx FastLoad",
        11 => "Westermann Learning",
        12 => "REX Utility",
        13 => "The Final Cartridge",
        14 => "Magic Formel",
        15 => "C64 Games System",
        16 => "Warp Speed",
        17 => "Dinamic",
        18 => "Zaxxon",
        19 => "Magic Desk",
        20 => "Super Snapshot V5",
        21 => "Comal 80",
        22 => "Structured BASIC",
        23 => "ROSS",
        24 => "Dela EP64",
        25 => "Dela EP7x8",
        26 => "Dela EP256",
        27 => "REX 256K EPROM",
        28 => "Mikro Assembler",
        29 => "Final Cartridge Plus",
        30 => "Action Replay MK4",
        31 => "Stardos",
        32 => "EasyFlash",
        34 => "Capture",
        35 => "Action Replay MK3",
        36 => "Retro Replay",
        37 => "MMC64",
        38 => "MMC Replay",
        39 => "IDE64",
        40 => "Super Snapshot V4",
        41 => "IEEE-488 Interface",
        42 => "Game Killer",
        43 => "Prophet64",
        44 => "EXOS",
        45 => "Freeze Frame",
        46 => "Freeze Machine",
        47 => "Snapshot 64",
        48 => "Super Explode V5.0",
        49 => "Magic Voice",
        50 => "Action Replay MK2",
        51 => "MACH 5",
        52 => "Diashow-Maker",
        53 => "Pagefox",
        54 => "Kingsoft",
        55 => "Silverrock 128K",
        56 => "Formel 64",
        57 => "RGCD",
        58 => "RR-Net MK3",
        59 => "Easy Calc Result",
        60 => "GMod2",
        61 => "MAX Basic",
        62 => "GMod3",
        63 => "ZIPP-CODE 48",
        64 => "Blackbox V8",
        65 => "Blackbox V3",
        66 => "Blackbox V4",
        67 => "REX RAM-Floppy",
        68 => "BIS-Plus",
        69 => "SD-BOX",
        70 => "MultiMAX",
        71 => "Blackbox V9",
        72 => "Lt. Kernal Host Adaptor",
        73 => "RAMLink",
        74 => "Drean",
        75 => "IEEE Flash! 64",
        76 => "HES Turtle Graphics II",
        77 => "Freeze Frame MK2",
        78 => "Partner 64",
        79 => "Hyper-BASIC",
        80 => "Universal Cartridge 1",
        81 => "Universal Cartridge 1.5",
        82 => "Universal Cartridge 2",
        83 => "BMP Data Turbo 2000",
        84 => "Profi-DOS",
        85 => "Magic Desk 16K",
        86 => "PTV Megabyter",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A CRT built from the documented layout.
    fn build(hw: u16, exrom: u8, game: u8, name: &str, chips: &[(u16, u16, &[u8])]) -> Vec<u8> {
        let mut b = b"C64 CARTRIDGE   ".to_vec();
        b.extend(0x40u32.to_be_bytes());
        b.extend([1, 0]);
        b.extend(hw.to_be_bytes());
        b.extend([exrom, game, 0, 0, 0, 0, 0, 0]);
        let mut n = name.as_bytes().to_vec();
        n.resize(32, 0);
        b.extend(n);
        for &(bank, load, data) in chips {
            b.extend(b"CHIP");
            b.extend((16 + data.len() as u32).to_be_bytes());
            b.extend(0u16.to_be_bytes());
            b.extend(bank.to_be_bytes());
            b.extend(load.to_be_bytes());
            b.extend((data.len() as u16).to_be_bytes());
            b.extend(data);
        }
        b
    }

    #[test]
    fn header_and_chips() {
        let lo = [1u8; 0x2000];
        let hi = [2u8; 0x2000];
        let crt = parse_crt(&build(
            5,
            0,
            0,
            "OCEAN",
            &[(0, 0x8000, &lo), (1, 0xA000, &hi)],
        ))
        .unwrap();
        assert_eq!(crt.machine, "C64");
        assert_eq!((crt.hardware, crt.hardware_name()), (5, "Ocean"));
        assert_eq!(crt.mode(), Some("16K game"));
        assert_eq!(crt.name, "OCEAN");
        assert_eq!(crt.chips.len(), 2);
        assert_eq!((crt.chips[1].bank, crt.chips[1].load), (1, 0xA000));
        assert_eq!(crt.chips[1].data, hi);
        assert!(crt.notes.is_empty());
        let text = describe(&crt);
        assert!(text.contains("Hardware:  Ocean (ID 5)"), "{text}");
        assert!(text.contains("Chips:     2, 16 KiB in all"), "{text}");
        assert!(text.contains("   1  ROM     $A000  $2000"), "{text}");
    }

    #[test]
    fn damage_is_noted_not_fatal() {
        let data = [7u8; 100];
        let mut b = build(0, 0, 1, "", &[(0, 0x8000, &data)]);
        b.truncate(b.len() - 10);
        let crt = parse_crt(&b).unwrap();
        assert!(crt.chips.is_empty());
        assert!(crt.notes[0].contains("cut short"), "{:?}", crt.notes);
        assert_eq!(crt.mode(), Some("8K game"));
        b.extend(b"JUNKJUNKJUNK");
        let mut ok = build(0, 0, 1, "X", &[(0, 0x8000, &data)]);
        ok.extend(b"JUNK");
        let crt = parse_crt(&ok).unwrap();
        assert_eq!(crt.chips.len(), 1);
        assert!(crt.notes[0].contains("aren't a CHIP packet"));
        assert!(parse_crt(b"C64 CARTRIDGE   short").is_err());
        assert!(parse_crt(&[0; 100]).is_err());
    }

    #[test]
    fn random_bytes_after_a_header_never_panic() {
        let mut x = 0x1234_5678u32;
        for n in 0..2000 {
            let mut b = build(n as u16 % 90, 1, 1, "FUZZ", &[]);
            for _ in 0..(n % 300) {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                b.push(x as u8);
            }
            if n % 3 == 0 {
                b.extend(b"CHIP");
                b.extend((x % 70000).to_be_bytes());
            }
            let _ = parse_crt(&b).map(|c| describe(&c));
        }
    }
}
