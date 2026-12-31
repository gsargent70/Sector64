//! The update checker (APP-26): ask GitHub (or itch.io, for a copy the itch
//! app installed) for the newest release, and download, check and install
//! it in place.
//!
//! Everything here except [`fetch_latest`] and [`download`] is plain logic
//! with no network, so the tests drive it directly; those two are tested
//! against a local fake server. A download is installed only after its
//! minisign signature (APP-27) checks against the public key built into the
//! app, with the trusted comment naming exactly that version and file, so an
//! older signed package can't be passed off as the new one.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

/// The GitHub API's answer for the newest release.
pub(crate) const GITHUB_LATEST: &str =
    "https://api.github.com/repos/gsargent70/Sector64/releases/latest";
/// The release list people see, for "Open Download Page".
pub(crate) const RELEASES_PAGE: &str = "https://github.com/gsargent70/Sector64/releases/latest";
/// itch.io's keyless "latest build" answer; the channel name goes on the end.
pub(crate) const ITCH_LATEST: &str =
    "https://itch.io/api/1/x/wharf/latest?target=gsargent/sector64&channel_name=";
pub(crate) const ITCH_PAGE: &str = "https://gsargent.itch.io/sector64";

/// The public key releases are signed with (`packaging/minisign.pub`).
pub(crate) const PUBLIC_KEY: &str = include_str!("../../packaging/minisign.pub");

/// The version of this copy.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Folders inside the install folder that an update uses while it works.
const NEW_DIR: &str = ".sector64-update-new";
const OLD_DIR: &str = ".sector64-update-old";
/// In an old folder that has the only copy of files that couldn't be put
/// back: it's never cleared.
const KEPT: &str = "KEPT - old Sector64 files.txt";

/// What [`unpack`] calls an AppImage, the one file in its package.
const APPIMAGE: &str = "Sector64.AppImage";

/// The most a download may be (the packages are around 20 MB).
const DOWNLOAD_LIMIT: u64 = 256 * 1024 * 1024;

/// How often to look for a new version by itself. Off unless the user
/// turns it on (they're asked once, on the first run).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Cadence {
    #[default]
    Off,
    AtStart,
    Daily,
    Weekly,
    Monthly,
}

impl Cadence {
    pub(crate) const ALL: [Cadence; 5] = [
        Cadence::Off,
        Cadence::AtStart,
        Cadence::Daily,
        Cadence::Weekly,
        Cadence::Monthly,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Cadence::Off => "Never",
            Cadence::AtStart => "Each time it starts",
            Cadence::Daily => "Once a day",
            Cadence::Weekly => "Once a week",
            Cadence::Monthly => "Once a month",
        }
    }

    /// What's saved in the settings.
    pub(crate) fn code(self) -> u8 {
        self as u8
    }

    /// A saved code back; anything unknown is Off.
    pub(crate) fn from_code(code: u8) -> Self {
        Self::ALL
            .get(usize::from(code))
            .copied()
            .unwrap_or_default()
    }

    /// Whether a check is due at start-up, given when the last one was
    /// (seconds since 1970; 0 for never) and the time now. A clock that
    /// went backwards counts as due, so a wrong date can't stop checks.
    pub(crate) fn due(self, last: u64, now: u64) -> bool {
        let every = match self {
            Cadence::Off => return false,
            Cadence::AtStart => return true,
            Cadence::Daily => 86_400,
            Cadence::Weekly => 7 * 86_400,
            Cadence::Monthly => 30 * 86_400,
        };
        now < last || now - last >= every
    }
}

/// Seconds since 1970, now.
pub(crate) fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// How long ago `then` was, for "Last checked" ("never" for 0). Relative,
/// so there's no time zone to get wrong.
pub(crate) fn ago(then: u64, now: u64) -> String {
    if then == 0 {
        return "never".into();
    }
    let secs = now.saturating_sub(then);
    let (n, unit) = match secs {
        0..60 => return "just now".into(),
        60..3600 => (secs / 60, "minute"),
        3600..86_400 => (secs / 3600, "hour"),
        _ => (secs / 86_400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// Release notes (Markdown) as plain text for the window: headings without
/// their `#`s, bullets as `•`, links as their text, no `**` or backticks.
pub(crate) fn notes_text(md: &str) -> String {
    let mut out = Vec::new();
    for line in md.lines() {
        let indent = line.len() - line.trim_start().len();
        let body = line.trim_start();
        let body = if body.starts_with('#') {
            body.trim_start_matches('#').trim_start().to_string()
        } else if let Some(rest) = body.strip_prefix("- ").or_else(|| body.strip_prefix("* ")) {
            format!("• {rest}")
        } else {
            body.to_string()
        };
        // [text](url) → text
        let mut text = String::new();
        let mut rest = body.as_str();
        while let Some(open) = rest.find('[') {
            let tail = &rest[open..];
            match (tail.find("]("), tail.find(')')) {
                (Some(mid), Some(close)) if mid < close => {
                    text.push_str(&rest[..open]);
                    text.push_str(&tail[1..mid]);
                    rest = &tail[close + 1..];
                }
                _ => {
                    text.push_str(&rest[..open + 1]);
                    rest = &rest[open + 1..];
                }
            }
        }
        text.push_str(rest);
        let text = text.replace("**", "").replace('`', "");
        out.push(format!("{}{text}", " ".repeat(indent)));
    }
    out.join("\n").trim().to_string()
}

/// A version's numbers (`v1.0.21` → `[1, 0, 21]`), or `None` if it isn't
/// one.
pub(crate) fn parse_version(v: &str) -> Option<Vec<u64>> {
    let v = v.trim().trim_start_matches('v');
    if v.is_empty() {
        return None;
    }
    v.split('.').map(|p| p.parse().ok()).collect()
}

/// Whether `latest` is newer than `current`. Anything that isn't a version
/// is never newer.
pub(crate) fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(mut a), Some(mut b)) => {
            let n = a.len().max(b.len());
            a.resize(n, 0);
            b.resize(n, 0);
            a > b
        }
        _ => false,
    }
}

/// The kinds of package a release has that can replace themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Platform {
    Linux,
    /// The Linux package as one file.
    AppImage,
    Windows,
    Mac,
}

impl Platform {
    /// The platform this copy was built for, if it's one releases have.
    pub(crate) fn current() -> Option<Self> {
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Some(Platform::Linux)
        } else if cfg!(all(windows, target_arch = "x86_64")) {
            Some(Platform::Windows)
        } else if cfg!(target_os = "macos") {
            Some(Platform::Mac)
        } else {
            None
        }
    }

    /// The package's folder name (what's inside the archive at the top).
    pub(crate) fn stem(self, version: &str) -> String {
        let v = version.trim_start_matches('v');
        match self {
            Platform::Linux => format!("sector64-{v}-x86_64-linux"),
            Platform::AppImage => format!("sector64-{v}-x86_64"),
            Platform::Windows => format!("sector64-{v}-x86_64-windows"),
            Platform::Mac => format!("sector64-{v}-universal-macos"),
        }
    }

    /// The package's file name on the release.
    pub(crate) fn asset(self, version: &str) -> String {
        let ext = match self {
            Platform::Linux => "tar.gz",
            Platform::AppImage => "AppImage",
            Platform::Windows | Platform::Mac => "zip",
        };
        format!("{}.{ext}", self.stem(version))
    }

    /// The itch.io channel it's pushed to.
    pub(crate) fn channel(self) -> &'static str {
        match self {
            Platform::Linux | Platform::AppImage => "linux",
            Platform::Windows => "windows",
            Platform::Mac => "mac",
        }
    }
}

/// The newest release, as GitHub describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Release {
    /// The tag (`v1.0.21`).
    pub(crate) tag: String,
    /// Its release notes (Markdown, shown as text).
    pub(crate) notes: String,
    /// Its page on GitHub.
    pub(crate) page: String,
    /// Each file attached to it: name and download address.
    pub(crate) assets: Vec<(String, String)>,
}

impl Release {
    /// The version without the `v`.
    pub(crate) fn version(&self) -> &str {
        self.tag.trim_start_matches('v')
    }

    pub(crate) fn asset_url(&self, name: &str) -> Option<&str> {
        self.assets
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, u)| u.as_str())
    }
}

/// Read GitHub's answer for a release.
pub(crate) fn parse_github(json: &str) -> Result<Release, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|_| "GitHub's answer wasn't readable".to_string())?;
    let text = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let tag = text("tag_name");
    if parse_version(&tag).is_none() {
        return Err("GitHub's answer has no version in it".into());
    }
    let assets = v
        .get("assets")
        .and_then(|a| a.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|a| {
                    Some((
                        a.get("name")?.as_str()?.to_string(),
                        a.get("browser_download_url")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Release {
        tag,
        notes: text("body"),
        page: text("html_url"),
        assets,
    })
}

/// Read itch.io's answer: the version its newest build was pushed as.
pub(crate) fn parse_itch(json: &str) -> Result<String, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|_| "itch.io's answer wasn't readable".to_string())?;
    match v.get("latest").and_then(|x| x.as_str()) {
        Some(ver) if parse_version(ver).is_some() => Ok(ver.to_string()),
        _ => Err("itch.io's answer has no version in it".into()),
    }
}

