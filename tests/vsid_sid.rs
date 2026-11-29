//! SID headers checked against VICE's `vsid`, an independent reader.
//!
//! Builds PSID and RSID files field by field (no real tunes are committed),
//! has `vsid` load each one with no window and no sound for a moment, and
//! checks that what it logs (title, author, song count and start song)
//! matches `sector64::sid::parse_sid`. The tune's code is just an RTS, so
//! nothing needs to play. Skipped (not failed) when `vsid` isn't on `PATH`.

use std::path::PathBuf;
use std::process::Command;

use sector64::sid::parse_sid;

fn vsid_available() -> bool {
    Command::new("vsid")
        .arg("-version")
        .output()
        .map(|o| !o.stdout.is_empty() || !o.stderr.is_empty())
        .unwrap_or(false)
}

/// A header as the format describes it, then the data.
#[allow(clippy::too_many_arguments)]
fn sid(
    kind: &[u8; 4],
    version: u16,
    load: u16,
    init: u16,
    play: u16,
    songs: u16,
    start: u16,
    title: &[u8],
    author: &[u8],
) -> Vec<u8> {
    let len = if version >= 2 { 0x7C } else { 0x76 };
    let mut h = vec![0u8; len];
    h[..4].copy_from_slice(kind);
    h[4..6].copy_from_slice(&version.to_be_bytes());
    h[6..8].copy_from_slice(&(len as u16).to_be_bytes());
    h[8..10].copy_from_slice(&load.to_be_bytes());
    h[10..12].copy_from_slice(&init.to_be_bytes());
    h[12..14].copy_from_slice(&play.to_be_bytes());
    h[14..16].copy_from_slice(&songs.to_be_bytes());
    h[16..18].copy_from_slice(&start.to_be_bytes());
    h[0x16..0x16 + title.len()].copy_from_slice(title);
    h[0x36..0x36 + author.len()].copy_from_slice(author);
    if version >= 2 {
        h[0x76..0x78].copy_from_slice(&0b01_01_00u16.to_be_bytes()); // PAL, 6581
    }
    if load == 0 {
        h.extend(0x1000u16.to_le_bytes()); // the data's own load address
    }
    h.extend([0x60, 0x60, 0x60, 0x60]); // RTS for init and play
    h
}

/// What `vsid` logs about a tune: title, author, and the song it plays,
/// how many there are, and the default.
fn vsid_reads(path: &std::path::Path) -> (String, String, Option<(u16, u16, u16)>) {
    let out = Command::new("vsid")
        .args(["-console", "-sounddev", "dummy", "-limitcycles", "2000000"])
        .arg("-logtostdout")
        .arg(path)
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&out.stdout).into_owned();
    let field = |name: &str| {
        log.lines()
            .find_map(|l| l.trim().strip_prefix("Vsid:")?.trim().strip_prefix(name))
            .map(|v| v.trim().to_string())
            .unwrap_or_default()
    };
    // "Playing tune 1 out of 2 (default=1)"
    let playing = log.lines().find_map(|l| {
        let rest = l.split("Playing tune ").nth(1)?;
        let nums: Vec<u16> = rest
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse().ok())
            .collect();
        Some((nums[0], nums[1], nums[2]))
    });
    (field("Title:"), field("Author:"), playing)
}

#[test]
fn vsid_reads_our_sid_headers_as_we_do() {
    if !vsid_available() {
        eprintln!("skipping: vsid (VICE) not found on PATH");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("vsid_sid");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        // v2, load address in the data, three songs starting with the 2nd.
        sid(
            b"PSID",
            2,
            0,
            0x1000,
            0x1001,
            3,
            2,
            b"Second First",
            b"Some One",
        ),
        // v1, load address in the header, init 0 (the load address).
        sid(
            b"PSID",
            1,
            0xC000,
            0,
            0xC001,
            1,
            1,
            b"Old Header",
            b"Another",
        ),
        // RSID v2 (it installs its own interrupt: play 0).
        sid(b"RSID", 2, 0, 0x1000, 0, 5, 5, b"Real Env", b"Third Person"),
    ];
    for (n, bytes) in cases.iter().enumerate() {
        let info = parse_sid(bytes).unwrap();
        let path = dir.join(format!("case{n}.sid"));
        std::fs::write(&path, bytes).unwrap();
        let (title, author, playing) = vsid_reads(&path);
        assert_eq!(title, info.title, "case {n}");
        assert_eq!(author, info.author, "case {n}");
        assert_eq!(
            playing,
            Some((info.start_song, info.songs, info.start_song)),
            "case {n}: vsid plays the start song, of the songs there are"
        );
    }
}
