//! Copies disk images to a folder (or an SD card) for a device that plays
//! them on a C64: **SD2IEC**, **Pi1541** or **Kung Fu Flash**. What the
//! device takes is copied as it is; anything else Sector64 reads is made
//! into a disk image the device takes; and the names are ones it can show
//! and load by.
//!
//! What each takes is from its own documentation:
//!
//! - SD2IEC: D64 (35 tracks), D71 and D81 without error information, PRG and
//!   the PC64 files (P00...). A name over 16 characters is shown as its
//!   `ABCDEF~1` short one.
//! - Pi1541: D64, D81, G64, NIB, NBZ, and PRG from its browser. Images go in
//!   the card's `1541` folder. The C64 sends the first 16 characters of a
//!   name, so those have to differ.
//! - Kung Fu Flash: CRT, D64, D71, D81, T64, PRG, P00.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::anyfile::{collectable, load_bytes, walk, Loaded};
use crate::convert::{convert_disk, convert_files, Converted, Target};
use crate::geometry::Geometry;
use crate::listing::{opens, zipcode_parts};
use crate::Disk;

/// A device images can be exported for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Sd2iec,
    Pi1541,
    KungFuFlash,
}

/// The longest name an SD2IEC shows, and the part of one a Pi1541 compares.
const CBM_NAME: usize = 16;
/// A file bigger than this holds nothing for a C64.
const BIGGEST: u64 = 64 * 1024 * 1024;

impl Device {
    pub const ALL: [Device; 3] = [Device::Sd2iec, Device::Pi1541, Device::KungFuFlash];

    /// Its name, as its makers write it.
    pub fn name(self) -> &'static str {
        match self {
            Device::Sd2iec => "SD2IEC",
            Device::Pi1541 => "Pi1541",
            Device::KungFuFlash => "Kung Fu Flash",
        }
    }

    /// The name used in commands and settings.
    pub fn key(self) -> &'static str {
        match self {
            Device::Sd2iec => "sd2iec",
            Device::Pi1541 => "pi1541",
            Device::KungFuFlash => "kungfuflash",
        }
    }

    pub fn from_key(key: &str) -> Option<Device> {
        Device::ALL
            .into_iter()
            .find(|d| d.key().eq_ignore_ascii_case(key))
    }

    /// Whether a file browser program is of use on its card (Kung Fu Flash
    /// has its own launcher).
    pub fn takes_browser(self) -> bool {
        self != Device::KungFuFlash
    }

    /// Whether it takes files with this (lower-case) extension.
    fn takes(self, ext: &str) -> bool {
        let pc64 = |letters: &str| {
            let b = ext.as_bytes();
            b.len() == 3
                && letters.contains(b[0] as char)
                && b[1].is_ascii_digit()
                && b[2].is_ascii_digit()
        };
        match self {
            Device::Sd2iec => matches!(ext, "d64" | "d71" | "d81" | "prg") || pc64("psur"),
            Device::Pi1541 => matches!(ext, "d64" | "d81" | "g64" | "nib" | "nbz" | "prg"),
            Device::KungFuFlash => {
                matches!(ext, "crt" | "d64" | "d71" | "d81" | "t64" | "prg") || pc64("p")
            }
        }
    }
}

/// What to export where.
#[derive(Debug, Clone)]
pub struct Options {
    pub device: Device,
    /// The card, or a folder to copy to one later. Images for a Pi1541 go
    /// in a `1541` folder in it, unless that's what this is.
    pub out: PathBuf,
    /// A file browser program of the user's, copied before anything else so
    /// `LOAD"*",8` loads it.
    pub browser: Option<PathBuf>,
    /// Replace files that are there and different.
    pub replace: bool,
}

/// A file to export, and the folder (below the output) it goes in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub path: PathBuf,
    pub folder: PathBuf,
}

/// What became of one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Written to this path; the text says how it was changed, if it was.
    Written(PathBuf, String),
    /// It was there already, the same.
    Same(PathBuf),
    /// Not exported, and why.
    LeftOut(String),
}