/// Where this copy runs from, and so how it can be updated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum InstallKind {
    /// Unpacked from a release package into a folder it can write to: it
    /// can replace itself. `root` is the package folder (or, for a Mac app
    /// moved out of it, or an AppImage, the folder holding it, with `app`
    /// its name).
    Package {
        platform: Platform,
        root: PathBuf,
        app: Option<String>,
    },
    /// Installed by the itch.io app, which does its own updates.
    Itch { platform: Platform },
    /// Anything else: built from source, installed by a package manager, or
    /// a folder it can't write to. The reason says which.
    Elsewhere(String),
}

/// How the copy that's running was installed: what [`detect`] says, but for
/// an AppImage or a Flatpak, which the environment tells. `var` is
/// `std::env::var_os`.
pub(crate) fn running_copy(
    exe: &Path,
    var: &dyn Fn(&str) -> Option<std::ffi::OsString>,
    writable: &dyn Fn(&Path) -> bool,
) -> InstallKind {
    if var("FLATPAK_ID").is_some() {
        return InstallKind::Elsewhere(
            "it's a Flatpak, so download the new .flatpak and install it over this one".into(),
        );
    }
    // Every program an AppImage starts inherits these, so another program's
    // AppImage may have started this copy: only one that `exe` is in counts.
    let inside = var("APPDIR").is_some_and(|d| !d.is_empty() && exe.starts_with(d));
    let file = var("APPIMAGE").map(PathBuf::from).filter(|_| inside);
    if let Some((root, name)) = file
        .as_deref()
        .and_then(|f| Some((f.parent()?, f.file_name()?.to_str()?)))
    {
        if !writable(root) {
            return InstallKind::Elsewhere(format!(
                "Sector64 can't write to its folder ({}), so it can't replace itself",
                root.display()
            ));
        }
        return InstallKind::Package {
            platform: Platform::AppImage,
            root: root.to_path_buf(),
            app: Some(name.to_string()),
        };
    }
    if cfg!(target_os = "linux") && exe.starts_with("/usr/bin") {
        return InstallKind::Elsewhere(
            "it was installed for the whole system, so update it with your package manager".into(),
        );
    }
    detect(exe, Platform::current(), writable)
}

/// Work out how the copy at `exe` was installed. `writable` says whether a
/// folder can be written to (a parameter so tests can say no).
pub(crate) fn detect(
    exe: &Path,
    platform: Option<Platform>,
    writable: &dyn Fn(&Path) -> bool,
) -> InstallKind {
    let Some(platform) = platform else {
        return InstallKind::Elsewhere("there are no ready-made packages for this system".into());
    };
    let parent = |p: &Path| p.parent().map(Path::to_path_buf);
    // The package folder, and for a Mac app on its own, the app's name.
    let found: Option<(PathBuf, Option<String>)> = match platform {
        // bin/sector64-gui inside the folder with INSTALL.txt.
        Platform::Linux => parent(exe)
            .filter(|bin| bin.file_name().is_some_and(|n| n == "bin"))
            .and_then(|bin| parent(&bin))
            .filter(|root| root.join("INSTALL.txt").is_file())
            .map(|root| (root, None)),
        // The file itself is found in `running_copy`.
        Platform::AppImage => None,
        // Sector64.exe beside README-WINDOWS.txt.
        Platform::Windows => parent(exe)
            .filter(|root| root.join("README-WINDOWS.txt").is_file())
            .map(|root| (root, None)),
        // Sector64.app/Contents/MacOS/Sector64: the whole package when the
        // app is still beside README-MACOS.txt, else the app alone.
        Platform::Mac => {
            let app = parent(exe)
                .and_then(|d| parent(&d))
                .and_then(|d| parent(&d))
                .filter(|a| a.extension().is_some_and(|e| e == "app"));
            app.and_then(|app| {
                let holder = parent(&app)?;
                if holder.join("README-MACOS.txt").is_file() {
                    Some((holder, None))
                } else {
                    let name = app.file_name()?.to_string_lossy().into_owned();
                    Some((holder, Some(name)))
                }
            })
        }
    };
    let Some((root, app)) = found else {
        return InstallKind::Elsewhere(
            "this copy wasn't unpacked from a release package (it was built from source or \
             installed some other way), so update it the way it was installed"
                .into(),
        );
    };
    if root.join(".itch.toml").is_file() {
        return InstallKind::Itch { platform };
    }
    // Every folder an update writes to.
    let mut dirs = vec![root.clone()];
    match (&app, platform) {
        (Some(name), Platform::Mac) => dirs.push(root.join(name).join("Contents/MacOS")),
        (Some(_), _) | (None, Platform::AppImage) => {}
        (None, Platform::Linux) => dirs.push(root.join("bin")),
        (None, Platform::Mac) => dirs.push(root.join("Sector64.app/Contents/MacOS")),
        (None, Platform::Windows) => {}
    }
    if let Some(d) = dirs.iter().find(|d| !writable(d)) {
        return InstallKind::Elsewhere(format!(
            "Sector64 can't write to its folder ({}), so it can't replace itself",
            d.display()
        ));
    }
    InstallKind::Package {
        platform,
        root,
        app,
    }
}

/// Whether a folder can be written to: make and remove a file in it.
pub(crate) fn folder_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".sector64-write-test-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// Check a download against its signature: signed by our key, and the
/// signed comment names exactly this version and file.
pub(crate) fn verify(
    data: &[u8],
    signature: &str,
    public_key: &str,
    tag: &str,
    file: &str,
) -> Result<(), String> {
    let key = minisign_verify::PublicKey::decode(public_key.trim())
        .or_else(|_| minisign_verify::PublicKey::from_base64(public_key.trim()))
        .map_err(|_| "the built-in public key isn't readable".to_string())?;
    let sig = minisign_verify::Signature::decode(signature)
        .map_err(|_| "its signature file isn't readable".to_string())?;
    key.verify(data, &sig, false)
        .map_err(|_| "its signature doesn't match: it may be damaged or not ours".to_string())?;
    let want = format!("sector64 {tag} {file}");
    if sig.trusted_comment() != want {
        return Err(format!(
            "its signature is for something else (\"{}\", not \"{want}\")",
            sig.trusted_comment()
        ));
    }
    Ok(())
}

/// One file of a package: its path inside the package folder, its bytes,
/// and whether it should be executable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PackageFile {
    pub(crate) path: String,
    pub(crate) data: Vec<u8>,
    pub(crate) exec: bool,
}

/// A path inside a package, made safe: forward slashes, no `..`, nothing
/// absolute. `None` for anything that could land outside the folder.
fn safe_path(p: &str) -> Option<String> {
    if p.starts_with('/') || p.contains('\\') || p.contains(':') {
        return None;
    }
    let parts: Vec<&str> = p
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if parts.is_empty() || parts.contains(&"..") {
        return None;
    }
    Some(parts.join("/"))
}

/// Strip the package's top folder (`stem/`) from a member's path. Members
/// outside it are refused: a package has nothing else.
fn under_stem(name: &str, stem: &str) -> Result<Option<String>, String> {
    let safe = safe_path(name).ok_or_else(|| format!("it has an unsafe path ({name})"))?;
    if safe == stem {
        return Ok(None); // the folder itself
    }
    match safe.strip_prefix(stem).and_then(|r| r.strip_prefix('/')) {
        Some(rest) => Ok(Some(rest.to_string())),
        None => Err(format!("it has a file outside {stem}/ ({name})")),
    }
}

/// Unpack a downloaded package into its files, paths relative to the
/// package folder.
pub(crate) fn unpack(
    data: &[u8],
    platform: Platform,
    version: &str,
) -> Result<Vec<PackageFile>, String> {
    let stem = platform.stem(version);
    let files = match platform {
        Platform::AppImage => {
            // One file: a Linux program that says it's an AppImage (type 2).
            if !data.starts_with(b"\x7fELF") || data.get(8..11) != Some(b"AI\x02") {
                return Err("the download isn't an AppImage".into());
            }
            vec![PackageFile {
                path: APPIMAGE.into(),
                data: data.to_vec(),
                exec: true,
            }]
        }
        Platform::Linux => untar(&gunzip(data)?, &stem)?,
        Platform::Windows | Platform::Mac => unzip(data, &stem, platform)?,
    };
    // The program itself has to be there, or this isn't a package of ours.
    let main = match platform {
        Platform::Linux => "bin/sector64-gui",
        Platform::AppImage => APPIMAGE,
        Platform::Windows => "Sector64.exe",
        Platform::Mac => "Sector64.app/Contents/MacOS/Sector64",
    };
    if !files.iter().any(|f| f.path == main) {
        return Err(format!("the package has no {main}"));
    }
    Ok(files)
}

