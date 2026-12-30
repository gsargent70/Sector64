//! One running copy (APP-55): files opened from the file manager go to the
//! Sector64 that's already running, as tabs.
//!
//! The running copy holds a lock on a file in the settings folder and listens
//! on this computer only (127.0.0.1), on a port and with a secret it writes
//! beside the lock, readable by this user. A copy started with files looks
//! there first: if one is listening, it hands the files over and ends before
//! any window opens. A lock goes when its program does, even if it crashed,
//! so nothing is ever left over to be fooled by.
//!
//! With the setting off a copy neither listens nor hands over.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

/// The setting's name in eframe's storage: true for separate windows.
pub(crate) const SETTING: &str = "separate_windows";
/// Starts a window of its own, whatever the setting.
pub(crate) const NEW_WINDOW: &str = "--new-window";
/// How long either side waits for the other.
const PATIENCE: Duration = Duration::from_secs(2);
/// The longest message taken: names, so far more than any real one.
const MAX_MESSAGE: u64 = 4 << 20;

/// What a copy being started finds.
pub(crate) enum Found {
    /// A running copy has taken the files.
    Handed,
    /// None is running; this lock makes it this one.
    Free(std::fs::File),
    /// One is running but didn't answer, or the folder can't be used.
    Alone,
}

fn lock_path(dir: &Path) -> PathBuf {
    dir.join("running.lock")
}

fn port_path(dir: &Path) -> PathBuf {
    dir.join("running.json")
}

/// Whether the settings saved in `dir` ask for separate windows. Read here
/// because it's needed before eframe starts.
pub(crate) fn separate_windows(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("app.ron"))
        .ok()
        .and_then(|s| ron::from_str::<std::collections::HashMap<String, String>>(&s).ok())
        .and_then(|kv| kv.get(SETTING).cloned())
        .is_some_and(|v| v.trim() == "true")
}

/// The desktop session this program is in: files go only to a window that's
/// on the same one.
fn session() -> String {
    ["WAYLAND_DISPLAY", "DISPLAY"]
        .into_iter()
        .filter_map(|k| std::env::var(k).ok())
        .collect::<Vec<_>>()
        .join(" ")
}

fn open_lock(dir: &Path) -> std::io::Result<std::fs::File> {
    std::fs::create_dir_all(dir)?;
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path(dir))
}