/// The files to export: each path as it is, and for a folder what's in it
/// (in its folders too, with `recursive`), keeping its folders. With several
/// folders given, each keeps its own name. What's inside `out` is left
/// alone, so an export into the collection doesn't export itself.
pub fn inputs(paths: &[PathBuf], recursive: bool, out: &Path) -> Result<Vec<Input>, String> {
    let out = out.canonicalize().ok();
    let inside_out = |p: &Path| {
        out.as_ref()
            .is_some_and(|o| p.canonicalize().is_ok_and(|p| p.starts_with(o)))
    };
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for path in paths {
        if !path.is_dir() {
            if seen.insert(path.clone()) {
                found.push(Input {
                    path: path.clone(),
                    folder: PathBuf::new(),
                });
            }
            continue;
        }
        if inside_out(path) {
            return Err(format!(
                "{} is in the folder to export to: choose another",
                path.display()
            ));
        }
        let mut files = Vec::new();
        walk(path, recursive, &collectable, &mut files)?;
        let own = match path.file_name() {
            Some(name) if paths.len() > 1 => PathBuf::from(name),
            _ => PathBuf::new(),
        };
        for file in files {
            if inside_out(&file) || !seen.insert(file.clone()) {
                continue;
            }
            let below = file.parent().and_then(|d| d.strip_prefix(path).ok());
            let folder = own.join(below.unwrap_or(Path::new("")));
            found.push(Input { path: file, folder });
        }
    }
    Ok(found)
}