/// A gzip file's contents (one member, checked against its CRC and size).
pub(crate) fn gunzip(data: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || "the download isn't a readable .tar.gz".to_string();
    if data.len() < 18 || data[0] != 0x1F || data[1] != 0x8B || data[2] != 8 {
        return Err(bad());
    }
    let flags = data[3];
    let mut at = 10;
    if flags & 4 != 0 {
        let n = usize::from(u16::from_le_bytes([
            *data.get(at).ok_or_else(bad)?,
            *data.get(at + 1).ok_or_else(bad)?,
        ]));
        at += 2 + n;
    }
    for bit in [8, 16] {
        if flags & bit != 0 {
            let end = data.get(at..).ok_or_else(bad)?.iter().position(|&b| b == 0);
            at += end.ok_or_else(bad)? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let tail = &data[data.len() - 8..];
    let crc = u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]);
    let size = u32::from_le_bytes([tail[4], tail[5], tail[6], tail[7]]) as usize;
    let body = data.get(at..data.len() - 8).ok_or_else(bad)?;
    let out = sector64::inflate::inflate(body, DOWNLOAD_LIMIT as usize).map_err(|_| bad())?;
    if out.len() as u32 != size as u32 || sector64::inflate::crc32(&out) != crc {
        return Err("the download fails its checksum".into());
    }
    Ok(out)
}

/// The files of a tar archive (ustar and GNU long names), under `stem/`.
pub(crate) fn untar(data: &[u8], stem: &str) -> Result<Vec<PackageFile>, String> {
    let bad = || "the package's file list is damaged".to_string();
    let octal = |b: &[u8]| -> Result<u64, String> {
        let s = std::str::from_utf8(b).map_err(|_| bad())?;
        let s = s.trim_matches(|c: char| c == '\0' || c == ' ');
        if s.is_empty() {
            return Ok(0);
        }
        u64::from_str_radix(s, 8).map_err(|_| bad())
    };
    let cstr = |b: &[u8]| -> String {
        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        String::from_utf8_lossy(&b[..end]).into_owned()
    };
    let mut files = Vec::new();
    let mut at = 0;
    let mut long_name: Option<String> = None;
    while at + 512 <= data.len() {
        let h = &data[at..at + 512];
        if h.iter().all(|&b| b == 0) {
            break; // the end
        }
        let size = octal(&h[124..136])? as usize;
        let mode = octal(&h[100..108])?;
        let kind = h[156];
        let body = data.get(at + 512..at + 512 + size).ok_or_else(bad)?;
        let mut name = cstr(&h[0..100]);
        if &h[257..262] == b"ustar" {
            let prefix = cstr(&h[345..500]);
            if !prefix.is_empty() {
                name = format!("{prefix}/{name}");
            }
        }
        if let Some(n) = long_name.take() {
            name = n;
        }
        match kind {
            b'L' => long_name = Some(cstr(body)),
            b'0' | 0 => {
                if let Some(path) = under_stem(&name, stem)? {
                    files.push(PackageFile {
                        path,
                        data: body.to_vec(),
                        exec: mode & 0o111 != 0,
                    });
                }
            }
            b'5' => {
                under_stem(&name, stem)?;
            }
            // pax headers say nothing we need; links aren't in packages.
            b'x' | b'g' => {}
            _ => return Err(format!("the package has a link or special file ({name})")),
        }
        at += 512 + size.div_ceil(512) * 512;
    }
    Ok(files)
}

/// The files of a ZIP package, under `stem/`. ZIP keeps no Unix modes we
/// read, so the programs (in `bin/` and the app's `Contents/MacOS/`) are
/// marked executable by where they are.
fn unzip(data: &[u8], stem: &str, platform: Platform) -> Result<Vec<PackageFile>, String> {
    let members = sector64::zip::parse_zip(data)
        .map_err(|_| "the download isn't a readable ZIP".to_string())?;
    let mut files = Vec::new();
    for m in members {
        let Some(path) = under_stem(&m.name, stem)? else {
            continue;
        };
        let data = m
            .data
            .map_err(|why| format!("{} can't be unpacked: {why}", m.name))?;
        let exec = platform == Platform::Mac
            && (path.starts_with("bin/") || path.contains(".app/Contents/MacOS/"));
        files.push(PackageFile { path, data, exec });
    }
    Ok(files)
}

/// Where each package file goes for an install of `kind`: the whole package
/// into its folder, or for a Mac app on its own, just the app's files into
/// the app (whatever it's been renamed to).
fn destinations(files: &[PackageFile], root: &Path, app: Option<&str>) -> Vec<(usize, PathBuf)> {
    // An AppImage is one file, whatever it's been renamed to.
    if let ([f], Some(name)) = (files, app) {
        if f.path == APPIMAGE {
            return vec![(0, root.join(name))];
        }
    }
    files
        .iter()
        .enumerate()
        .filter_map(|(i, f)| match app {
            None => Some((i, root.join(&f.path))),
            Some(name) => f
                .path
                .strip_prefix("Sector64.app/")
                .map(|rest| (i, root.join(name).join(rest))),
        })
        .collect()
}

/// Replace the installed copy with `files`. Every file is written to a
/// folder beside it first; then each old file is moved aside and the new
/// one moved in. If any move fails, the ones already done are put back, so
/// a failed update leaves the old copy as it was; any that can't be are kept
/// in the old folder, and the error says where. Old files are deleted at
/// the end, or at the next start where the system won't let a running
/// program go (Windows). Returns the program to start.
pub(crate) fn install(
    files: &[PackageFile],
    platform: Platform,
    root: &Path,
    app: Option<&str>,
) -> Result<PathBuf, String> {
    install_with(files, platform, root, app, &|from, to| {
        std::fs::rename(from, to)
    })
}

/// [`install`], moving files with `rename`, so tests can make a move fail.
fn install_with(
    files: &[PackageFile],
    platform: Platform,
    root: &Path,
    app: Option<&str>,
    rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<PathBuf, String> {
    let new_dir = root.join(NEW_DIR);
    let old_dir = root.join(OLD_DIR);
    clean_up(root);
    // A leftover old folder the system still holds (Windows): use another.
    let old_dir = if old_dir.exists() {
        root.join(format!("{OLD_DIR}-{}", now_secs()))
    } else {
        old_dir
    };
    let fail =
        |what: &str, p: &Path, e: std::io::Error| format!("couldn't {what} {}: {e}", p.display());
    let dests = destinations(files, root, app);
    if dests.is_empty() {
        return Err("the package has nothing to install".into());
    }
    // 1. Write everything beside the copy.
    for (i, _) in &dests {
        let f = &files[*i];
        let p = new_dir.join(&f.path);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| fail("make", d, e))?;
        }
        std::fs::write(&p, &f.data).map_err(|e| fail("write", &p, e))?;
        set_exec(&p, f.exec).map_err(|e| fail("set the permissions of", &p, e))?;
    }
    // 2. Swap each file, remembering what was done.
    let mut done: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    let mut result = Ok(());
    for (i, dest) in &dests {
        let staged = new_dir.join(&files[*i].path);
        let backup = old_dir.join(&files[*i].path);
        let step = (|| {
            let mut moved = None;
            if dest.exists() {
                if let Some(d) = backup.parent() {
                    std::fs::create_dir_all(d).map_err(|e| fail("make", d, e))?;
                }
                rename(dest, &backup).map_err(|e| fail("move aside", dest, e))?;
                moved = Some(backup.clone());
            }
            done.push((dest.clone(), moved));
            if let Some(d) = dest.parent() {
                std::fs::create_dir_all(d).map_err(|e| fail("make", d, e))?;
            }
            rename(&staged, dest).map_err(|e| fail("move in", dest, e))
        })();
        if let Err(e) = step {
            result = Err(e);
            break;
        }
    }
    if let Err(e) = result {
        // 3. Put back what was moved, newest first.
        let mut lost = Vec::new();
        for (dest, backup) in done.into_iter().rev() {
            let _ = std::fs::remove_file(&dest);
            if let Some(b) = backup {
                // Copied, where it can't be moved.
                if rename(&b, &dest).is_err() && std::fs::copy(&b, &dest).is_err() {
                    lost.push(dest);
                }
            }
        }
        let _ = std::fs::remove_dir_all(&new_dir);
        if !lost.is_empty() {
            let names: Vec<String> = lost
                .iter()
                .map(|p| p.strip_prefix(root).unwrap_or(p).display().to_string())
                .collect();
            let _ = std::fs::write(
                old_dir.join(KEPT),
                format!(
                    "An update of Sector64 failed, and these files of the old copy \
                     couldn't be put back:\n\n{}\n\nThey're in this folder. Move them \
                     back beside it, or install Sector64 again; then this folder can go.\n",
                    names.join("\n")
                ),
            );
            return Err(format!(
                "{e}. Some of the old files couldn't be put back ({}), so this copy may \
                 not start again: they're in {}. Installing Sector64 again mends it",
                names.join(", "),
                old_dir.display()
            ));
        }
        let _ = std::fs::remove_dir_all(&old_dir);
        return Err(format!("{e}. The installed copy wasn't changed."));
    }
    let _ = std::fs::remove_dir_all(&new_dir);
    let _ = std::fs::remove_dir_all(&old_dir);
    Ok(match (platform, app) {
        (Platform::Linux, _) => root.join("bin/sector64-gui"),
        (Platform::AppImage, name) => root.join(name.unwrap_or(APPIMAGE)),
        (Platform::Windows, _) => root.join("Sector64.exe"),
        (Platform::Mac, Some(name)) => root.join(name),
        (Platform::Mac, None) => root.join("Sector64.app"),
    })
}