/// Look for a running copy, and hand it `files` if there are any.
pub(crate) fn find(dir: &Path, files: &[PathBuf]) -> Found {
    let Ok(lock) = open_lock(dir) else {
        return Found::Alone;
    };
    match lock.try_lock() {
        Ok(()) => return Found::Free(lock),
        Err(std::fs::TryLockError::WouldBlock) => {}
        Err(std::fs::TryLockError::Error(_)) => return Found::Alone,
    }
    if files.is_empty() {
        return Found::Alone;
    }
    // One that's just starting may not have said where it listens yet.
    let until = Instant::now() + PATIENCE;
    loop {
        match hand_over(dir, files) {
            Some(true) => return Found::Handed,
            Some(false) => return Found::Alone,
            None if Instant::now() > until => return Found::Alone,
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Send `files` to the copy listening: whether it took them, or `None` when
/// nothing answers there (yet).
fn hand_over(dir: &Path, files: &[PathBuf]) -> Option<bool> {
    let at: serde_json::Value =
        serde_json::from_slice(&std::fs::read(port_path(dir)).ok()?).ok()?;
    let port = u16::try_from(at["port"].as_u64()?).ok()?;
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut s = TcpStream::connect_timeout(&addr, PATIENCE).ok()?;
    s.set_read_timeout(Some(PATIENCE)).ok()?;
    s.set_write_timeout(Some(PATIENCE)).ok()?;
    let files: Option<Vec<String>> = files
        .iter()
        .map(|p| std::path::absolute(p).ok()?.to_str().map(str::to_string))
        .collect();
    // A name that isn't text can't be sent: open it here.
    let Some(files) = files else {
        return Some(false);
    };
    let message = serde_json::json!({
        "secret": at["secret"], "session": session(), "open": files,
    });
    writeln!(s, "{message}").ok()?;
    let mut answer = String::new();
    let _ = BufReader::new(s.take(16)).read_line(&mut answer);
    Some(answer == "ok\n")
}

/// 128 bits nobody else can guess: the keys of a new `RandomState` come from
/// the system's random numbers.
fn secret() -> String {
    use std::hash::BuildHasher;
    let keys = std::hash::RandomState::new();
    format!("{:016x}{:016x}", keys.hash_one(1u8), keys.hash_one(2u8))
}

type Queue = (mpsc::Sender<Vec<PathBuf>>, mpsc::Receiver<Vec<PathBuf>>);

/// This copy's side: the thread that listens, and the files it's been given.
#[derive(Default)]
pub(crate) struct OneCopy {
    /// The settings folder; none in tests that don't ask for it.
    dir: Option<PathBuf>,
    on: Arc<AtomicBool>,
    /// The window to wake when files arrive.
    ctx: Arc<Mutex<Option<egui::Context>>>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// One queue for as long as the program runs, so turning the setting
    /// off and on loses nothing already taken.
    files: Option<Queue>,
}

impl OneCopy {
    /// Listen from now on, in `dir`, with the lock [`find`] gave (or, while
    /// another copy has it, once that one ends).
    pub(crate) fn start(dir: PathBuf, lock: Option<std::fs::File>) -> OneCopy {
        let mut one = OneCopy {
            dir: Some(dir),
            ..Default::default()
        };
        one.listen(lock);
        one
    }

    /// A copy that isn't listening, but can be told to by the setting.
    pub(crate) fn off(dir: PathBuf) -> OneCopy {
        OneCopy {
            dir: Some(dir),
            ..Default::default()
        }
    }

    pub(crate) fn wake(&self, ctx: &egui::Context) {
        *self.ctx.lock().expect("never poisoned") = Some(ctx.clone());
    }

    fn listen(&mut self, lock: Option<std::fs::File>) {
        let Some(dir) = self.dir.clone() else {
            return;
        };
        self.on.store(true, Ordering::SeqCst);
        // One turned off while it waited for the lock is still there, and
        // goes on.
        if self.thread.as_ref().is_some_and(|t| !t.is_finished()) {
            return;
        }
        let tx = self.files.get_or_insert_with(mpsc::channel).0.clone();
        let (on, ctx) = (self.on.clone(), self.ctx.clone());
        self.thread = Some(std::thread::spawn(move || {
            let lock = match lock {
                Some(l) => l,
                None => {
                    let Ok(l) = open_lock(&dir) else { return };
                    if l.lock().is_err() {
                        return;
                    }
                    l
                }
            };
            if on.load(Ordering::SeqCst) {
                let _ = serve(&dir, &on, &ctx, &tx);
                let _ = std::fs::remove_file(port_path(&dir));
            }
            drop(lock);
        }));
    }

    /// The setting changed: start listening, or stop.
    pub(crate) fn set(&mut self, on: bool) {
        if on {
            self.listen(None);
        } else if self.on.swap(false, Ordering::SeqCst) {
            // The thread is waiting for a connection: give it one.
            if let Some(at) = self
                .dir
                .as_deref()
                .and_then(|d| std::fs::read(port_path(d)).ok())
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .and_then(|v| v["port"].as_u64())
                .and_then(|p| u16::try_from(p).ok())
            {
                let _ = TcpStream::connect_timeout(
                    &SocketAddr::from((Ipv4Addr::LOCALHOST, at)),
                    PATIENCE,
                );
            }
        }
    }

    /// The files handed over since last asked.
    pub(crate) fn take(&self) -> Vec<PathBuf> {
        self.files
            .iter()
            .flat_map(|(_, rx)| rx.try_iter())
            .flatten()
            .collect()
    }
}

/// Say where to find this copy, readable by this user only.
fn announce(dir: &Path, port: u16, secret: &str) -> std::io::Result<()> {
    let new = dir.join("running.new");
    let _ = std::fs::remove_file(&new);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let text = serde_json::json!({ "port": port, "secret": secret }).to_string();
    opts.open(&new)?.write_all(text.as_bytes())?;
    std::fs::rename(new, port_path(dir))
}

/// Take files from other copies until the setting is turned off.
fn serve(
    dir: &Path,
    on: &AtomicBool,
    ctx: &Mutex<Option<egui::Context>>,
    tx: &mpsc::Sender<Vec<PathBuf>>,
) -> std::io::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let secret = secret();
    announce(dir, listener.local_addr()?.port(), &secret)?;
    for s in listener.incoming() {
        if !on.load(Ordering::SeqCst) {
            break;
        }
        let Ok(s) = s else { continue };
        let Some(files) = receive(&s, &secret) else {
            continue;
        };
        if tx.send(files).is_err() {
            break;
        }
        let _ = (&s).write_all(b"ok\n");
        if let Some(ctx) = ctx.lock().expect("never poisoned").as_ref() {
            ctx.request_repaint();
        }
    }
    Ok(())
}

/// One message: the files in it, if it knows the secret and comes from this
/// desktop session.
fn receive(s: &TcpStream, secret: &str) -> Option<Vec<PathBuf>> {
    s.set_read_timeout(Some(PATIENCE)).ok()?;
    s.set_write_timeout(Some(PATIENCE)).ok()?;
    let mut line = String::new();
    BufReader::new(s.take(MAX_MESSAGE))
        .read_line(&mut line)
        .ok()?;
    let m: serde_json::Value = serde_json::from_str(&line).ok()?;
    if m["secret"].as_str() != Some(secret) || m["session"].as_str() != Some(&session()) {
        return None;
    }
    let open = m["open"].as_array()?;
    open.iter().map(|p| p.as_str().map(PathBuf::from)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_for(one: &OneCopy) -> Vec<PathBuf> {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            let got = one.take();
            if !got.is_empty() {
                return got;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Vec::new()
    }

    /// As the other copy gets it: Windows adds the drive.
    fn full(files: &[PathBuf]) -> Vec<PathBuf> {
        files
            .iter()
            .map(|p| std::path::absolute(p).unwrap())
            .collect()
    }

    fn first(dir: &Path) -> OneCopy {
        let Found::Free(lock) = find(dir, &[]) else {
            panic!("nothing is running");
        };
        OneCopy::start(dir.to_path_buf(), Some(lock))
    }

    #[test]
    fn files_go_to_the_running_copy() {
        let dir = crate::test_temp::dir("one-copy");
        let one = first(&dir);
        let files = [
            PathBuf::from("/a/spaced \"name\"\n.d64"),
            "/b/ünï.d81".into(),
        ];
        assert!(matches!(find(&dir, &files), Found::Handed));
        assert_eq!(wait_for(&one), full(&files));
        // A relative name is where the new copy was started, not the old.
        assert!(matches!(find(&dir, &["x.d64".into()]), Found::Handed));
        assert_eq!(
            wait_for(&one),
            [std::env::current_dir().unwrap().join("x.d64")]
        );
        // Started without files, a copy opens as usual.
        assert!(matches!(find(&dir, &[]), Found::Alone));
    }

    /// Several copies started at the same moment, as a file manager does
    /// with several files chosen: one is first, and the rest find it even
    /// though it has only just started.
    #[test]
    fn copies_started_together_make_one() {
        let dir = crate::test_temp::dir("one-copy-together");
        let found: Vec<Found> = std::thread::scope(|s| {
            let started: Vec<_> = (0..8)
                .map(|i| {
                    let dir = &dir;
                    s.spawn(move || match find(dir, &[format!("/f{i}").into()]) {
                        Found::Free(lock) => {
                            std::thread::sleep(Duration::from_millis(200));
                            let one = OneCopy::start(dir.clone(), Some(lock));
                            let mut got = 0;
                            while got < 7 {
                                let n = wait_for(&one).len();
                                assert!(n > 0, "only {got} came");
                                got += n;
                            }
                            Found::Alone
                        }
                        other => other,
                    })
                })
                .collect();
            started.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let handed = found.iter().filter(|f| matches!(f, Found::Handed));
        assert_eq!(handed.count(), 7);
    }

    #[test]
    fn turned_off_it_lets_go_and_on_again_it_takes_files() {
        let dir = crate::test_temp::dir("one-copy-off");
        let mut one = first(&dir);
        assert!(matches!(find(&dir, &["/a".into()]), Found::Handed));
        one.set(false);
        one.thread.take().unwrap().join().unwrap();
        assert!(!port_path(&dir).exists());
        // (Another test starting a program shares the lock with it for a
        // moment, between its fork and its exec.)
        let until = Instant::now() + Duration::from_secs(5);
        let lock = loop {
            match find(&dir, &[]) {
                Found::Free(lock) => break lock,
                _ => assert!(Instant::now() < until, "it still has the lock"),
            }
        };
        // Another copy has it now: this one waits, and follows when it ends.
        one.set(true);
        std::thread::sleep(Duration::from_millis(100));
        drop(lock);
        let until = Instant::now() + Duration::from_secs(5);
        while !port_path(&dir).exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(find(&dir, &["/b".into()]), Found::Handed));
        // Nothing it took before was lost.
        assert_eq!(wait_for(&one), full(&["/a".into(), "/b".into()]));
    }

    /// What isn't from a copy of this user's is left unanswered: a wrong
    /// secret, a web page's request, another desktop's, or nothing at all.
    #[test]
    fn strangers_open_nothing() {
        let dir = crate::test_temp::dir("one-copy-strangers");
        let one = first(&dir);
        let until = Instant::now() + Duration::from_secs(5);
        while !port_path(&dir).exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let at: serde_json::Value =
            serde_json::from_slice(&std::fs::read(port_path(&dir)).unwrap()).unwrap();
        let port = at["port"].as_u64().unwrap() as u16;
        let good = at["secret"].as_str().unwrap();
        let here = session();
        for message in [
            format!(r#"{{"secret":"x","session":"{here}","open":["/a"]}}"#),
            format!(r#"{{"secret":"{good}","session":"elsewhere","open":["/a"]}}"#),
            format!(r#"{{"secret":"{good}","session":"{here}","open":[7]}}"#),
            "POST / HTTP/1.1".into(),
            String::new(),
        ] {
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            writeln!(s, "{message}").unwrap();
            let mut answer = String::new();
            let _ = s.read_to_string(&mut answer);
            assert_eq!(answer, "", "{message}");
        }
        assert!(one.take().is_empty());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(port_path(&dir))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // And it still answers its own.
        assert!(matches!(find(&dir, &["/a".into()]), Found::Handed));
    }

    /// The setting is read from the file eframe writes.
    #[test]
    fn the_saved_setting_is_read_before_the_window_opens() {
        let dir = crate::test_temp::dir("one-copy-setting");
        assert!(!separate_windows(&dir));
        for (value, want) in [("true", true), ("false", false)] {
            let kv = std::collections::HashMap::from([
                ("recent_files".to_string(), "[\"a\"]".to_string()),
                (SETTING.to_string(), value.to_string()),
            ]);
            std::fs::write(dir.join("app.ron"), ron::to_string(&kv).unwrap()).unwrap();
            assert_eq!(separate_windows(&dir), want);
        }
        std::fs::write(dir.join("app.ron"), "damaged").unwrap();
        assert!(!separate_windows(&dir));
    }
}