/// Export `inputs`, calling `each` with every file's path and what became
/// of it as it's done; `each` returns whether to go on. The error is one
/// that stops everything: the output folder or the browser.
pub fn export(
    opts: &Options,
    inputs: &[Input],
    mut each: impl FnMut(&str, Outcome) -> bool,
) -> Result<(), String> {
    let mut root = opts.out.clone();
    if opts.device == Device::Pi1541 && root.file_name().is_none_or(|n| n != "1541") {
        root.push("1541");
    }
    let mut names = Names::new(opts.device, root.clone());
    // Never written over, however the output folder leads to them.
    let sources: HashSet<String> = inputs
        .iter()
        .flat_map(|i| match zipcode_parts(&i.path) {
            Some(parts) => parts.iter().map(|p| i.path.with_file_name(p)).collect(),
            None => vec![i.path.clone()],
        })
        .chain(opts.browser.clone())
        .filter_map(|p| real(&p))
        .collect();
    let put = |to: &Path, bytes: &[u8], note| match real(to) {
        Some(r) if sources.contains(&r) && !std::fs::read(to).is_ok_and(|old| old == bytes) => {
            Outcome::LeftOut(format!("{} is one of the files to export", to.display()))
        }
        _ => put(to, bytes, opts.replace, note),
    };
    if let Some(browser) = &opts.browser {
        let shown = browser.display().to_string();
        if !opts.device.takes_browser() {
            return Err(format!(
                "{} has its own file browser, so it needs no other",
                opts.device.name()
            ));
        }
        let bytes = read(browser)?;
        let (stem, ext) = split(&file_name(browser));
        std::fs::create_dir_all(&root).map_err(|e| cannot("make", &root, &e))?;
        let to = names.file(&root, &stem, &ext);
        let done = put(&to, &bytes, String::new());
        if let Outcome::LeftOut(why) = done {
            return Err(format!("{shown}: {why}"));
        }
        if !each(&shown, done) {
            return Ok(());
        }
    }
    let mut sets = HashSet::new();
    for input in inputs {
        let shown = input.path.display().to_string();
        // The other parts of a Zip-Code set already done.
        if let Some(parts) = zipcode_parts(&input.path) {
            if !sets.insert(input.path.with_file_name(&parts[0])) {
                continue;
            }
        }
        let items = match fit(opts.device, &input.path) {
            Ok(items) => items,
            Err(why) => {
                if !each(&shown, Outcome::LeftOut(why)) {
                    return Ok(());
                }
                continue;
            }
        };
        let mut folder = names.folder(&input.folder);
        if items.len() > 1 {
            // Several from one ZIP stay together.
            folder = names.folder(&input.folder.join(split(&file_name(&input.path)).0));
        }
        for item in items {
            let shown = match &item.member {
                Some(m) => format!("{shown} ({m})"),
                None => shown.clone(),
            };
            let done = match item.made {
                Err(why) => Outcome::LeftOut(why),
                Ok(made) => match std::fs::create_dir_all(&folder) {
                    Err(e) => Outcome::LeftOut(cannot("make", &folder, &e)),
                    Ok(()) => {
                        let to = names.file(&folder, &made.stem, &made.ext);
                        put(&to, &made.bytes, made.note)
                    }
                },
            };
            if !each(&shown, done) {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// A file that's there, as one text however it's reached. In lower case, as
/// a card's file system takes either.
fn real(path: &Path) -> Option<String> {
    let path = path.canonicalize().ok()?;
    Some(path.to_string_lossy().to_lowercase())
}

/// One file for the card, from one input (or from one file in a ZIP).
struct Item {
    /// Its name in the ZIP it came from, when that held several.
    member: Option<String>,
    made: Result<Made, String>,
}

struct Made {
    stem: String,
    ext: String,
    bytes: Vec<u8>,
    /// How it was changed; empty when it wasn't.
    note: String,
}

/// What `path` becomes on the device.
fn fit(device: Device, path: &Path) -> Result<Vec<Item>, String> {
    let alone = |made| {
        Ok(vec![Item {
            member: None,
            made: Ok(made),
        }])
    };
    let name = file_name(path);
    if let Some(parts) = zipcode_parts(path) {
        let Loaded::Disk(disk) = crate::anyfile::load_any(path)? else {
            return Err("not a Zip-Code set".into());
        };
        let (stem, _) = split(&parts[0][2..]);
        return alone(from_disk(
            device,
            &stem,
            &disk,
            "joined from its four parts",
        )?);
    }
    let bytes = read(path)?;
    if !crate::zip::is_zip(&bytes) {
        return alone(one(device, &name, bytes)?);
    }
    let members = crate::zip::parse_zip(&bytes).map_err(|e| e.to_string())?;
    let mut members: Vec<_> = members
        .into_iter()
        .filter(|m| opens(m.file_name()) || ext_of(m.file_name()) == "prg")
        .collect();
    if members.len() == 1 {
        let m = members.remove(0);
        let mut made = one(device, m.file_name(), m.data.clone()?)?;
        if made.note.is_empty() {
            made.note = "taken out of its ZIP".into();
        }
        return alone(made);
    }
    if members.is_empty() {
        return Err("no disk images, archives or programs in this ZIP".into());
    }
    Ok(members
        .into_iter()
        .map(|m| Item {
            made: m
                .data
                .clone()
                .and_then(|data| one(device, m.file_name(), data)),
            member: Some(m.name),
        })
        .collect())
}

/// One file as the device takes it: as it is, or made into a disk image.
fn one(device: Device, name: &str, bytes: Vec<u8>) -> Result<Made, String> {
    if crate::zip::is_zip(&bytes) {
        return Err("a ZIP in a ZIP: take it out first".into());
    }
    let (stem, ext) = split(name);
    let ext = ext.to_ascii_lowercase();
    let as_it_is = |bytes| {
        Ok(Made {
            stem: stem.clone(),
            ext: ext.clone(),
            bytes,
            note: String::new(),
        })
    };
    match ext.as_str() {
        "prg" if bytes.len() < 3 => return Err("the program is empty".into()),
        // Raw tracks: a protected disk's may not read as sectors.
        "prg" | "g64" | "nib" | "nbz" if device.takes(&ext) => return as_it_is(bytes),
        "crt" if !device.takes("crt") => {
            return Err(format!(
                "a cartridge; {} only takes the place of a disk drive",
                device.name()
            ))
        }
        "sid" => return Err("a SID tune needs a player program".into()),
        _ => {}
    }
    match load_bytes(name, name, bytes.clone())? {
        Loaded::Disk(disk) => {
            if device.takes(&ext) && image_fits(device, &ext, &bytes) {
                return as_it_is(bytes);
            }
            let how = if device.takes(&ext) {
                String::new()
            } else {
                format!("from {}", a(&ext.to_uppercase()))
            };
            from_disk(device, &stem, &disk, &how)
        }
        Loaded::Archive(title, label, files) => {
            if device.takes(&ext) {
                return as_it_is(bytes);
            }
            // A loader without the rest of its tape is no use.
            let unread = files.iter().find_map(|f| f.data.as_ref().err());
            if let (Some(why), "tap") = (unread, ext.as_str()) {
                return Err(why.to_string());
            }
            let disk = |to| Ok(convert_files(&title.to_uppercase(), &files, to));
            made_into(&stem, disk, &format!("from {}", a(label)))
        }
    }
}

/// Whether the device takes a disk image of this size.
fn image_fits(device: Device, ext: &str, bytes: &[u8]) -> bool {
    device != Device::Sd2iec
        || match ext {
            "d64" => matches!(bytes.len(), 174_848 | 175_531),
            "d71" => matches!(bytes.len(), 349_696 | 351_062),
            _ => bytes.len() == 819_200,
        }
}

/// A disk the device doesn't take as it is.
fn from_disk(device: Device, stem: &str, disk: &Disk, how: &str) -> Result<Made, String> {
    let made = |ext: &str, bytes: &[u8], note: String| {
        Ok(Made {
            stem: stem.to_string(),
            ext: ext.to_string(),
            bytes: bytes.to_vec(),
            note,
        })
    };
    let how = match disk.raw_format() {
        Some(f) => format!("from a {f}: its sectors only, so a copy-protected disk may not work"),
        None => how.to_string(),
    };
    let sectors = disk.image_bytes();
    match disk.geometry() {
        // Sector for sector, so boot sectors and the like come along.
        Geometry::Cbm1541 { .. } => {
            let first = sectors
                .get(..174_848)
                .ok_or("the disk image is cut short")?;
            if !uses_past_35(disk) || device != Device::Sd2iec {
                let cut = device == Device::Sd2iec && disk.track_count() > 35;
                let note = match (cut, how.is_empty()) {
                    (true, true) => "without the tracks past 35, which no file uses".into(),
                    (true, false) => {
                        format!("{how}; without the tracks past 35, which no file uses")
                    }
                    _ => how,
                };
                return made("d64", if cut { first } else { sectors }, note);
            }
        }
        Geometry::Cbm1571 if device.takes("d71") => return made("d71", &sectors[..349_696], how),
        Geometry::Cbm1581 => {
            return made(
                "d81",
                sectors.get(..819_200).unwrap_or(sectors),
                if how.is_empty() {
                    "without its error information".into()
                } else {
                    how
                },
            )
        }
        _ => {}
    }
    made_into(
        stem,
        |to| convert_disk(disk, to).map_err(|e| e.to_string()),
        &how,
    )
}

/// Whether a file of a 1541 disk is, or may be, stored past track 35. A raw
/// image's unreadable chains don't count: it may be copy-protected.
fn uses_past_35(disk: &Disk) -> bool {
    if disk.track_count() <= 35 {
        return false;
    }
    // A GEOS file's records aren't in its chain.
    if disk.is_geos() {
        return true;
    }
    let past = |chain: crate::Result<Vec<(u8, u8)>>| match chain {
        Ok(blocks) => blocks.iter().any(|&(track, _)| track > 35),
        Err(_) => disk.raw_format().is_none(),
    };
    let Ok(files) = disk.directory() else {
        return disk.raw_format().is_none();
    };
    files.iter().any(|e| {
        past(disk.file_block_chain(e.first_track, e.first_sector))
            || (e.side_track != 0 && past(disk.side_sector_chain(e)))
    })
}

/// `a Lynx archive`, `an ARC/SDA archive`.
fn a(label: &str) -> String {
    let an = label.starts_with(['A', 'E', 'I', 'O', 'U'])
        || ["LB", "LH", "NB", "X6"]
            .iter()
            .any(|l| label.starts_with(l));
    format!("{} {label}", if an { "an" } else { "a" })
}

/// The first of a D64 and a D81 everything fits on, by `convert`; with a
/// file too big for either, a D81 of the rest.
fn made_into(
    stem: &str,
    convert: impl Fn(Target) -> Result<Converted, String>,
    how: &str,
) -> Result<Made, String> {
    let small = convert(Target::D64)?;
    let (to, done) = if small.skipped.is_empty() {
        (Target::D64, small)
    } else {
        let big = convert(Target::D81)?;
        // The same ones left out: their fault, not the size's.
        if big.skipped.len() < small.skipped.len() {
            (Target::D81, big)
        } else {
            (Target::D64, small)
        }
    };
    if done.copied.is_empty() {
        return Err(match done.skipped.first() {
            Some((name, why)) => format!("\"{name}\": {why}"),
            None => "there's nothing in it".into(),
        });
    }
    let mut note = format!("made into a {}", to.ext().to_uppercase());
    if !how.is_empty() {
        note += &format!(" {how}");
    }
    for (name, why) in &done.skipped {
        note += &format!("; left out \"{name}\": {why}");
    }
    Ok(Made {
        stem: stem.to_string(),
        ext: to.ext().to_string(),
        bytes: done.bytes,
        note,
    })
}

/// Write `bytes` to `to`, unless it holds them already. Another file there
/// is replaced only with `replace`. Written beside it and renamed, so a card
/// that fills up never holds half a disk under its real name.
fn put(to: &Path, bytes: &[u8], replace: bool, note: String) -> Outcome {
    match std::fs::metadata(to) {
        Ok(m) if m.is_dir() => return Outcome::LeftOut(format!("{} is a folder", to.display())),
        Ok(m) => {
            let same =
                m.len() == bytes.len() as u64 && std::fs::read(to).is_ok_and(|old| old == bytes);
            if same {
                return Outcome::Same(to.to_path_buf());
            }
            if !replace {
                return Outcome::LeftOut(format!(
                    "{} is there already, and different",
                    to.display()
                ));
            }
        }
        Err(_) => {}
    }
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    match std::fs::write(&part, bytes).and_then(|_| std::fs::rename(&part, to)) {
        Ok(()) => Outcome::Written(to.to_path_buf(), note),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Outcome::LeftOut(cannot("write", to, &e))
        }
    }
}

/// The names given out so far, so no two files get the same one.
struct Names {
    device: Device,
    root: PathBuf,
    /// Each folder's names, as the device compares them.
    used: HashMap<PathBuf, HashSet<String>>,
    /// Where each source folder's files go.
    folders: HashMap<PathBuf, PathBuf>,
}

impl Names {
    fn new(device: Device, root: PathBuf) -> Names {
        Names {
            device,
            root,
            used: HashMap::new(),
            folders: HashMap::new(),
        }
    }

    /// The folder on the card for this one of the source's.
    fn folder(&mut self, source: &Path) -> PathBuf {
        if let Some(to) = self.folders.get(source) {
            return to.clone();
        }
        let to = match (source.parent(), source.file_name()) {
            (Some(parent), Some(name)) => {
                let parent = self.folder(parent);
                self.file(&parent, &name.to_string_lossy(), "")
            }
            _ => self.root.clone(),
        };
        self.folders.insert(source.to_path_buf(), to.clone());
        to
    }

    /// A free name in `folder` like `stem.ext` that the device can use.
    fn file(&mut self, folder: &Path, stem: &str, ext: &str) -> PathBuf {
        let stem = clean(stem);
        let dotted = if ext.is_empty() {
            String::new()
        } else {
            format!(".{ext}")
        };
        // The stem's longest, at first and once a shorter one is needed.
        let (first, then) = match self.device {
            Device::Sd2iec => {
                let room = CBM_NAME.saturating_sub(dotted.len()).max(1);
                (room, room)
            }
            Device::Pi1541 => (100, CBM_NAME),
            Device::KungFuFlash => (100, 100),
        };
        let compared = |name: &str| -> String {
            let n = if self.device == Device::Pi1541 {
                CBM_NAME
            } else {
                usize::MAX
            };
            name.chars().take(n).collect::<String>().to_lowercase()
        };
        let used = self.used.entry(folder.to_path_buf()).or_default();
        let mut name = shorten(&stem, first) + &dotted;
        let mut n = 1;
        while !used.insert(compared(&name)) {
            name = if n == 1 {
                shorten(&stem, then)
            } else {
                // Not `~2`: FAT cards give long names short ones like it. Not
                // `-2` either: that's disk 2.
                let mark = format!("_{n}");
                let short = shorten(&stem, then);
                let keep = short.len().min(then - mark.len().min(then - 1));
                format!("{}{mark}", short[..keep].trim_end())
            } + &dotted;
            n += 1;
        }
        folder.join(name)
    }
}

/// A name of plain ASCII with nothing Commodore DOS or an SD card's file
/// system reads as something else.
fn clean(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let c = if c.is_ascii_alphanumeric() || " .-_+!&'()[]".contains(c) {
            c
        } else if c.is_whitespace() {
            ' '
        } else {
            '_'
        };
        if !(c == ' ' && out.ends_with(' ')) {
            out.push(c);
        }
    }
    let out = out.trim_matches([' ', '.']).to_string();
    let upper = out.to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit();
    match (out.is_empty(), reserved) {
        (true, _) => "FILE".into(),
        (_, true) => format!("_{out}"),
        _ => out,
    }
}

/// `stem` (plain ASCII) in at most `room` characters. Notes in brackets go
/// first, and which disk or side it is stays: `Maniac Mansion (1987)(Disk 1
/// Side A)` is `Maniac Ma-1A` in 12.
fn shorten(stem: &str, room: usize) -> String {
    if stem.len() <= room {
        return stem.to_string();
    }
    let part = which_part(stem);
    let title = match stem.find(['(', '[']) {
        Some(i) if i > 0 => stem[..i].trim_end(),
        _ => stem,
    };
    let tail = if part.is_empty() || part.len() + 2 > room {
        String::new()
    } else {
        format!("-{part}")
    };
    let title = &title[..title.len().min(room - tail.len())];
    let neat = title.trim_end_matches([' ', '.', '-', '_']);
    // A name of nothing but dashes keeps them.
    format!("{}{tail}", if neat.is_empty() { title } else { neat })
}

/// Which disk, side or part a name says it is: `1A` for `Disk 1 of 2 Side
/// A`, or a number or letter at its end. Empty when it doesn't.
fn which_part(stem: &str) -> String {
    let words: Vec<&str> = stem
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let mut part = String::new();
    for (i, word) in words.iter().enumerate() {
        let lower = word.to_ascii_lowercase();
        for key in ["disk", "disc", "side", "part", "tape"] {
            match lower.strip_prefix(key) {
                // "Disk 1"
                Some("") => {
                    if let Some(next) = words.get(i + 1).filter(|n| n.len() <= 2) {
                        part += next;
                    }
                }
                // "disk1"
                Some(rest) if rest.len() <= 2 && rest.as_bytes()[0].is_ascii_digit() => {
                    part += rest;
                }
                _ => {}
            }
        }
    }
    if part.is_empty() && words.len() > 1 && !stem.ends_with([')', ']']) {
        let last = words[words.len() - 1];
        if last.len() <= 2 && last.bytes().any(|b| b.is_ascii_digit()) || last.len() == 1 {
            part = last.to_string();
        }
    }
    part
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// A name's stem and extension.
fn split(name: &str) -> (String, String) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem.to_string(), ext.to_string()),
        _ => (name.to_string(), String::new()),
    }
}