/// Remove what an earlier update left behind (best effort), but for old
/// files it couldn't put back.
pub(crate) fn clean_up(root: &Path) {
    let Ok(list) = std::fs::read_dir(root) else {
        return;
    };
    for e in list.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let kept = e.path().join(KEPT).exists();
        if name == NEW_DIR || (name.starts_with(OLD_DIR) && !kept) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

#[cfg(unix)]
fn set_exec(p: &Path, exec: bool) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(
        p,
        std::fs::Permissions::from_mode(if exec { 0o755 } else { 0o644 }),
    )
}

#[cfg(not(unix))]
fn set_exec(_: &Path, _: bool) -> std::io::Result<()> {
    Ok(())
}

/// Start the newly installed copy (after this one has closed its window).
pub(crate) fn launch(program: &Path) -> std::io::Result<()> {
    if program.extension().is_some_and(|e| e == "app") {
        std::process::Command::new("open")
            .arg("-n")
            .arg(program)
            .spawn()?;
    } else {
        std::process::Command::new(program).spawn()?;
    }
    Ok(())
}

/// Open a web page in the browser.
pub(crate) fn open_url(url: &str) {
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("explorer");
        c.arg(url);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    let _ = cmd.spawn();
}

/// The HTTP client: a User-Agent naming the app (GitHub requires one), and
/// timeouts so a dead connection can't hang the check.
fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(&format!("Sector64/{VERSION}"))
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .build()
}

fn http_error(e: ureq::Error, what: &str) -> String {
    match e {
        ureq::Error::Status(code, _) => format!("{what} answered with error {code}"),
        ureq::Error::Transport(t) => format!("couldn't reach {what} ({t})"),
    }
}

/// Where to ask: the real addresses, or the ones a test or a hand check
/// names in `SECTOR64_UPDATE_URL` / `SECTOR64_ITCH_URL`. The signature
/// is checked against the built-in key either way.
pub(crate) fn github_url() -> String {
    std::env::var("SECTOR64_UPDATE_URL").unwrap_or_else(|_| GITHUB_LATEST.to_string())
}

pub(crate) fn itch_url() -> String {
    std::env::var("SECTOR64_ITCH_URL").unwrap_or_else(|_| ITCH_LATEST.to_string())
}

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// The newest release from GitHub.
    GitHub(Release),
    /// The newest version on itch.io (for an itch app install).
    Itch(String),
}

impl Found {
    pub(crate) fn version(&self) -> &str {
        match self {
            Found::GitHub(r) => r.version(),
            Found::Itch(v) => v.trim_start_matches('v'),
        }
    }
}

/// Ask GitHub (at `github`), or itch.io for an itch app install (at
/// `itch`, the channel name added), what the newest version is. Runs on a
/// background thread.
pub(crate) fn fetch_latest(kind: &InstallKind, github: &str, itch: &str) -> Result<Found, String> {
    let agent = agent();
    if let InstallKind::Itch { platform } = kind {
        let body = agent
            .get(&format!("{itch}{}", platform.channel()))
            .call()
            .map_err(|e| http_error(e, "itch.io"))?
            .into_string()
            .map_err(|e| format!("itch.io's answer was cut short ({e})"))?;
        return parse_itch(&body).map(Found::Itch);
    }
    let body = agent
        .get(github)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| http_error(e, "GitHub"))?
        .into_string()
        .map_err(|e| format!("GitHub's answer was cut short ({e})"))?;
    parse_github(&body).map(Found::GitHub)
}

/// Download a file, counting bytes into `got` and its size (once known)
/// into `total`. Runs on a background thread.
pub(crate) fn download(url: &str, got: &AtomicU64, total: &AtomicU64) -> Result<Vec<u8>, String> {
    let resp = agent()
        .get(url)
        .call()
        .map_err(|e| http_error(e, "the download server"))?;
    if let Some(n) = resp.header("Content-Length").and_then(|v| v.parse().ok()) {
        total.store(n, Ordering::Relaxed);
    }
    let mut reader = resp.into_reader().take(DOWNLOAD_LIMIT + 1);
    let mut data = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("the download stopped ({e})"))?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        got.store(data.len() as u64, Ordering::Relaxed);
    }
    if data.len() as u64 > DOWNLOAD_LIMIT {
        return Err("the download is far bigger than a Sector64 package".into());
    }
    let want = total.load(Ordering::Relaxed);
    if want != 0 && want != data.len() as u64 {
        return Err("the download was cut short".into());
    }
    Ok(data)
}

/// Download, check and install `release` for this copy: the whole job of
/// the "Download and Install" button, on a background thread. `stage` is
/// what to show (`Downloading`, `Checking`, `Installing`), and `key` the
/// public key (the built-in one, except in tests). Returns the program to
/// start.
pub(crate) fn download_and_install(
    release: &Release,
    kind: &InstallKind,
    key: &str,
    progress: &Progress,
) -> Result<PathBuf, String> {
    let InstallKind::Package {
        platform,
        root,
        app,
    } = kind
    else {
        return Err("this copy can't replace itself".into());
    };
    let name = platform.asset(release.version());
    let url = release
        .asset_url(&name)
        .ok_or_else(|| format!("the release has no {name}"))?;
    let sig_url = release
        .asset_url(&format!("{name}.minisig"))
        .ok_or_else(|| {
            format!("the release has no signature for {name}, so it can't be checked")
        })?;
    progress.set_stage(Stage::Downloading);
    let sig = download(sig_url, &AtomicU64::new(0), &AtomicU64::new(0))?;
    let data = download(url, &progress.got, &progress.total)?;
    progress.set_stage(Stage::Checking);
    let sig =
        String::from_utf8(sig).map_err(|_| "its signature file isn't readable".to_string())?;
    verify(&data, &sig, key, &release.tag, &name).map_err(|e| format!("{name}: {e}"))?;
    let files = unpack(&data, *platform, release.version())?;
    progress.set_stage(Stage::Installing);
    if progress.leaving.load(Ordering::SeqCst) {
        return Err("Sector64 was closed before it was installed".into());
    }
    install(&files, *platform, root, app.as_deref())
}

/// What a running download-and-install is doing, shared with the window.
#[derive(Default)]
pub(crate) struct Progress {
    pub(crate) got: AtomicU64,
    pub(crate) total: AtomicU64,
    stage: AtomicU64,
    /// Sector64 is closing: don't start replacing its files.
    leaving: AtomicBool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Downloading,
    Checking,
    Installing,
}

impl Progress {
    fn set_stage(&self, s: Stage) {
        self.stage.store(s as u64, Ordering::SeqCst);
    }

    /// Sector64 is closing: an install that hasn't begun won't. Returns
    /// whether one has, and must be left to finish.
    pub(crate) fn leave(&self) -> bool {
        self.leaving.store(true, Ordering::SeqCst);
        self.stage() == Stage::Installing
    }

