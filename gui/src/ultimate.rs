//! Sending to an Ultimate over its network (TOOL-04): a 1541 Ultimate-II+,
//! an Ultimate 64 or a C64 Ultimate, through the REST API its firmware
//! serves on port 80. This is the logic: the addresses, the requests and
//! what the answers mean. The window and its background job are in
//! `ultimate_ui.rs`.
//!
//! What's used, from the firmware's published API:
//! - `GET /v1/info` (product, firmware version, host name), or on older
//!   firmware `GET /v1/version`;
//! - `POST /v1/runners:run_prg`, the program as the request's body: it's
//!   loaded into the C64's memory and run;
//! - `POST /v1/drives/a:mount?type=d64&mode=readonly`, the image as the
//!   body: it's put in the drive. Types are `d64`, `d71` and `d81` here;
//!   modes are `readonly`, `readwrite` and `unlinked` (writable, with the
//!   changes kept only until the disk is taken out).
//! - Every answer is JSON with an `errors` list; a network password, when
//!   the device has one, goes in the `X-Password` header, and a wrong or
//!   missing one answers 403.

use std::time::Duration;

use sector64::geometry::Geometry;
use sector64::Disk;

/// Where the device is, and its network password ("" for none).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) address: String,
    pub(crate) password: String,
}

/// What a device says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Info {
    pub(crate) product: String,
    pub(crate) firmware: String,
    pub(crate) hostname: String,
}

impl Info {
    /// "C64 Ultimate, firmware 1.2.1, named c64u".
    pub(crate) fn sentence(&self) -> String {
        let mut s = if self.product.is_empty() {
            "An Ultimate".to_string()
        } else {
            self.product.clone()
        };
        if !self.firmware.is_empty() {
            s += &format!(", firmware {}", self.firmware);
        }
        if !self.hostname.is_empty() {
            s += &format!(", named {}", self.hostname);
        }
        s
    }
}

/// How a mounted disk takes writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Programs can't write to it.
    #[default]
    ReadOnly,
    /// Programs can write, and the changes go when the disk is taken out.
    Unlinked,
}

impl Mode {
    fn word(self) -> &'static str {
        match self {
            Mode::ReadOnly => "readonly",
            Mode::Unlinked => "unlinked",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Mode::ReadOnly => "Read-only",
            Mode::Unlinked => "Writable (changes aren't kept)",
        }
    }
}

/// The start of every request's address, from what the user typed: a name
/// or number, with or without `http://` and a port.
pub(crate) fn base_url(address: &str) -> Result<String, String> {
    let a = address.trim().trim_end_matches('/');
    if a.is_empty() {
        return Err("Enter the Ultimate's address first (its name or IP number)".into());
    }
    if a.starts_with("https://") {
        return Err("An Ultimate answers on http://, not https://".into());
    }
    let host = a.strip_prefix("http://").unwrap_or(a);
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']');
    if host.is_empty() || !host.chars().all(plain) {
        return Err(format!(
            "\"{address}\" isn't an address: give the Ultimate's name or IP number"
        ));
    }
    Ok(format!("http://{host}"))
}