fn ext_of(name: &str) -> String {
    split(name).1.to_ascii_lowercase()
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path)
        .map_err(|e| cannot("read", path, &e))?
        .len();
    if size > BIGGEST {
        return Err(format!("{} MB is too big to be for a C64", size >> 20));
    }
    std::fs::read(path).map_err(|e| cannot("read", path, &e))
}

fn cannot(what: &str, path: &Path, e: &std::io::Error) -> String {
    format!("cannot {what} {}: {e}", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fit_the_device_and_stay_apart() {
        let dir = Path::new("x");
        let mut names = Names::new(Device::Sd2iec, dir.to_path_buf());
        let mut got = |stem: &str| {
            let p = names.file(dir, stem, "d64");
            p.file_name().unwrap().to_str().unwrap().to_string()
        };
        assert_eq!(got("Elite"), "Elite.d64");
        assert_eq!(got("ELITE"), "ELITE_2.d64");
        assert_eq!(
            got("Maniac Mansion (1987)(Lucasfilm)(Disk 1 of 2 Side A)"),
            "Maniac Ma-1A.d64"
        );
        assert_eq!(
            got("Maniac Mansion (1987)(Lucasfilm)(Disk 1 of 2 Side B)"),
            "Maniac Ma-1B.d64"
        );
        assert_eq!(got("Summer Games II disk2"), "Summer Gam-2.d64");
        assert_eq!(got("Wizball: the \"best\", really"), "Wizball_ the.d64");
        assert_eq!(got("Wizball: the \"best\", truly"), "Wizball_ t_2.d64");
        assert_eq!(got("Pokémon"), "Pok_mon.d64");
        assert_eq!(got("..."), "FILE.d64");
        assert_eq!(got("aux"), "_aux.d64");

        // A Pi1541 keeps long names, but the first 16 characters differ.
        let mut names = Names::new(Device::Pi1541, dir.to_path_buf());
        let mut got = |stem: &str| {
            let p = names.file(dir, stem, "g64");
            p.file_name().unwrap().to_str().unwrap().to_string()
        };
        assert_eq!(
            got("Pool of Radiance (Disk 1)"),
            "Pool of Radiance (Disk 1).g64"
        );
        assert_eq!(got("Pool of Radiance (Disk 2)"), "Pool of Radian-2.g64");
        assert_eq!(got("Pool of Radiance"), "Pool of Radian_2.g64");
    }

    #[test]
    fn every_name_is_usable_and_free_whatever_it_was() {
        let mut x = 7u32;
        for device in Device::ALL {
            let dir = Path::new("x");
            let mut names = Names::new(device, dir.to_path_buf());
            let mut seen = HashSet::new();
            for _ in 0..3000 {
                let mut stem = String::new();
                x = x.wrapping_mul(69069).wrapping_add(1);
                for _ in 0..(x >> 16) % 24 {
                    x = x.wrapping_mul(69069).wrapping_add(1);
                    let pool = ['a', 'B', '1', ' ', '.', '(', ')', ':', 'é', '-', '/', '~'];
                    stem.push(pool[(x >> 16) as usize % pool.len()]);
                }
                let p = names.file(dir, &stem, "d64");
                assert_eq!(p.parent(), Some(dir), "{stem:?}");
                let name = p.file_name().unwrap().to_str().unwrap().to_string();
                assert!(name.is_ascii() && !name.starts_with('.'), "{name}");
                if device == Device::Sd2iec {
                    assert!(name.len() <= 16, "{name}");
                }
                let n = if device == Device::Pi1541 { 16 } else { 200 };
                let key: String = name.to_lowercase().chars().take(n).collect();
                assert!(seen.insert(key), "{name} twice");
            }
        }
    }
}