    pub(crate) fn stage(&self) -> Stage {
        match self.stage.load(Ordering::SeqCst) {
            1 => Stage::Checking,
            2 => Stage::Installing,
            _ => Stage::Downloading,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader, Write};

    /// A fresh, empty folder for one test.
    pub(crate) fn temp_dir(name: &str) -> PathBuf {
        crate::test_temp::dir(&format!("update-{name}-{:?}", std::thread::current().id()))
    }

    /// A key pair for signing test releases: (public key file text,
    /// secret key).
    pub(crate) fn test_key() -> (String, minisign::SecretKey) {
        let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        (kp.pk.to_box().unwrap().to_string(), kp.sk)
    }

    /// A signature file for `data`, with this trusted comment.
    pub(crate) fn sign(sk: &minisign::SecretKey, data: &[u8], comment: &str) -> String {
        minisign::sign(None, sk, std::io::Cursor::new(data), Some(comment), None)
            .unwrap()
            .to_string()
    }

    /// A tar archive of `(path, data, mode)`, ustar, written by hand from
    /// the layout (names up to 100 bytes; longer ones as a GNU `L` entry).
    pub(crate) fn tar(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
        fn header(name: &str, size: usize, mode: u32, kind: u8) -> [u8; 512] {
            let mut h = [0u8; 512];
            let n = name.as_bytes();
            h[..n.len().min(100)].copy_from_slice(&n[..n.len().min(100)]);
            h[100..107].copy_from_slice(format!("{mode:07o}").as_bytes());
            h[108..115].copy_from_slice(b"0000000");
            h[116..123].copy_from_slice(b"0000000");
            h[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
            h[136..147].copy_from_slice(b"00000000000");
            h[156] = kind;
            h[257..263].copy_from_slice(b"ustar\0");
            h[263..265].copy_from_slice(b"00");
            h[148..156].copy_from_slice(b"        ");
            let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
            h[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
            h
        }
        let mut out = Vec::new();
        let pad = |out: &mut Vec<u8>| out.resize(out.len().div_ceil(512) * 512, 0);
        for (name, data, mode) in files {
            if name.len() > 100 {
                let long = format!("{name}\0");
                out.extend_from_slice(&header("././@LongLink", long.len(), 0, b'L'));
                out.extend_from_slice(long.as_bytes());
                pad(&mut out);
            }
            let kind = if name.ends_with('/') { b'5' } else { b'0' };
            out.extend_from_slice(&header(name, data.len(), *mode, kind));
            out.extend_from_slice(data);
            pad(&mut out);
        }
        out.extend_from_slice(&[0u8; 1024]);
        out
    }

    /// `data` as a gzip file of stored DEFLATE blocks (valid, just not
    /// compressed), written from the gzip and DEFLATE layouts.
    pub(crate) fn gzip(data: &[u8]) -> Vec<u8> {
        let mut out = vec![0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 3];
        let chunks: Vec<&[u8]> = data.chunks(65_535).collect();
        if chunks.is_empty() {
            out.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
        }
        for (i, c) in chunks.iter().enumerate() {
            out.push(u8::from(i + 1 == chunks.len()));
            let len = c.len() as u16;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&(!len).to_le_bytes());
            out.extend_from_slice(c);
        }
        out.extend_from_slice(&sector64::inflate::crc32(data).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out
    }

    /// A ZIP of stored members, written from the ZIP layout.
    pub(crate) fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in files {
            let crc = sector64::inflate::crc32(data);
            let at = out.len() as u32;
            let mut fixed = Vec::new();
            fixed.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            fixed.extend_from_slice(&crc.to_le_bytes());
            fixed.extend_from_slice(&(data.len() as u32).to_le_bytes());
            fixed.extend_from_slice(&(data.len() as u32).to_le_bytes());
            fixed.extend_from_slice(&(name.len() as u16).to_le_bytes());
            fixed.extend_from_slice(&[0, 0]);
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&fixed);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            central.extend_from_slice(b"PK\x01\x02\x14\x00");
            central.extend_from_slice(&fixed);
            // Comment length, disk, internal and external attributes.
            central.extend_from_slice(&[0; 10]);
            central.extend_from_slice(&at.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let (cd_at, cd_len) = (out.len() as u32, central.len() as u32);
        out.extend_from_slice(&central);
        out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        let n = (files.len() as u16).to_le_bytes();
        out.extend_from_slice(&[n[0], n[1], n[0], n[1]]);
        out.extend_from_slice(&cd_len.to_le_bytes());
        out.extend_from_slice(&cd_at.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    /// A Linux package for `version`: the GUI, a tool, a doc and INSTALL.txt,
    /// as `build-linux.sh` lays it out.
    pub(crate) fn linux_package(version: &str, gui: &[u8]) -> Vec<u8> {
        let stem = Platform::Linux.stem(version);
        let p = |s: &str| format!("{stem}/{s}");
        let names = [
            p(""),
            p("bin/"),
            p("bin/sector64-gui"),
            p("bin/s64ls"),
            p("doc/README.md"),
            p("INSTALL.txt"),
        ];
        gzip(&tar(&[
            (&names[0], b"", 0o755),
            (&names[1], b"", 0o755),
            (&names[2], gui, 0o755),
            (&names[3], b"new s64ls", 0o755),
            (&names[4], b"new readme", 0o644),
            (&names[5], b"new install", 0o644),
        ]))
    }

    /// An installed Linux package for `version` in a new folder.
    pub(crate) fn installed_linux(name: &str) -> PathBuf {
        let root = temp_dir(name);
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::create_dir_all(root.join("doc")).unwrap();
        std::fs::write(root.join("bin/sector64-gui"), b"old gui").unwrap();
        std::fs::write(root.join("bin/s64ls"), b"old s64ls").unwrap();
        std::fs::write(root.join("doc/README.md"), b"old readme").unwrap();
        std::fs::write(root.join("INSTALL.txt"), b"old install").unwrap();
        std::fs::write(root.join("my-notes.txt"), b"mine").unwrap();
        root
    }

    /// A fake server's answers: path to status, body and claimed length.
    pub(crate) type Routes = HashMap<String, (u16, Vec<u8>, Option<usize>)>;

    /// A tiny HTTP server for one test: each path answers with its status
    /// and body. A `Some(n)` length claims `n` bytes whatever the body (a
    /// download cut short). Returns its base address.
    pub(crate) fn serve(routes: Routes) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                // Skip the headers.
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                }
                let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (status, body, len) =
                    routes
                        .get(&path)
                        .cloned()
                        .unwrap_or((404, b"not found".to_vec(), None));
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    len.unwrap_or(body.len())
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        base
    }

    /// GitHub's answer for a release at `base` with these files.
    pub(crate) fn github_json(base: &str, tag: &str, files: &[&str]) -> String {
        let assets: Vec<String> = files
            .iter()
            .map(|f| format!(r#"{{"name":"{f}","browser_download_url":"{base}/dl/{f}","size":1}}"#))
            .collect();
        format!(
            r#"{{"tag_name":"{tag}","name":"Sector64 {tag}","body":"What's new:\r\n- things","html_url":"{base}/page","assets":[{}]}}"#,
            assets.join(",")
        )
    }

    #[test]
    fn cadence_is_due_after_its_interval_and_off_never_is() {
        let day = 86_400;
        assert!(!Cadence::Off.due(0, 10 * day));
        assert!(Cadence::AtStart.due(10 * day, 10 * day));
        assert!(Cadence::Daily.due(0, day));
        assert!(!Cadence::Daily.due(day, 2 * day - 1));
        assert!(Cadence::Weekly.due(day, 8 * day));
        assert!(!Cadence::Weekly.due(day, 8 * day - 1));
        assert!(!Cadence::Monthly.due(day, 30 * day));
        assert!(Cadence::Monthly.due(day, 31 * day));
        // A clock set back counts as due.
        assert!(Cadence::Monthly.due(10 * day, 9 * day));
        for c in Cadence::ALL {
            assert_eq!(Cadence::from_code(c.code()), c);
        }
        assert_eq!(Cadence::from_code(200), Cadence::Off);
    }

    #[test]
    fn last_checked_reads_as_time_ago() {
        assert_eq!(ago(0, 100), "never");
        assert_eq!(ago(100, 130), "just now");
        assert_eq!(ago(100, 100 + 60), "1 minute ago");
        assert_eq!(ago(100, 100 + 7200), "2 hours ago");
        assert_eq!(ago(100, 100 + 86_400), "1 day ago");
        assert_eq!(ago(100, 100 + 9 * 86_400), "9 days ago");
        // A clock set back.
        assert_eq!(ago(500, 100), "just now");
    }

    #[test]
    fn release_notes_lose_their_markdown() {
        let md = "## What's new\r\n\r\n- **Signed** releases: see [the README](https://x/y#z).\n  * `s64ls` [sic]\n#No space";
        assert_eq!(
            notes_text(md),
            "What's new\n\n• Signed releases: see the README.\n  • s64ls [sic]\nNo space"
        );
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("1.0.21", "1.0.20"));
        assert!(is_newer("v1.0.10", "1.0.9"));
        assert!(is_newer("1.1", "1.0.99"));
        assert!(is_newer("2.0.0", "1.99.99"));
        assert!(!is_newer("1.0.20", "1.0.20"));
        assert!(!is_newer("v1.0.20", "1.0.20.0"));
        assert!(!is_newer("1.0.19", "1.0.20"));
        assert!(!is_newer("nightly", "1.0.20"));
        assert!(!is_newer("", "1.0.20"));
        assert!(!is_newer("1.0.x", "1.0.20"));
    }

    #[test]
    fn github_and_itch_answers_are_read() {
        let r = parse_github(&github_json(
            "http://h",
            "v1.0.21",
            &["a.zip", "a.zip.minisig"],
        ))
        .unwrap();
        assert_eq!(r.tag, "v1.0.21");
        assert_eq!(r.version(), "1.0.21");
        assert_eq!(r.page, "http://h/page");
        assert!(r.notes.contains("things"));
        assert_eq!(
            r.asset_url("a.zip.minisig"),
            Some("http://h/dl/a.zip.minisig")
        );
        assert_eq!(r.asset_url("b.zip"), None);
        assert!(parse_github("{}").is_err());
        assert!(parse_github("<html>rate limited</html>").is_err());
        assert_eq!(parse_itch(r#"{"latest":"1.0.21"}"#).unwrap(), "1.0.21");
        assert!(parse_itch(r#"{"errors":["not found"]}"#).is_err());
    }

    #[test]
    fn asset_names_match_the_release_workflow() {
        assert_eq!(
            Platform::Linux.asset("v1.0.21"),
            "sector64-1.0.21-x86_64-linux.tar.gz"
        );
        assert_eq!(
            Platform::Windows.asset("1.0.21"),
            "sector64-1.0.21-x86_64-windows.zip"
        );
        assert_eq!(
            Platform::Mac.asset("1.0.21"),
            "sector64-1.0.21-universal-macos.zip"
        );
        // The build scripts name them so.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packaging");
        for (script, part) in [
            ("build-linux.sh", "x86_64-linux"),
            ("build-windows.sh", "x86_64-windows"),
            ("build-macos.sh", "universal-macos"),
        ] {
            let text = std::fs::read_to_string(root.join(script)).unwrap();
            assert!(
                text.contains(&format!("NAME=\"sector64-$VER-{part}\"")),
                "{script}"
            );
        }
    }

    #[test]
    fn install_kind_is_worked_out_from_the_programs_place() {
        let yes = |_: &Path| true;
        let no = |_: &Path| false;
        // Linux package.
        let root = installed_linux("detect-linux");
        let exe = root.join("bin/sector64-gui");
        assert_eq!(
            detect(&exe, Some(Platform::Linux), &yes),
            InstallKind::Package {
                platform: Platform::Linux,
                root: root.clone(),
                app: None
            }
        );
        assert!(
            matches!(detect(&exe, Some(Platform::Linux), &no), InstallKind::Elsewhere(why) if why.contains("can't write"))
        );
        // Installed by the itch app.
        std::fs::write(root.join(".itch.toml"), b"").unwrap();
        assert_eq!(
            detect(&exe, Some(Platform::Linux), &yes),
            InstallKind::Itch {
                platform: Platform::Linux
            }
        );
        // ~/.local/bin from install.sh: no package around it.
        let local = temp_dir("detect-local");
        std::fs::create_dir_all(local.join("bin")).unwrap();
        assert!(matches!(
            detect(&local.join("bin/sector64-gui"), Some(Platform::Linux), &yes),
            InstallKind::Elsewhere(_)
        ));
        // Windows package.
        let win = temp_dir("detect-win");
        std::fs::write(win.join("README-WINDOWS.txt"), b"").unwrap();
        assert_eq!(
            detect(&win.join("Sector64.exe"), Some(Platform::Windows), &yes),
            InstallKind::Package {
                platform: Platform::Windows,
                root: win.clone(),
                app: None
            }
        );
        // Mac: in its package, and moved to Applications under another name.
        let mac = temp_dir("detect-mac");
        std::fs::write(mac.join("README-MACOS.txt"), b"").unwrap();
        let exe = mac.join("Sector64.app/Contents/MacOS/Sector64");
        assert_eq!(
            detect(&exe, Some(Platform::Mac), &yes),
            InstallKind::Package {
                platform: Platform::Mac,
                root: mac.clone(),
                app: None
            }
        );
        let apps = temp_dir("detect-apps");
        let exe = apps.join("My Sector64.app/Contents/MacOS/Sector64");
        assert_eq!(
            detect(&exe, Some(Platform::Mac), &yes),
            InstallKind::Package {
                platform: Platform::Mac,
                root: apps.clone(),
                app: Some("My Sector64.app".into())
            }
        );
        assert!(matches!(
            detect(&exe, None, &yes),
            InstallKind::Elsewhere(_)
        ));
        for d in [root, local, win, mac, apps] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn folder_writable_probes_and_tidies() {
        let d = temp_dir("writable");
        assert!(folder_writable(&d));
        assert!(!folder_writable(&d.join("missing")));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn signatures_need_our_key_the_same_bytes_and_the_exact_comment() {
        let (pk, sk) = test_key();
        let data = b"package bytes".to_vec();
        let name = "sector64-1.0.21-x86_64-linux.tar.gz";
        let good = sign(&sk, &data, &format!("sector64 v1.0.21 {name}"));
        verify(&data, &good, &pk, "v1.0.21", name).unwrap();
        // One byte changed.
        let mut bad = data.clone();
        bad[0] ^= 1;
        assert!(verify(&bad, &good, &pk, "v1.0.21", name)
            .unwrap_err()
            .contains("doesn't match"));
        // An older release's signed package passed off as the new one.
        let old = sign(&sk, &data, &format!("sector64 v1.0.20 {name}"));
        assert!(verify(&data, &old, &pk, "v1.0.21", name)
            .unwrap_err()
            .contains("something else"));
        // Another file's signature.
        let other = sign(&sk, &data, "sector64 v1.0.21 SHA256SUMS");
        assert!(verify(&data, &other, &pk, "v1.0.21", name).is_err());
        // Someone else's key.
        let (pk2, _) = test_key();
        assert!(verify(&data, &good, &pk2, "v1.0.21", name).is_err());
        // Rubbish, and a missing key.
        assert!(verify(&data, "not a signature", &pk, "v1.0.21", name).is_err());
        assert!(verify(&data, &good, "", "v1.0.21", name)
            .unwrap_err()
            .contains("public key"));
    }

    /// The `minisign` command, when it's installed, as an independent
    /// signer: what it signs, ours accepts, comment and all.
    #[test]
    fn signatures_from_the_minisign_tool_check() {
        if std::process::Command::new("minisign")
            .arg("-v")
            .output()
            .is_err()
        {
            eprintln!("skipped: minisign isn't installed");
            return;
        }
        let d = temp_dir("minisign-tool");
        let (pk, sk) = (d.join("k.pub"), d.join("k.key"));
        let ok = std::process::Command::new("minisign")
            .args(["-G", "-W", "-p"])
            .arg(&pk)
            .arg("-s")
            .arg(&sk)
            .output()
            .unwrap();
        assert!(
            ok.status.success(),
            "{}",
            String::from_utf8_lossy(&ok.stderr)
        );
        let file = d.join("sector64-1.0.21-x86_64-windows.zip");
        std::fs::write(&file, b"zip bytes").unwrap();
        // Signed by the release script itself.
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packaging/sign-release.sh");
        let out = std::process::Command::new("sh")
            .arg(&script)
            .arg(&d)
            .arg("v1.0.21")
            .arg(&sk)
            .arg(&pk)
            .env_remove("MINISIGN_PASSWORD")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let sig =
            std::fs::read_to_string(d.join("sector64-1.0.21-x86_64-windows.zip.minisig")).unwrap();
        let pub_text = std::fs::read_to_string(&pk).unwrap();
        verify(
            b"zip bytes",
            &sig,
            &pub_text,
            "v1.0.21",
            "sector64-1.0.21-x86_64-windows.zip",
        )
        .unwrap();
        assert!(verify(
            b"zip bytes",
            &sig,
            &pub_text,
            "v1.0.22",
            "sector64-1.0.21-x86_64-windows.zip"
        )
        .is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn linux_packages_unpack_with_their_modes() {
        let pkg = linux_package("1.0.21", b"new gui");
        let files = unpack(&pkg, Platform::Linux, "1.0.21").unwrap();
        let get = |p: &str| files.iter().find(|f| f.path == p).unwrap();
        assert_eq!(get("bin/sector64-gui").data, b"new gui");
        assert!(get("bin/sector64-gui").exec);
        assert!(!get("INSTALL.txt").exec);
        assert_eq!(files.len(), 4);
        // Not this version's package.
        assert!(unpack(&pkg, Platform::Linux, "1.0.22")
            .unwrap_err()
            .contains("outside"));
        // Damaged.
        let mut bad = pkg.clone();
        let n = bad.len();
        bad[n - 9] ^= 0xFF;
        assert!(unpack(&bad, Platform::Linux, "1.0.21").is_err());
        assert!(unpack(b"rubbish", Platform::Linux, "1.0.21").is_err());
    }

    #[test]
    fn unsafe_and_incomplete_packages_are_refused() {
        let stem = Platform::Linux.stem("1.0.21");
        let evil = format!("{stem}/../../evil");
        let pkg = gzip(&tar(&[(&evil, b"x", 0o644)]));
        assert!(unpack(&pkg, Platform::Linux, "1.0.21")
            .unwrap_err()
            .contains("unsafe"));
        let abs = gzip(&tar(&[("/etc/passwd", b"x", 0o644)]));
        assert!(unpack(&abs, Platform::Linux, "1.0.21").is_err());
        let doc = format!("{stem}/doc/README.md");
        let no_gui = gzip(&tar(&[(&doc, b"x", 0o644)]));
        assert!(unpack(&no_gui, Platform::Linux, "1.0.21")
            .unwrap_err()
            .contains("bin/sector64-gui"));
        // A long path (GNU long-name entry) is read whole.
        let long = format!("{stem}/share/{}/x.txt", "d".repeat(90));
        let gui = format!("{stem}/bin/sector64-gui");
        let files = untar(&tar(&[(&long, b"l", 0o644), (&gui, b"g", 0o755)]), &stem).unwrap();
        assert_eq!(files[0].path, format!("share/{}/x.txt", "d".repeat(90)));
    }

    #[test]
    fn zip_packages_unpack_with_the_programs_executable_on_a_mac() {
        let stem = Platform::Mac.stem("1.0.21");
        let names = [
            format!("{stem}/Sector64.app/Contents/MacOS/Sector64"),
            format!("{stem}/Sector64.app/Contents/Info.plist"),
            format!("{stem}/bin/s64ls"),
            format!("{stem}/README-MACOS.txt"),
        ];
        let pkg = zip(&[
            (&names[0], b"app"),
            (&names[1], b"plist"),
            (&names[2], b"tool"),
            (&names[3], b"readme"),
        ]);
        let files = unpack(&pkg, Platform::Mac, "1.0.21").unwrap();
        let exec: Vec<&str> = files
            .iter()
            .filter(|f| f.exec)
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(exec, ["Sector64.app/Contents/MacOS/Sector64", "bin/s64ls"]);
        let stem = Platform::Windows.stem("1.0.21");
        let exe = format!("{stem}/Sector64.exe");
        let files = unpack(&zip(&[(&exe, b"exe")]), Platform::Windows, "1.0.21").unwrap();
        assert_eq!(
            files,
            [PackageFile {
                path: "Sector64.exe".into(),
                data: b"exe".to_vec(),
                exec: false
            }]
        );
    }

    /// GNU tar and Python's zipfile, as independent writers: real packages
    /// made by the tools the release builds use unpack the same.
    #[test]
    fn packages_made_by_tar_and_zip_tools_unpack() {
        let d = temp_dir("tools");
        let stem = Platform::Linux.stem("1.0.21");
        let pkgdir = d.join(&stem);
        std::fs::create_dir_all(pkgdir.join("bin")).unwrap();
        std::fs::create_dir_all(pkgdir.join(format!("share/{}", "s".repeat(80)))).unwrap();
        std::fs::write(pkgdir.join("bin/sector64-gui"), vec![7u8; 300_000]).unwrap();
        set_exec(&pkgdir.join("bin/sector64-gui"), true).unwrap();
        std::fs::write(
            pkgdir.join(format!(
                "share/{}/completion-file-with-a-long-name",
                "s".repeat(80)
            )),
            b"c",
        )
        .unwrap();
        std::fs::write(pkgdir.join("INSTALL.txt"), b"how").unwrap();
        let tgz = d.join("p.tar.gz");
        match std::process::Command::new("tar")
            .arg("-C")
            .arg(&d)
            .arg("-czf")
            .arg(&tgz)
            .arg(&stem)
            .status()
        {
            Ok(s) if s.success() => {
                let files =
                    unpack(&std::fs::read(&tgz).unwrap(), Platform::Linux, "1.0.21").unwrap();
                assert_eq!(files.len(), 3);
                let gui = files.iter().find(|f| f.path == "bin/sector64-gui").unwrap();
                assert!(gui.exec && gui.data.len() == 300_000);
                assert!(files
                    .iter()
                    .any(|f| f.path.ends_with("completion-file-with-a-long-name")));
            }
            _ => eprintln!("skipped tar: not installed"),
        }
        let wstem = Platform::Windows.stem("1.0.21");
        let zpath = d.join("p.zip");
        let py = format!(
            "import zipfile,sys\nz=zipfile.ZipFile(sys.argv[1],'w',zipfile.ZIP_DEFLATED)\nz.writestr('{wstem}/','')\nz.writestr('{wstem}/Sector64.exe',b'MZ'*50000)\nz.writestr('{wstem}/README-WINDOWS.txt','hi')\nz.close()\n"
        );
        match std::process::Command::new("python3")
            .arg("-c")
            .arg(&py)
            .arg(&zpath)
            .status()
        {
            Ok(s) if s.success() => {
                let files =
                    unpack(&std::fs::read(&zpath).unwrap(), Platform::Windows, "1.0.21").unwrap();
                assert_eq!(files.len(), 2);
                assert_eq!(files[0].data.len(), 100_000);
            }
            _ => eprintln!("skipped zip: no python3"),
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn install_replaces_the_packages_files_and_leaves_the_rest() {
        let root = installed_linux("install");
        let files = unpack(
            &linux_package("1.0.21", b"new gui"),
            Platform::Linux,
            "1.0.21",
        )
        .unwrap();
        let program = install(&files, Platform::Linux, &root, None).unwrap();
        assert_eq!(program, root.join("bin/sector64-gui"));
        assert_eq!(
            std::fs::read(root.join("bin/sector64-gui")).unwrap(),
            b"new gui"
        );
        assert_eq!(
            std::fs::read(root.join("INSTALL.txt")).unwrap(),
            b"new install"
        );
        assert_eq!(std::fs::read(root.join("my-notes.txt")).unwrap(), b"mine");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &str| {
                std::fs::metadata(root.join(p))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777
            };
            assert_eq!(mode("bin/sector64-gui"), 0o755);
            assert_eq!(mode("INSTALL.txt"), 0o644);
        }
        // Nothing left over.
        let mut names: Vec<String> = std::fs::read_dir(&root)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["INSTALL.txt", "bin", "doc", "my-notes.txt"]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_failed_install_puts_every_file_back() {
        let root = installed_linux("rollback");
        let mut files = unpack(
            &linux_package("1.0.21", b"new gui"),
            Platform::Linux,
            "1.0.21",
        )
        .unwrap();
        // A file the install can't place: its folder is a file.
        std::fs::write(root.join("blocker"), b"a file, not a folder").unwrap();
        files.push(PackageFile {
            path: "blocker/inside".into(),
            data: b"x".to_vec(),
            exec: false,
        });
        let err = install(&files, Platform::Linux, &root, None).unwrap_err();
        assert!(err.contains("wasn't changed"), "{err}");
        assert_eq!(
            std::fs::read(root.join("bin/sector64-gui")).unwrap(),
            b"old gui"
        );
        assert_eq!(std::fs::read(root.join("bin/s64ls")).unwrap(), b"old s64ls");
        assert_eq!(
            std::fs::read(root.join("INSTALL.txt")).unwrap(),
            b"old install"
        );
        assert!(!root.join(NEW_DIR).exists() && !root.join(OLD_DIR).exists());
        let _ = std::fs::remove_dir_all(root);
    }

    /// When an old file can't be put back either, it's kept, the message says
    /// where, and the next start doesn't clear it.
    #[test]
    fn old_files_that_cant_be_put_back_are_kept_and_named() {
        let root = installed_linux("stuck");
        let files = unpack(
            &linux_package("1.0.21", b"new gui"),
            Platform::Linux,
            "1.0.21",
        )
        .unwrap();
        // The program is moved aside, then its folder takes nothing.
        let program = root.join("bin/sector64-gui");
        let err = install_with(&files, Platform::Linux, &root, None, &|from, to| {
            if to == program {
                // Not even a copy.
                let _ = std::fs::create_dir(to);
                return Err(std::io::ErrorKind::PermissionDenied.into());
            }
            std::fs::rename(from, to)
        })
        .unwrap_err();
        assert!(!err.contains("wasn't changed"), "{err}");
        assert!(err.contains("bin/sector64-gui"), "{err}");
        let old = root.join(OLD_DIR);
        assert!(err.contains(&old.display().to_string()), "{err}");
        clean_up(&root);
        assert_eq!(
            std::fs::read(old.join("bin/sector64-gui")).unwrap(),
            b"old gui"
        );
        assert!(old.join(KEPT).exists());
        assert_eq!(
            std::fs::read(root.join("INSTALL.txt")).unwrap(),
            b"old install"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    /// Closing Sector64 stops an install that hasn't begun, and waits for
    /// one that has.
    #[test]
    fn leaving_stops_an_install_only_before_it_begins() {
        let p = Progress::default();
        p.set_stage(Stage::Checking);
        assert!(!p.leave());
        assert!(p.leaving.load(Ordering::SeqCst));
        p.set_stage(Stage::Installing);
        assert!(p.leave());
    }

    #[test]
    fn a_mac_app_on_its_own_gets_only_the_apps_files() {
        let apps = temp_dir("mac-alone");
        let app = apps.join("Sector64 Copy.app/Contents/MacOS");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("Sector64"), b"old").unwrap();
        let files = vec![
            PackageFile {
                path: "Sector64.app/Contents/MacOS/Sector64".into(),
                data: b"new".to_vec(),
                exec: true,
            },
            PackageFile {
                path: "bin/s64ls".into(),
                data: b"tool".to_vec(),
                exec: true,
            },
        ];
        let program = install(&files, Platform::Mac, &apps, Some("Sector64 Copy.app")).unwrap();
        assert_eq!(program, apps.join("Sector64 Copy.app"));
        assert_eq!(std::fs::read(app.join("Sector64")).unwrap(), b"new");
        assert!(!apps.join("bin").exists());
        let _ = std::fs::remove_dir_all(apps);
    }

    #[test]
    fn leftovers_of_an_earlier_update_are_cleared() {
        let root = temp_dir("leftovers");
        for d in [NEW_DIR, OLD_DIR, ".sector64-update-old-123"] {
            std::fs::create_dir_all(root.join(d).join("bin")).unwrap();
        }
        std::fs::write(root.join("keep.txt"), b"").unwrap();
        clean_up(&root);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    /// The whole job against a fake release server: check, download,
    /// signature, install.
    #[test]
    fn a_release_is_found_downloaded_checked_and_installed() {
        let (pk, sk) = test_key();
        let name = Platform::Linux.asset("1.0.21");
        let pkg = linux_package("1.0.21", b"new gui");
        let sig = sign(&sk, &pkg, &format!("sector64 v1.0.21 {name}"));
        let mut routes = HashMap::new();
        routes.insert(format!("/dl/{name}"), (200, pkg.clone(), None));
        routes.insert(format!("/dl/{name}.minisig"), (200, sig.into_bytes(), None));
        let base = serve(routes.clone());
        let json = github_json(&base, "v1.0.21", &[&name, &format!("{name}.minisig")]);
        routes.insert("/latest".into(), (200, json.into_bytes(), None));
        routes.insert(
            "/itch/linux".into(),
            (200, br#"{"latest":"1.0.21"}"#.to_vec(), None),
        );
        // A second server with the answer that names the first one's files.
        let api = serve(routes);
        let root = installed_linux("flow");
        let kind = InstallKind::Package {
            platform: Platform::Linux,
            root: root.clone(),
            app: None,
        };
        let found = fetch_latest(&kind, &format!("{api}/latest"), "").unwrap();
        let Found::GitHub(release) = found else {
            panic!()
        };
        assert_eq!(release.version(), "1.0.21");
        let itch = fetch_latest(
            &InstallKind::Itch {
                platform: Platform::Linux,
            },
            "",
            &format!("{api}/itch/"),
        )
        .unwrap();
        assert_eq!(itch, Found::Itch("1.0.21".into()));
        let progress = Progress::default();
        let program = download_and_install(&release, &kind, &pk, &progress).unwrap();
        assert_eq!(program, root.join("bin/sector64-gui"));
        assert_eq!(std::fs::read(&program).unwrap(), b"new gui");
        assert_eq!(progress.got.load(Ordering::Relaxed), pkg.len() as u64);
        assert_eq!(progress.stage(), Stage::Installing);
        let _ = std::fs::remove_dir_all(root);
    }

    /// What `running_copy` makes of a copy at `exe` with these variables.
    fn copy_at(exe: &Path, vars: &[(&str, &Path)], writable: bool) -> InstallKind {
        let var = |k: &str| {
            let (_, v) = vars.iter().find(|(n, _)| *n == k)?;
            Some(v.as_os_str().to_owned())
        };
        running_copy(exe, &var, &|_| writable)
    }

    #[test]
    fn appimages_and_flatpaks_are_told_apart_from_the_rest() {
        let file = Path::new("/home/me/Apps/My Sector64.AppImage");
        let mount = Path::new("/tmp/.mount_SectorAbC");
        let vars = [("APPIMAGE", file), ("APPDIR", mount)];
        let inside = mount.join("usr/bin/sector64-gui");
        assert_eq!(
            copy_at(&inside, &vars, true),
            InstallKind::Package {
                platform: Platform::AppImage,
                root: "/home/me/Apps".into(),
                app: Some("My Sector64.AppImage".into()),
            }
        );
        assert!(matches!(
            copy_at(&inside, &vars, false),
            InstallKind::Elsewhere(why) if why.contains("can't write to its folder (/home/me/Apps)")
        ));
        // Started by another program's AppImage, whose variables it
        // inherits: that file must never be replaced with Sector64.
        let root = installed_linux("inherited");
        let ours = root.join("bin/sector64-gui");
        for vars in [&vars[..], &vars[..1]] {
            assert_ne!(
                copy_at(&ours, vars, true),
                copy_at(&inside, &[("APPIMAGE", file), ("APPDIR", mount)], true)
            );
        }
        let _ = std::fs::remove_dir_all(root);
        let id = Path::new("io.github.gsargent70.Sector64");
        assert!(matches!(
            copy_at(Path::new("/app/bin/sector64-gui"), &[("FLATPAK_ID", id)], true),
            InstallKind::Elsewhere(why) if why.contains("Flatpak")
        ));
        #[cfg(target_os = "linux")]
        assert!(matches!(
            copy_at(Path::new("/usr/bin/sector64-gui"), &[], true),
            InstallKind::Elsewhere(why) if why.contains("package manager")
        ));
    }

    #[test]
    fn an_appimage_replaces_itself_whatever_its_called() {
        let (pk, sk) = test_key();
        assert_eq!(
            Platform::AppImage.asset("v1.0.26"),
            "sector64-1.0.26-x86_64.AppImage"
        );
        let name = Platform::AppImage.asset("1.0.26");
        let new = b"\x7fELF\x02\x01\x01\x00AI\x02 the new one".to_vec();
        let sig = sign(&sk, &new, &format!("sector64 v1.0.26 {name}"));
        let base = serve(HashMap::from([
            (format!("/dl/{name}"), (200, new.clone(), None)),
            (format!("/dl/{name}.minisig"), (200, sig.into_bytes(), None)),
        ]));
        let json = github_json(&base, "v1.0.26", &[&name, &format!("{name}.minisig")]);
        let release = parse_github(&json).unwrap();
        let root = temp_dir("appimage");
        let file = root.join("My Sector64.AppImage");
        std::fs::write(&file, b"old").unwrap();
        std::fs::write(root.join("holiday.jpg"), b"photo").unwrap();
        let kind = InstallKind::Package {
            platform: Platform::AppImage,
            root: root.clone(),
            app: Some("My Sector64.AppImage".into()),
        };
        let program = download_and_install(&release, &kind, &pk, &Progress::default()).unwrap();
        assert_eq!(program, file);
        assert_eq!(std::fs::read(&file).unwrap(), new);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        assert_eq!(std::fs::read(root.join("holiday.jpg")).unwrap(), b"photo");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        // Something else under that name isn't put in its place.
        let not = b"\x7fELF a plain program".as_slice();
        assert!(unpack(not, Platform::AppImage, "1.0.26").is_err());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn server_failures_leave_the_copy_alone_and_say_why() {
        let (pk, sk) = test_key();
        let name = Platform::Linux.asset("1.0.21");
        let pkg = linux_package("1.0.21", b"new gui");
        let good_sig = sign(&sk, &pkg, &format!("sector64 v1.0.21 {name}"));
        let (_, other_sk) = test_key();
        let forged = sign(&other_sk, &pkg, &format!("sector64 v1.0.21 {name}"));
        let cases: Vec<(&str, Routes, &str)> = vec![
            (
                "missing",
                HashMap::from([(
                    format!("/dl/{name}.minisig"),
                    (200, good_sig.clone().into_bytes(), None),
                )]),
                "error 404",
            ),
            (
                "cut-short",
                HashMap::from([
                    (
                        format!("/dl/{name}"),
                        (200, pkg[..pkg.len() / 2].to_vec(), Some(pkg.len())),
                    ),
                    (
                        format!("/dl/{name}.minisig"),
                        (200, good_sig.clone().into_bytes(), None),
                    ),
                ]),
                "",
            ),
            (
                "forged",
                HashMap::from([
                    (format!("/dl/{name}"), (200, pkg.clone(), None)),
                    (
                        format!("/dl/{name}.minisig"),
                        (200, forged.into_bytes(), None),
                    ),
                ]),
                "doesn't match",
            ),
        ];
        for (label, routes, want) in cases {
            let base = serve(routes);
            let release = parse_github(&github_json(
                &base,
                "v1.0.21",
                &[&name, &format!("{name}.minisig")],
            ))
            .unwrap();
            let root = installed_linux(&format!("fail-{label}"));
            let kind = InstallKind::Package {
                platform: Platform::Linux,
                root: root.clone(),
                app: None,
            };
            let err = download_and_install(&release, &kind, &pk, &Progress::default()).unwrap_err();
            assert!(err.contains(want), "{label}: {err}");
            assert_eq!(
                std::fs::read(root.join("bin/sector64-gui")).unwrap(),
                b"old gui",
                "{label}"
            );
            let _ = std::fs::remove_dir_all(root);
        }
        // A release without signatures isn't installed at all.
        let release =
            parse_github(&github_json("http://127.0.0.1:9", "v1.0.21", &[&name])).unwrap();
        let root = installed_linux("fail-unsigned");
        let kind = InstallKind::Package {
            platform: Platform::Linux,
            root: root.clone(),
            app: None,
        };
        let err = download_and_install(&release, &kind, &pk, &Progress::default()).unwrap_err();
        assert!(err.contains("no signature"), "{err}");
        // Nobody answering.
        let closed = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let err = fetch_latest(&kind, &format!("http://{closed}/latest"), "").unwrap_err();
        assert!(err.contains("couldn't reach GitHub"), "{err}");
        let _ = std::fs::remove_dir_all(root);
    }
}