/// The kind of image an Ultimate's drive takes this disk as, or why it
/// doesn't take it.
pub(crate) fn disk_type(disk: &Disk) -> Result<&'static str, String> {
    match disk.geometry() {
        Geometry::Cbm1541 { .. } => Ok("d64"),
        Geometry::Cbm1571 => Ok("d71"),
        Geometry::Cbm1581 => Ok("d81"),
        Geometry::CmdNative { .. } => {
            Err("An Ultimate's drives don't take a CMD native disk".into())
        }
        Geometry::Cbm8050 | Geometry::Cbm8250 => {
            Err("An Ultimate's drives don't take an 8050 or 8250 disk".into())
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(&format!("Sector64/{}", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Duration::from_secs(5))
        .timeout(Duration::from_secs(60))
        // The password goes only to the address typed, never on to
        // wherever an answer points.
        .redirects(0)
        .build()
}

/// What went wrong with a request, in words for the status line.
fn failure(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(403, _) => {
            "The Ultimate refused: its network password is missing or wrong".into()
        }
        ureq::Error::Status(404, _) => {
            "That address answered, but not as an Ultimate does (its firmware may be too old \
             for network control, or its web remote control is off)"
                .into()
        }
        ureq::Error::Status(code, resp) => {
            let said = resp.into_string().ok().map(|b| errors_in(&b));
            match said {
                Some(errors) if !errors.is_empty() => {
                    format!("The Ultimate said: {}", errors.join("; "))
                }
                _ => format!("The Ultimate answered with error {code}"),
            }
        }
        ureq::Error::Transport(t) => format!("Couldn't reach the Ultimate ({t})"),
    }
}

/// The `errors` an answer lists.
fn errors_in(body: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    v["errors"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|e| e.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Send one request and give back the answer's JSON. An answer that lists
/// errors is a failure.
fn ask(
    t: &Target,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
) -> Result<serde_json::Value, String> {
    let url = format!("{}{path}", base_url(&t.address)?);
    let mut req = agent().request(method, &url);
    if !t.password.is_empty() {
        req = req.set("X-Password", &t.password);
    }
    let resp = match body {
        Some(b) => req
            .set("Content-Type", "application/octet-stream")
            .send_bytes(b),
        None => req.call(),
    }
    .map_err(failure)?;
    let text = resp
        .into_string()
        .map_err(|_| "The Ultimate's answer couldn't be read".to_string())?;
    let errors = errors_in(&text);
    if !errors.is_empty() {
        return Err(format!("The Ultimate said: {}", errors.join("; ")));
    }
    serde_json::from_str(&text)
        .map_err(|_| "That address answered, but not as an Ultimate does".to_string())
}

/// Ask the device what it is.
pub(crate) fn info(t: &Target) -> Result<Info, String> {
    let text = |v: &serde_json::Value, key: &str| v[key].as_str().unwrap_or("").to_string();
    match ask(t, "GET", "/v1/info", None) {
        Ok(v) => Ok(Info {
            product: text(&v, "product"),
            firmware: text(&v, "firmware_version"),
            hostname: text(&v, "hostname"),
        }),
        // Older firmware has no /v1/info: that it answers /v1/version is
        // enough to know it's there.
        Err(e) if e.starts_with("That address answered") => {
            let v = ask(t, "GET", "/v1/version", None)?;
            if v.get("version").is_none() {
                return Err(e);
            }
            Ok(Info::default())
        }
        Err(e) => Err(e),
    }
}

/// Load a program into the C64's memory and run it.
pub(crate) fn run_prg(t: &Target, prg: &[u8]) -> Result<(), String> {
    if prg.len() < 3 {
        return Err("That file is too short to be a program".into());
    }
    ask(t, "POST", "/v1/runners:run_prg", Some(prg)).map(|_| ())
}

/// Put a disk image in drive `drive` ('a' or 'b').
pub(crate) fn mount(
    t: &Target,
    drive: char,
    kind: &str,
    mode: Mode,
    image: &[u8],
) -> Result<(), String> {
    let path = format!("/v1/drives/{drive}:mount?type={kind}&mode={}", mode.word());
    ask(t, "POST", &path, Some(image)).map(|_| ())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::{Arc, Mutex};

    /// What a fake Ultimate was sent.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct Seen {
        pub(crate) method: String,
        pub(crate) path: String,
        pub(crate) password: Option<String>,
        pub(crate) kind: Option<String>,
        pub(crate) body: Vec<u8>,
    }

    /// A fake Ultimate: it answers as the firmware's API does, wants
    /// `password` when one is given, and keeps what it was sent. `old`
    /// firmware has no `/v1/info`. Returns its address.
    pub(crate) fn ultimate(password: &'static str, old: bool) -> (String, Arc<Mutex<Vec<Seen>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let mut words = line.split_whitespace();
                let method = words.next().unwrap_or("").to_string();
                let path = words.next().unwrap_or("").to_string();
                let (mut length, mut given, mut kind) = (0usize, None, None);
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                    let (name, value) = h.split_once(':').unwrap_or((&h, ""));
                    let value = value.trim().to_string();
                    match name.to_ascii_lowercase().as_str() {
                        "content-length" => length = value.parse().unwrap_or(0),
                        "x-password" => given = Some(value),
                        "content-type" => kind = Some(value),
                        _ => {}
                    }
                }
                let mut body = vec![0u8; length];
                let _ = reader.read_exact(&mut body);
                let route = path.split('?').next().unwrap_or("");
                let (status, answer) = if !password.is_empty() && given.as_deref() != Some(password)
                {
                    (403, r#"{"errors":["Forbidden."]}"#.to_string())
                } else {
                    match (method.as_str(), route) {
                        ("GET", "/v1/info") if !old => (
                            200,
                            r#"{"product":"C64 Ultimate","firmware_version":"1.2.1","hostname":"c64u","errors":[]}"#
                                .to_string(),
                        ),
                        ("GET", "/v1/version") => {
                            (200, r#"{"version":"0.1","errors":[]}"#.to_string())
                        }
                        ("POST", "/v1/runners:run_prg") => (200, r#"{"errors":[]}"#.to_string()),
                        ("POST", "/v1/drives/a:mount" | "/v1/drives/b:mount") => {
                            // As the firmware does: an image of the wrong
                            // size for its type is an error in a 200.
                            let fits = match path.split("type=").nth(1).map(|t| &t[..3]) {
                                Some("d64") => body.len() >= 174_848 && body.len() < 210_000,
                                Some("d71") => body.len() >= 349_696 && body.len() < 352_000,
                                Some("d81") => body.len() >= 819_200 && body.len() < 823_000,
                                _ => false,
                            };
                            if fits {
                                (200, r#"{"errors":[]}"#.to_string())
                            } else {
                                (200, r#"{"errors":["Could not mount image"]}"#.to_string())
                            }
                        }
                        _ => (404, "<html>Not found</html>".to_string()),
                    }
                };
                log.lock().unwrap().push(Seen {
                    method,
                    path,
                    password: given,
                    kind,
                    body,
                });
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    answer.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(answer.as_bytes());
            }
        });
        (address, seen)
    }

    fn target(address: &str, password: &str) -> Target {
        Target {
            address: address.into(),
            password: password.into(),
        }
    }

    #[test]
    fn addresses_are_taken_as_typed_or_refused() {
        assert_eq!(base_url(" c64u ").unwrap(), "http://c64u");
        assert_eq!(base_url("192.168.1.64").unwrap(), "http://192.168.1.64");
        assert_eq!(
            base_url("http://c64u.local:8080/").unwrap(),
            "http://c64u.local:8080"
        );
        assert_eq!(base_url("[fe80::1]").unwrap(), "http://[fe80::1]");
        assert!(base_url("")
            .unwrap_err()
            .starts_with("Enter the Ultimate's address"));
        assert!(base_url("https://c64u")
            .unwrap_err()
            .contains("not https://"));
        for bad in ["c64u/v1/info", "my ultimate", "a@b", "c64u?x=1"] {
            assert!(
                base_url(bad).unwrap_err().contains("isn't an address"),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_device_says_what_it_is() {
        let (address, seen) = ultimate("", false);
        let i = info(&target(&address, "")).unwrap();
        assert_eq!(i.sentence(), "C64 Ultimate, firmware 1.2.1, named c64u");
        let seen = seen.lock().unwrap().clone();
        assert_eq!(
            (seen[0].method.as_str(), seen[0].path.as_str()),
            ("GET", "/v1/info")
        );
        assert_eq!(seen[0].password, None, "no password, no header");

        // Older firmware only knows /v1/version.
        let (address, _) = ultimate("", true);
        assert_eq!(
            info(&target(&address, "")).unwrap().sentence(),
            "An Ultimate"
        );
    }

    #[test]
    fn a_program_and_a_disk_are_sent_whole() {
        let (address, seen) = ultimate("secret", false);
        let t = target(&format!("http://{address}/"), "secret");
        let prg: Vec<u8> = [1, 8]
            .into_iter()
            .chain((0..=255).cycle().take(5000))
            .collect();
        run_prg(&t, &prg).unwrap();
        let disk = Disk::format_d81("BIG", "81");
        mount(
            &t,
            'b',
            disk_type(&disk).unwrap(),
            Mode::Unlinked,
            disk.image_bytes(),
        )
        .unwrap();
        let d64 = Disk::format("SMALL", "64");
        mount(&t, 'a', "d64", Mode::ReadOnly, d64.image_bytes()).unwrap();

        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen[0].method, "POST");
        assert_eq!(seen[0].path, "/v1/runners:run_prg");
        assert_eq!(seen[0].password.as_deref(), Some("secret"));
        assert_eq!(seen[0].kind.as_deref(), Some("application/octet-stream"));
        assert!(seen[0].body == prg);
        assert_eq!(seen[1].path, "/v1/drives/b:mount?type=d81&mode=unlinked");
        assert!(seen[1].body == disk.image_bytes());
        assert_eq!(seen[2].path, "/v1/drives/a:mount?type=d64&mode=readonly");
        assert!(seen[2].body == d64.image_bytes());
    }

    #[test]
    fn failures_say_what_happened() {
        let (address, seen) = ultimate("secret", false);
        for wrong in ["", "guess"] {
            assert_eq!(
                run_prg(&target(&address, wrong), &[1, 8, 0]).unwrap_err(),
                "The Ultimate refused: its network password is missing or wrong"
            );
        }
        let t = target(&address, "secret");
        // The device's own words, when it gives an error.
        assert_eq!(
            mount(&t, 'a', "d81", Mode::ReadOnly, &[0; 1000]).unwrap_err(),
            "The Ultimate said: Could not mount image"
        );
        assert_eq!(
            run_prg(&t, &[1]).unwrap_err(),
            "That file is too short to be a program"
        );
        assert_eq!(
            seen.lock().unwrap().len(),
            3,
            "the short program wasn't sent"
        );

        // Something else at that address.
        let web = crate::update::tests::serve(Default::default());
        let e = info(&target(&web, "")).unwrap_err();
        assert!(
            e.starts_with("That address answered, but not as an Ultimate does"),
            "{e}"
        );
        // Nothing there at all.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let gone = closed.local_addr().unwrap().to_string();
        drop(closed);
        let e = info(&target(&gone, "")).unwrap_err();
        assert!(e.starts_with("Couldn't reach the Ultimate ("), "{e}");
        assert!(info(&target("", ""))
            .unwrap_err()
            .starts_with("Enter the Ultimate's address"));
    }

    /// An answer that points somewhere else isn't followed, so the
    /// password never reaches another address.
    #[test]
    fn the_password_isnt_carried_to_where_an_answer_points() {
        let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        other.set_nonblocking(true).unwrap();
        let there = other.local_addr().unwrap();
        let first = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = first.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            let (mut stream, _) = first.accept().unwrap();
            let mut line = String::new();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let answer = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://{there}/v1/info\r\n\
                 Content-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(answer.as_bytes()).unwrap();
        });
        let e = info(&target(&address, "secret")).unwrap_err();
        assert!(!e.is_empty());
        std::thread::sleep(Duration::from_millis(200));
        assert!(other.accept().is_err(), "the redirect was followed");
    }

    #[test]
    fn disks_an_ultimate_cant_take_are_refused() {
        assert_eq!(disk_type(&Disk::format("A", "01")), Ok("d64"));
        assert_eq!(disk_type(&Disk::format_d71("A", "01")), Ok("d71"));
        assert_eq!(disk_type(&Disk::format_d81("A", "01")), Ok("d81"));
        assert_eq!(
            disk_type(&Disk::format_d80("A", "01")).unwrap_err(),
            "An Ultimate's drives don't take an 8050 or 8250 disk"
        );
    }

    /// A real Ultimate at `$S64_ULTIMATE` (password `$S64_ULTIMATE_PASSWORD`,
    /// if it has one), run by hand: it says what it is, runs a one-line
    /// program and gets a test disk in drive A, read-only. The disk that
    /// was in that drive comes out.
    /// `cargo test -p sector64-gui on_a_real_ultimate -- --ignored --nocapture`
    #[test]
    #[ignore = "needs an Ultimate on the network"]
    fn on_a_real_ultimate_a_program_runs_and_a_disk_goes_in() {
        let address = std::env::var("S64_ULTIMATE").expect("set S64_ULTIMATE");
        let password = std::env::var("S64_ULTIMATE_PASSWORD").unwrap_or_default();
        let t = target(&address, &password);
        println!("{}", info(&t).unwrap().sentence());

        // 10 PRINT "SECTOR64 SAYS HELLO"
        let mut line = vec![10, 0, 0x99, b'"'];
        line.extend_from_slice(b"SECTOR64 SAYS HELLO");
        line.extend_from_slice(&[b'"', 0]);
        let next = 0x0801 + 2 + line.len() as u16;
        let mut prg = vec![0x01, 0x08];
        prg.extend_from_slice(&next.to_le_bytes());
        prg.extend_from_slice(&line);
        prg.extend_from_slice(&[0, 0]);
        run_prg(&t, &prg).unwrap();

        let mut disk = Disk::format("SECTOR64 TEST", "64");
        disk.write_file("HELLO", sector64::FileType::Prg, &prg)
            .unwrap();
        mount(
            &t,
            'a',
            disk_type(&disk).unwrap(),
            Mode::ReadOnly,
            disk.as_bytes(),
        )
        .unwrap();
    }
}
