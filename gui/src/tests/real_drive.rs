//! Real drives (TOOL-03), with fake OpenCBM and nibtools programs.

use super::*;
use crate::drive_ui::Pending;

/// TOOL-03: a folder of fake OpenCBM tools (shell scripts), for the Real
/// Drive jobs. Each logs its arguments to `<tool>.args` beside it. A tool
/// the test doesn't give is one that fails, so no test can reach the real
/// ones on the PATH, and the drive behind them.
#[cfg(unix)]
fn fake_drive_tools(tag: &str, scripts: &[(&str, &str)]) -> (PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let d = scratch(tag);
    let tools = d.join("tools");
    std::fs::create_dir_all(&tools).unwrap();
    let missing = [
        "cbmctrl",
        "cbmformat",
        "d64copy",
        "imgcopy",
        "nibread",
        "nibwrite",
        "nibconv",
    ]
    .into_iter()
    .filter(|t| !scripts.iter().any(|(name, _)| name == t))
    .map(|t| (t, "exit 1"));
    for (name, body) in scripts.iter().copied().chain(missing) {
        let p = tools.join(name);
        std::fs::write(
            &p,
            format!("#!/bin/sh\necho \"$@\" > \"$(dirname \"$0\")/{name}.args\"\n{body}\n"),
        )
        .unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let temp = d.join("temp");
    std::fs::create_dir_all(&temp).unwrap();
    (tools, temp)
}

/// A fake cbmctrl that answers for a 1541's job queue: the disk in its
/// drive has the tracks in the file `tracks` beside it, separated by
/// spaces. Track numbers it was asked for go to `asked`.
#[cfg(unix)]
const FAKE_JOB_QUEUE: &str = r#"here="$(dirname "$0")"
case "$1 $3" in
"upload 0x0006") od -An -tu1 -N1 "$4" | tr -d ' \n' > "$here/track"; echo >> "$here/track"; cat "$here/track" >> "$here/asked" ;;
"upload 0x0000") od -An -tx1 "$4" | grep -q b0 || exit 1 ;;
"download 0x0000")
  case " $(cat "$here/tracks") " in
  *" $(cat "$here/track") "*) printf '\001' > "$5" ;;
  *) printf '\003' > "$5" ;;
  esac ;;
"command "*)
  echo "$4" >> "$here/sent"
  case "$4" in N0:*) echo '1 18 35' > "$here/tracks" ;; esac ;;
"status "*) cat "$here/status" 2>/dev/null || echo '00, ok,00,00' ;;
esac"#;

/// Poll the drive job until it ends (at most 20 s).
#[cfg(unix)]
fn finish_drive_job(app: &mut App) {
    finish_drive_job_within(app, 20);
}

#[cfg(unix)]
fn finish_drive_job_within(app: &mut App, seconds: u64) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    while app.drive.busy() {
        assert!(std::time::Instant::now() < until, "the job never ended");
        std::thread::sleep(std::time::Duration::from_millis(20));
        app.drive_poll(None);
    }
}

/// What d64copy prints as it copies (its progress line, redrawn with
/// carriage returns, and the count at the end), with the libudev line
/// systemd 262 adds on stderr.
#[cfg(unix)]
const FAKE_D64COPY_OUTPUT: &str = r#"echo "/usr/lib/libudev.so.1: undefined symbol: keyctl" >&2
printf '\r 1:                          0%%     0/683'
printf '\r 1: *********************   3%%    21/683'
printf '\r 1: *********************               \n'
printf '\r35: *****************     100%%   683/683'
printf '\n683 blocks copied.\n'"#;

#[cfg(unix)]
#[test]
fn write_to_drive_copies_the_open_disk_with_d64copy_and_cleans_up() {
    let body = format!("cp \"$1\" \"$(dirname \"$0\")/written.d64\"\n{FAKE_D64COPY_OUTPUT}");
    let (tools, temp) = fake_drive_tools("drive-write", &[("d64copy", &body)]);
    let mut app = app_with_disk();
    app.add("GAME".into(), b"\x01\x08\x0b\x08");
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive.unit = 9;
    let (format, name) = app.drive_write_plan().unwrap();
    assert_eq!(
        (format, name.as_str()),
        (drive::Format::D64(35), "disk.d64")
    );
    app.drive_write(None);
    finish_drive_job(&mut app);
    assert_eq!(app.status, "Writing disk.d64 to drive 9: done");
    let written = std::fs::read(tools.join("written.d64")).unwrap();
    assert_eq!(
        written,
        app.pane.map_disk().unwrap().image_bytes(),
        "the disk with its unsaved file"
    );
    let args = std::fs::read_to_string(tools.join("d64copy.args")).unwrap();
    assert_eq!(args.trim(), "disk.d64 9");
    let log = app.drive.console.lock().unwrap().console.text();
    assert!(log.contains("683 blocks copied."), "{log}");
    assert!(
        log.contains("35: *****************     100%   683/683"),
        "{log}"
    );
    assert!(!log.contains("keyctl"), "{log}");
    assert!(log.ends_with("Done."), "{log}");
    assert_eq!(
        std::fs::read_dir(&temp).unwrap().count(),
        0,
        "temp folder removed"
    );
}

#[cfg(unix)]
#[test]
fn read_from_drive_saves_the_image_and_opens_it() {
    // Writes a blank D64 as the disk "read", as d64copy would.
    let blank = scratch("drive-read-src").join("blank.d64");
    std::fs::write(&blank, Disk::format("FROM DRIVE", "FD").image_bytes()).unwrap();
    let body = format!(
        "for to; do :; done; cp '{}' \"$to\"\n{FAKE_D64COPY_OUTPUT}",
        blank.display()
    );
    let (tools, temp) = fake_drive_tools("drive-read", &[("d64copy", &body)]);
    let to = temp.parent().unwrap().join("read.d64");
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive_read(to.clone(), None);
    finish_drive_job(&mut app);
    // Opening it takes over the status line.
    assert_eq!(app.status, "Loading read.d64…");
    assert_eq!(std::fs::read(&to).unwrap(), std::fs::read(&blank).unwrap());
    assert_eq!(
        std::fs::read_to_string(tools.join("d64copy.args"))
            .unwrap()
            .trim(),
        "--no-warp 8 disk.d64"
    );
    let loading = app.loading.as_ref().expect("the image is being opened");
    assert_eq!(loading.path, to);
    assert_eq!(
        std::fs::read_dir(&temp).unwrap().count(),
        0,
        "temp folder removed"
    );

    // With unsaved changes, it opens beside them, asking nothing. A file
    // that's there is replaced whole, not written over: one who has the old
    // one open still reads all of it.
    let mut old = std::fs::File::open(&to).unwrap();
    std::fs::write(&blank, Disk::format("SECOND", "FD").image_bytes()).unwrap();
    let mut app = app_with_disk();
    app.add("GAME".into(), b"\x01\x08");
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive_read(to.clone(), None);
    finish_drive_job(&mut app);
    assert!(app.confirm.is_none());
    finish_loading(&mut app);
    assert_eq!(app.tabs.count(), 2);
    assert_eq!(app.pane.opened_path.as_deref(), to.to_str());
    assert!(app.tabs.others[0].is_dirty());
    let mut was = Vec::new();
    std::io::Read::read_to_end(&mut old, &mut was).unwrap();
    assert!(was == Disk::format("FROM DRIVE", "FD").image_bytes());
    assert_eq!(
        app.pane.disk.as_ref().unwrap().disk.header().unwrap().name,
        "SECOND"
    );
}

/// TOOL-11: in warp mode, d64copy waits forever for a track that isn't on
/// the floppy. Reading a 35-track floppy as 40 tracks finds that out first
/// and reads 35.
#[cfg(unix)]
#[test]
fn a_35_track_floppy_read_as_40_tracks_is_read_to_its_end() {
    let blank = scratch("drive-tracks-src").join("blank.d64");
    std::fs::write(&blank, Disk::format("FROM DRIVE", "FD").image_bytes()).unwrap();
    let body = format!(
        "for to; do :; done; cp '{}' \"$to\"\n{FAKE_D64COPY_OUTPUT}",
        blank.display()
    );
    let (tools, temp) = fake_drive_tools(
        "drive-tracks",
        &[("cbmctrl", FAKE_JOB_QUEUE), ("d64copy", &body)],
    );
    let to = temp.parent().unwrap().join("read.d64");
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive.read_format = drive::Format::D64(40);
    let log = |app: &App| app.drive.console.lock().unwrap().console.text();
    let args = || std::fs::read_to_string(tools.join("d64copy.args")).unwrap();

    std::fs::write(tools.join("tracks"), "1 18 35").unwrap();
    app.drive_read(to.clone(), None);
    finish_drive_job(&mut app);
    assert_eq!(args().trim(), "--no-warp 8 disk.d64");
    assert!(to.exists(), "{}", app.status);
    assert!(
        log(&app).contains("The disk ends at track 35, so 35 tracks are read, not 40."),
        "{}",
        log(&app)
    );
    assert_eq!(
        std::fs::read_to_string(tools.join("asked")).unwrap(),
        "18\n1\n35\n36\n37\n38\n39\n40\n"
    );

    std::fs::write(tools.join("tracks"), "1 18 35 36 37 38 39 40").unwrap();
    app.drive_read(to.clone(), None);
    finish_drive_job(&mut app);
    assert_eq!(args().trim(), "--no-warp -e 40 8 disk.d64");

    // A floppy with nothing on it says so, and nothing is copied.
    std::fs::write(tools.join("tracks"), "").unwrap();
    std::fs::remove_file(tools.join("d64copy.args")).unwrap();
    app.drive.read_format = drive::Format::D64(35);
    app.drive_read(to, None);
    finish_drive_job(&mut app);
    assert_eq!(
        app.status,
        "Reading drive 8 into read.d64: failed: there's no formatted disk in the drive"
    );
    assert!(!tools.join("d64copy.args").exists());
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn a_g64_is_read_with_nibread_then_converted_with_nibconv() {
    let (tools, temp) = fake_drive_tools(
        "drive-g64",
        &[
            (
                "nibread",
                "printf '\\n 1.0: (3:21) \\n17.0: (1:19) \\n41.0: (0:0)\\n'; echo NIB > \"$2\"",
            ),
            ("nibconv", "cat \"$1\" > \"$2\"; echo G64 >> \"$2\""),
        ],
    );
    let to = temp.parent().unwrap().join("protected.g64");
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive.read_format = drive::Format::G64;
    app.drive_read(to.clone(), None);
    finish_drive_job(&mut app);
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "NIB\nG64\n");
    let args = |t: &str| std::fs::read_to_string(tools.join(format!("{t}.args"))).unwrap();
    assert_eq!(args("nibread").trim(), "-D8 disk.nib");
    assert_eq!(args("nibconv").trim(), "disk.nib disk.g64");

    // TOOL-08: the NIB is kept beside the G64.
    let beside = to.with_extension("nib");
    assert_eq!(std::fs::read_to_string(&beside).unwrap(), "NIB\n");
    // One that's there already isn't replaced.
    std::fs::write(&beside, "mine").unwrap();
    app.drive_read(to.clone(), None);
    finish_drive_job(&mut app);
    assert_eq!(std::fs::read_to_string(&beside).unwrap(), "mine");
    let second = to.with_file_name("protected (2).nib");
    assert_eq!(std::fs::read_to_string(&second).unwrap(), "NIB\n");
    let log = app.drive.console.lock().unwrap().console.text();
    assert!(log.contains("The NIB is kept as "), "{log}");
    // Unticked, only the G64 is saved; the choice is remembered.
    std::fs::remove_file(&second).unwrap();
    app.drive.keep_nib = false;
    app.drive_read(to.clone(), None);
    finish_drive_job(&mut app);
    assert!(to.exists() && !second.exists());
    let mut store = MemStorage::default();
    eframe::App::save(&mut app, &mut store);
    assert!(!App::new(&[], Some(&store)).drive.keep_nib);
    assert!(App::new(&[], None).drive.keep_nib);
}

/// TOOL-16: an image that can't be saved where it was to go is the only copy
/// of a read that took minutes, so it's kept, and the program says where.
#[cfg(unix)]
#[test]
fn a_read_that_cant_be_saved_is_kept_and_named() {
    let (tools, temp) = fake_drive_tools(
        "drive-keep",
        &[
            ("nibread", "echo NIB > \"$2\""),
            ("nibconv", "cat \"$1\" > \"$2\"; echo G64 >> \"$2\""),
        ],
    );
    let dir = temp.parent().unwrap();
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive.read_format = drive::Format::G64;
    let kept = || -> Vec<PathBuf> {
        let in_temp = std::fs::read_dir(&temp).unwrap();
        in_temp.map(|e| e.unwrap().path()).collect()
    };

    // The folder it was to go in has gone.
    app.drive_read(dir.join("unplugged").join("disk.g64"), None);
    finish_drive_job(&mut app);
    let folders = kept();
    assert_eq!(folders.len(), 1);
    let image = folders[0].join("disk.g64");
    assert_eq!(std::fs::read_to_string(&image).unwrap(), "NIB\nG64\n");
    assert!(folders[0].join("disk.nib").exists());
    let image = image.display().to_string();
    assert!(app.status.contains("can't save"), "{}", app.status);
    assert!(app.status.contains(&image), "{}", app.status);
    let log = app.drive.console.lock().unwrap().console.text();
    assert!(log.contains(&image), "{log}");
    assert!(app.loading.is_none() && app.opening.paths.is_empty());

    // The next read, which can be saved, clears up after itself alone.
    app.drive_read(dir.join("fine.g64"), None);
    finish_drive_job(&mut app);
    assert_eq!(kept(), folders);

    // The G64 goes over one in a folder that takes no new files, so only
    // the NIB can't be saved.
    use std::os::unix::fs::PermissionsExt;
    let locked = dir.join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::write(locked.join("old.g64"), "old").unwrap();
    let mode = |m| std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    app.drive_read(locked.join("old.g64"), None);
    finish_drive_job(&mut app);
    mode(0o755);
    let saved = std::fs::read_to_string(locked.join("old.g64")).unwrap();
    assert_eq!(saved, "NIB\nG64\n");
    let new = kept().into_iter().find(|f| !folders.contains(f));
    let nib = new.expect("a second folder").join("disk.nib");
    assert!(nib.exists());
    let log = app.drive.console.lock().unwrap().console.text();
    assert!(log.contains(&nib.display().to_string()), "{log}");
}

#[cfg(unix)]
#[test]
fn a_drive_job_fails_on_the_tools_messages_even_when_they_exit_with_0() {
    let (tools, temp) = fake_drive_tools(
        "drive-fail",
        &[
            ("d64copy", "echo '[Fatal] drive 8 not present' >&2; exit 0"),
            ("nibread", "echo 'Floppy drive initialization failed'; exit 0"),
            // Never reached, but a G64 read won't start without it.
            ("nibconv", "exit 1"),
            ("cbmctrl", "echo '99, driver error,00,00'; echo 'cbmctrl: status: Resource temporarily unavailable' >&2; exit 1"),
        ],
    );
    let to = temp.parent().unwrap().join("never.d64");
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive_read(to.clone(), None);
    finish_drive_job(&mut app);
    assert_eq!(
        app.status,
        "Reading drive 8 into never.d64: failed: drive 8 not present"
    );
    assert!(!to.exists());
    assert!(app.loading.is_none());

    app.drive.read_format = drive::Format::G64;
    app.drive_read(to.with_extension("g64"), None);
    finish_drive_job(&mut app);
    assert!(
        app.status
            .ends_with("failed: Floppy drive initialization failed"),
        "{}",
        app.status
    );

    app.drive_run("Status of drive 9".into(), drive::status_steps(9), None);
    finish_drive_job(&mut app);
    // The last line it printed, from stdout or stderr, whichever came last.
    assert!(
        app.status
            .starts_with("Status of drive 9: failed: cbmctrl failed (exit code 1): "),
        "{}",
        app.status
    );
    let log = app.drive.console.lock().unwrap().console.text();
    assert!(log.contains("99, driver error,00,00"), "{log}");
}

/// imgcopy 0.4.99.104 segfaulted reading a real 1581 in warp mode; a tool
/// that crashes says so, rather than "was stopped" as Cancel does.
#[cfg(unix)]
#[test]
fn a_crashing_tool_is_reported_as_a_crash() {
    let (tools, temp) = fake_drive_tools(
        "drive-crash",
        &[(
            "imgcopy",
            "echo '[Info] copying tracks 1-80'; kill -SEGV $$",
        )],
    );
    let to = temp.parent().unwrap().join("never.d81");
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive.read_format = drive::Format::D81;
    app.drive_read(to.clone(), None);
    finish_drive_job(&mut app);
    assert!(
        app.status
            .ends_with("failed: imgcopy crashed: that's a fault in the tool, not the disk"),
        "{}",
        app.status
    );
    assert!(!to.exists());
    let args = std::fs::read_to_string(tools.join("imgcopy.args")).unwrap();
    assert!(args.starts_with("--no-warp -d 1581 8 "), "{args}");
}

#[cfg(unix)]
#[test]
fn cancel_interrupts_the_tool_so_it_can_reset_the_bus() {
    let (tools, temp) = fake_drive_tools(
        "drive-cancel",
        &[(
            "d64copy",
            "trap 'touch \"$(dirname \"$0\")/interrupted\"; exit 1' INT\n\
             printf '\\r 1: *   0%%     0/683'\n\
             i=0; while [ $i -lt 200 ]; do sleep 0.05; i=$((i+1)); done",
        )],
    );
    let mut app = app_with_disk();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive_write(None);
    assert!(app.drive.busy());
    // Wait for its first output, then cancel.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.drive.console.lock().unwrap().progress.is_none() {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    app.drive.cancel();
    finish_drive_job(&mut app);
    assert!(
        tools.join("interrupted").exists(),
        "it got Ctrl+C, not a kill"
    );
    assert!(app.status.contains("half written"), "{}", app.status);
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);

    // A read that's cancelled didn't touch the floppy.
    std::fs::remove_file(tools.join("interrupted")).unwrap();
    app.drive_read(temp.parent().unwrap().join("never.d64"), None);
    while app.drive.console.lock().unwrap().progress.is_none() {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    app.drive.cancel();
    finish_drive_job(&mut app);
    assert!(tools.join("interrupted").exists());
    assert!(app.status.ends_with("failed: cancelled"), "{}", app.status);
}

#[test]
fn write_to_drive_names_the_tool_a_g64_needs_and_refuses_cmd_disks() {
    let mut app = app_with_disk();
    app.pane.opened_path = Some("/somewhere/Protected.G64".into());
    assert_eq!(
        app.drive_write_plan(),
        Ok((drive::Format::D64(35), "Protected.d64".to_string())),
        "an editable disk is written as a D64"
    );
    // An empty G64: a header and no tracks.
    let mut g64 = b"GCR-1541\x00\x54\x40\x1f".to_vec();
    g64.resize(12 + 84 * 8, 0);
    app.pane.disk = None;
    app.pane.ro_disk = Some(Disk::load(g64).unwrap());
    app.pane.read_only_disk = true;
    assert_eq!(
        app.drive_write_plan(),
        Ok((drive::Format::G64, "Protected.g64".to_string()))
    );
    app.pane.ro_disk = None;
    app.pane.read_only_disk = false;
    app.pane.opened_path = None;
    assert!(app.drive_write_plan().unwrap_err().contains("open a disk"));
}

/// An open NIB or NBZ is written with nibwrite as what nibread got, not as
/// the D64 made from it.
#[cfg(unix)]
#[test]
fn an_open_nbz_is_written_as_its_nib() {
    let (tools, temp) = fake_drive_tools(
        "drive-nib",
        &[("nibwrite", "cp \"$2\" \"$(dirname \"$0\")/written.nib\"")],
    );
    let mut nib = b"MNIB-1541-RAW\x03\x00\x00\x02\x03".to_vec();
    nib.resize(0x100, 0);
    nib.resize(0x2100, 0x55);
    // Packed, with $00 as the marker.
    let mut nbz = vec![0u8];
    for &b in &nib {
        nbz.push(b);
        if b == 0 {
            nbz.push(0);
        }
    }
    let path = temp.parent().unwrap().join("Game.nbz");
    std::fs::write(&path, &nbz).unwrap();
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp;
    app.start_open(path, None);
    finish_loading(&mut app);
    assert_eq!(
        app.drive_write_plan(),
        Ok((drive::Format::Nib, "Game.nib".to_string()))
    );
    app.drive_write(None);
    finish_drive_job(&mut app);
    assert_eq!(app.status, "Writing Game.nib to drive 8: done");
    assert!(std::fs::read(tools.join("written.nib")).unwrap() == nib);
}

#[test]
fn the_real_drive_window_opens_from_tools_and_closes_with_esc() {
    let mut app = App::default();
    app.drive.show = true;
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |ctx| app.frame_ui(ctx));
    assert!(app.drive.show);
    let input = egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| app.frame_ui(ctx));
    assert!(!app.drive.show);
}

#[cfg(unix)]
#[test]
fn a_drive_error_fails_directory_and_commands_but_status_just_shows_it() {
    // Replies as the real drive gave them; `cbmctrl` exits with 0.
    let (tools, temp) = fake_drive_tools(
        "drive-dos",
        &[(
            "cbmctrl",
            "case \"$1\" in\n\
             dir) echo '74,drive not ready,00,00' ;;\n\
             command) ;;\n\
             status) cat \"$(dirname \"$0\")/status\" ;;\n\
             esac",
        )],
    );
    let run = |app: &mut App, title: &str, steps: Vec<drive::Step>| {
        app.drive_run(title.into(), steps, None);
        finish_drive_job(app);
    };
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp;
    std::fs::write(tools.join("status"), "21,read error,18,00\n").unwrap();
    run(&mut app, "Status of drive 8", drive::status_steps(8));
    assert_eq!(app.status, "Status of drive 8: 21,read error,18,00");
    run(&mut app, "Directory of drive 8", drive::dir_steps(8));
    assert_eq!(
        app.status,
        "Directory of drive 8: failed: the drive says 74,drive not ready,00,00"
    );
    std::fs::write(tools.join("status"), "31,syntax error,00,00\n").unwrap();
    run(&mut app, "Sending X", drive::command_steps(8, "x"));
    assert_eq!(
        app.status,
        "Sending X: failed: the drive says 31,syntax error,00,00"
    );
    std::fs::write(tools.join("status"), "00, ok,00,00\n").unwrap();
    run(
        &mut app,
        "Sending N0:TEST,01",
        drive::command_steps(8, "n0:test,01"),
    );
    assert_eq!(app.status, "Sending N0:TEST,01: 00, ok,00,00");
    let log = app.drive.console.lock().unwrap().console.text();
    assert!(log.ends_with("00, ok,00,00\nDone."), "{log}");
}

/// nibtools print with stdio and never flush: through a pipe, their lines
/// would all come at the end. A buffered C program stands in for nibread;
/// its track lines must show (and move the progress bar) while it runs.
/// Skipped without a C compiler or `stdbuf`.
#[cfg(unix)]
#[test]
fn nibtools_output_shows_as_it_comes_though_they_never_flush() {
    let (tools, temp) = fake_drive_tools("drive-buffered", &[("nibconv", "cat \"$1\" > \"$2\"")]);
    if drive::find_tool("stdbuf", "").is_none() {
        eprintln!("skipped: no stdbuf");
        return;
    }
    let halfway = tools.join("halfway");
    let src = tools.join("nibread.c");
    let program = r#"#include <stdio.h>
#include <unistd.h>
int main(int c, char **v) {
    for (int t = 1; t <= 41; t++) {
        printf("\n%4.1f: (3) 7669 [CBM OK]", (float)t);
        if (t == 20) { FILE *f = fopen(HALFWAY, "w"); fclose(f); sleep(2); }
    }
    FILE *f = fopen(v[c - 1], "w"); fputs("NIB", f); fclose(f);
    printf("\n");
    return 0;
}
"#;
    let define = format!("#define HALFWAY \"{}\"\n", halfway.display());
    std::fs::write(&src, define + program).unwrap();
    let built = std::process::Command::new("cc")
        .arg("-o")
        .arg(tools.join("nibread"))
        .arg(&src)
        .status();
    if !built.is_ok_and(|s| s.success()) {
        eprintln!("skipped: no C compiler");
        return;
    }
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive.read_format = drive::Format::G64;
    let to = temp.parent().unwrap().join("slow.g64");
    app.drive_read(to.clone(), None);
    // While it sleeps halfway, its first twenty tracks are already shown.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !halfway.exists() {
        assert!(std::time::Instant::now() < until, "it never got halfway");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
    {
        let sh = app.drive.console.lock().unwrap();
        assert!(
            sh.console.text().contains("19.0: (3)"),
            "{}",
            sh.console.text()
        );
        assert!(sh.progress.is_some_and(|p| p > 0.4), "{:?}", sh.progress);
    }
    finish_drive_job(&mut app);
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "NIB");
}

/// A tool's stdout and stderr are read at once; a line written in pieces
/// on one isn't broken up by the other (the log once showed "9c9, driver
/// error" with "cbmctrl" split around it).
#[cfg(unix)]
#[test]
fn lines_from_stdout_and_stderr_stay_whole() {
    let (tools, temp) = fake_drive_tools(
        "drive-lines",
        &[(
            "cbmctrl",
            "printf '9'; sleep 0.05; printf 'c' >&2; sleep 0.05; \
             printf '9, driver error,00,00\\n'; sleep 0.05; \
             printf 'bmctrl: status: busy\\n' >&2; sleep 0.05; printf 'no newline'",
        )],
    );
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp;
    app.drive_run("Status of drive 9".into(), drive::status_steps(9), None);
    finish_drive_job(&mut app);
    let log = app.drive.console.lock().unwrap().console.text();
    assert!(log.contains("99, driver error,00,00\n"), "{log}");
    assert!(log.contains("cbmctrl: status: busy\n"), "{log}");
    assert!(log.contains("no newline"), "the last piece is kept: {log}");
}

/// Frames until the job ends, as the window runs them.
#[cfg(unix)]
fn finish_drive_job_in_frames(app: &mut App, ctx: &egui::Context, seconds: u64) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    while app.drive.busy() {
        assert!(std::time::Instant::now() < until, "the job never ended");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let _ = frames(app, ctx);
    }
}

/// TOOL-10: writing to a floppy that isn't formatted offers to format it,
/// and writes the image once it is.
#[cfg(unix)]
#[test]
fn writing_to_a_blank_floppy_offers_to_format_it_first() {
    let body = format!("cp \"$1\" \"$(dirname \"$0\")/written.d64\"\n{FAKE_D64COPY_OUTPUT}");
    let (tools, temp) = fake_drive_tools(
        "drive-blank",
        &[("cbmctrl", FAKE_JOB_QUEUE), ("d64copy", &body)],
    );
    std::fs::write(tools.join("tracks"), "").unwrap();
    let mut app = app_with_disk();
    app.add("GAME".into(), b"\x01\x08\x0b\x08");
    let image = app.pane.map_disk().unwrap().image_bytes().to_vec();
    let id = app.pane.map_disk().unwrap().header().unwrap().id;
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    let ctx = egui::Context::default();

    // The window was closed while it ran: the offer opens it again.
    app.drive_write(None);
    finish_drive_job_in_frames(&mut app, &ctx, 20);
    assert!(app.drive.show);
    assert_eq!(
        app.status,
        "Writing disk.d64 to drive 8: the floppy in the drive isn't formatted for disk.d64"
    );
    assert!(!tools.join("written.d64").exists());
    let Some(Pending::Format(form)) = &app.drive.pending else {
        panic!("{:?}", app.drive.pending);
    };
    assert_eq!(form.kind, drive::FormatKind::Cbm1541);
    assert_eq!(form.id, id);

    // Opening something else meanwhile doesn't change what's written.
    let other = app_with_disk();
    app.pane = other.pane;
    click_text(&ctx, &mut app, "Format and Write");
    assert!(app.drive.busy(), "{}", app.status);
    // The format, then the write it starts.
    finish_drive_job_in_frames(&mut app, &ctx, 20);
    assert_eq!(app.status, "Writing disk.d64 to drive 8: done");
    assert_eq!(std::fs::read(tools.join("written.d64")).unwrap(), image);
    let sent = std::fs::read_to_string(tools.join("sent")).unwrap();
    assert_eq!(
        sent,
        format!("I0\nUJ\nN0:SECTOR64,{}\nI0\nI0\n", id.to_uppercase())
    );
    assert_eq!(app.drive.pending, None);
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
}

/// A 40-track image needs a floppy with 40 tracks, not just a formatted one.
#[cfg(unix)]
#[test]
fn a_40_track_image_needs_a_40_track_floppy() {
    let (tools, temp) = fake_drive_tools("drive-forty", &[("cbmctrl", FAKE_JOB_QUEUE)]);
    std::fs::write(tools.join("tracks"), "1 18 35").unwrap();
    let mut app = app_with_disk();
    app.pane.disk.as_mut().unwrap().disk =
        Disk::format_40("FORTY", "40", sector64::DosFormat::Speed);
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp;
    app.drive_write(None);
    finish_drive_job(&mut app);
    let Some(Pending::Format(form)) = &app.drive.pending else {
        panic!("{:?} {}", app.drive.pending, app.status);
    };
    assert_eq!(form.kind, drive::FormatKind::Cbm1541Tracks40);
    assert!(!tools.join("d64copy.args").exists());
}

/// A drive with no job queue to ask (a 1581) says it with a read error.
#[cfg(unix)]
#[test]
fn a_blank_1581_disk_is_found_by_the_drives_error() {
    let (tools, temp) = fake_drive_tools(
        "drive-blank-81",
        &[
            ("cbmctrl", FAKE_JOB_QUEUE),
            ("imgcopy", "echo '40 blocks copied.'"),
        ],
    );
    let mut app = app_with_disk();
    app.pane.disk.as_mut().unwrap().disk = Disk::format_d81("BIG", "81");
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp;
    std::fs::write(tools.join("status"), "74,drive not ready,00,00\n").unwrap();
    app.drive_write(None);
    finish_drive_job(&mut app);
    assert!(
        matches!(&app.drive.pending, Some(Pending::Format(f)) if f.kind == drive::FormatKind::Cbm1581)
    );
    assert!(!tools.join("imgcopy.args").exists());
    // Write-protected is another matter: imgcopy says what's wrong.
    app.drive.pending = None;
    std::fs::write(tools.join("status"), "26,write protect on,18,00\n").unwrap();
    app.drive_write(None);
    finish_drive_job(&mut app);
    assert_eq!(app.drive.pending, None);
    assert!(tools.join("imgcopy.args").exists());
}

/// Format Disk asks for a name, and a failed format says why.
#[cfg(unix)]
#[test]
fn format_disk_asks_first_and_reports_the_drives_error() {
    let (tools, temp) = fake_drive_tools("drive-format", &[("cbmctrl", FAKE_JOB_QUEUE)]);
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp;
    app.drive.show = true;
    let ctx = egui::Context::default();
    click_text(&ctx, &mut app, "Format Disk in 8…");
    // Without a name, Format does nothing.
    click_text(&ctx, &mut app, "Format");
    assert!(!app.drive.busy());
    let Some(Pending::Format(form)) = &mut app.drive.pending else {
        panic!("{:?}", app.drive.pending);
    };
    form.name = "games 1".into();
    std::fs::write(tools.join("status"), "26,write protect on,00,00\n").unwrap();
    click_text(&ctx, &mut app, "Format");
    assert!(app.drive.busy());
    finish_drive_job_in_frames(&mut app, &ctx, 20);
    assert_eq!(
        app.status,
        "Formatting the floppy in drive 8 (about half a minute): failed: \
         the drive says 26,write protect on,00,00"
    );
    assert_eq!(
        std::fs::read_to_string(tools.join("sent")).unwrap(),
        "UJ\nN0:GAMES 1,64\n"
    );
    // Cancel closes the questions.
    click_text(&ctx, &mut app, "Format Disk in 8…");
    click_text(&ctx, &mut app, "Cancel");
    assert_eq!(app.drive.pending, None);
    assert!(!app.drive.busy());
}

/// OpenCBM in a deep folder leaves the questions where they can be answered.
#[cfg(unix)]
#[test]
fn a_long_path_to_the_tools_hides_nothing() {
    let deep = "a-rather-long-folder-name/".repeat(12);
    let (tools, temp) = fake_drive_tools(&format!("{deep}tools"), &[("cbmctrl", FAKE_JOB_QUEUE)]);
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp;
    app.drive.show = true;
    let ctx = egui::Context::default();
    click_text(&ctx, &mut app, "Format Disk in 8…");
    click_text(&ctx, &mut app, "Format");
    click_text(&ctx, &mut app, "Cancel");
    assert_eq!(app.drive.pending, None);
}

/// Cancel while the drive resets, just after Format, stops before anything
/// that wipes the floppy is sent.
#[cfg(unix)]
#[test]
fn cancelling_a_format_at_once_leaves_the_floppy_alone() {
    let (tools, temp) = fake_drive_tools("drive-cancel-format", &[("cbmctrl", FAKE_JOB_QUEUE)]);
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp;
    app.drive.show = true;
    let ctx = egui::Context::default();
    click_text(&ctx, &mut app, "Format Disk in 8…");
    let Some(Pending::Format(form)) = &mut app.drive.pending else {
        panic!("{:?}", app.drive.pending);
    };
    form.name = "PRECIOUS".into();
    // Let the window settle around the question.
    click_text(&ctx, &mut app, "Name:");
    click_text(&ctx, &mut app, "Format");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !tools.join("sent").exists() {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    click_text(&ctx, &mut app, "Cancel");
    finish_drive_job_in_frames(&mut app, &ctx, 20);
    assert_eq!(
        std::fs::read_to_string(tools.join("sent")).unwrap(),
        "UJ\n",
        "{}",
        app.status
    );
    assert!(app.status.ends_with(": cancelled"), "{}", app.status);
}

/// The drive can't be changed under a question that names it.
#[cfg(unix)]
#[test]
fn the_drive_number_stays_while_a_question_is_open() {
    let mut app = App::default();
    app.drive.show = true;
    let ctx = egui::Context::default();
    click_text(&ctx, &mut app, "Format Disk in 8…");
    click_text(&ctx, &mut app, "8");
    let out = frames(&mut app, &ctx);
    assert!(
        !drawn_texts(&out).iter().any(|(t, _)| t == "9"),
        "the list of drives opened"
    );
    click_text(&ctx, &mut app, "Cancel");
    click_text(&ctx, &mut app, "8");
    let out = frames(&mut app, &ctx);
    assert!(drawn_texts(&out).iter().any(|(t, _)| t == "9"));
}

/// A 42-track image needs tracks no formatter here makes: it says so
/// rather than writing for minutes into tracks that aren't there.
#[cfg(unix)]
#[test]
fn a_42_track_image_isnt_written_to_a_40_track_floppy() {
    let (tools, temp) = fake_drive_tools(
        "drive-42",
        &[
            ("cbmctrl", FAKE_JOB_QUEUE),
            ("d64copy", "echo '802 blocks copied.'"),
        ],
    );
    let tracks: Vec<String> = (1..=40).map(|t| t.to_string()).collect();
    std::fs::write(tools.join("tracks"), tracks.join(" ")).unwrap();
    let mut app = app_with_disk();
    let disk = Disk::load(vec![0; 802 * 256]).unwrap();
    app.pane.disk.as_mut().unwrap().disk = disk;
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp;
    app.drive_write(None);
    finish_drive_job(&mut app);
    assert!(app.status.contains("has 42 tracks"), "{}", app.status);
    assert_eq!(app.drive.pending, None, "no format would help");
    assert!(!tools.join("d64copy.args").exists());
}

/// TOOL-09: with the output hidden, a job leaves its name, progress and
/// how it went; what the drive was asked still shows.
#[cfg(unix)]
#[test]
fn the_tools_output_can_be_hidden() {
    let (tools, temp) = fake_drive_tools(
        "drive-hidden",
        &[
            // It waits, so the window can be looked at while it runs.
            (
                "d64copy",
                "printf '\\r 1: ***   50%%   340/683'\n\
                 while [ ! -e \"$(dirname \"$0\")/go\" ]; do sleep 0.02; done\n\
                 echo '[Fatal] drive 8 not present' >&2",
            ),
            ("cbmctrl", "echo '00, ok,00,00'"),
        ],
    );
    let mut app = app_with_disk();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp;
    app.drive.show = true;
    let ctx = egui::Context::default();
    let shown = |app: &mut App, what: &str| {
        let out = frames(app, &ctx);
        drawn_texts(&out).iter().any(|(t, _)| t.contains(what))
    };
    assert!(shown(&mut app, "The tools' output shows here."));
    click_text(&ctx, &mut app, "Show the tools' output");
    assert!(!app.drive.show_output);
    assert!(!shown(&mut app, "The tools' output shows here."));

    app.drive_write(None);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.drive.console.lock().unwrap().progress.is_none() {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(shown(&mut app, "Writing disk.d64 to drive 8…"));
    assert!(shown(&mut app, "Cancel") && shown(&mut app, "49%"));
    assert!(!shown(&mut app, "340/683") && !shown(&mut app, "$ d64copy"));
    std::fs::write(tools.join("go"), "").unwrap();
    finish_drive_job_in_frames(&mut app, &ctx, 20);
    let outcome = app.drive.outcome.clone();
    assert_eq!(
        outcome,
        Some(Err(
            "Writing disk.d64 to drive 8: failed: drive 8 not present".into()
        ))
    );
    app.status.clear();
    assert!(shown(&mut app, "failed: drive 8 not present"));
    assert!(!shown(&mut app, "[Fatal]"));

    // Status answers in the output.
    click_text(&ctx, &mut app, "Status");
    finish_drive_job_in_frames(&mut app, &ctx, 20);
    app.status.clear();
    assert!(shown(&mut app, "00, ok,00,00"));

    // It's remembered.
    let mut store = MemStorage::default();
    eframe::App::save(&mut app, &mut store);
    assert!(!App::new(&[], Some(&store)).drive.show_output);
    assert!(App::new(&[], None).drive.show_output);
}

/// The real 1541 as drive 8, WIPING the floppy in it: run by hand, with a
/// scratch floppy. Writes a disk with a file, formatting the floppy first if
/// it has to, then reads it back. `$S64_TRACKS` is 35 (unless set) or 40.
#[cfg(unix)]
#[test]
#[ignore = "wipes the floppy in a real 1541"]
fn on_a_real_1541_formats_writes_and_reads_back() {
    assert_eq!(
        std::env::var("S64_WIPE_FLOPPY").as_deref(),
        Ok("yes"),
        "set S64_WIPE_FLOPPY=yes to let this wipe the floppy in drive 8"
    );
    let forty = std::env::var("S64_TRACKS").is_ok_and(|t| t == "40");
    let d = scratch("drive-hardware-write");
    let mut app = app_with_disk();
    if forty {
        app.pane.disk.as_mut().unwrap().disk =
            Disk::format_40("FORTY", "40", sector64::DosFormat::Speed);
    }
    app.add("HELLO".into(), &[0x5A; 5000]);
    let image = app.pane.map_disk().unwrap().image_bytes().to_vec();
    app.drive.temp_root = d.clone();
    let ctx = egui::Context::default();
    app.drive_write(None);
    finish_drive_job_in_frames(&mut app, &ctx, 600);
    println!("{}", app.status);
    if let Some(Pending::Format(form)) = app.drive.pending.take() {
        println!("formatting as {:?}", form.kind);
        app.drive_format(form, None);
        finish_drive_job_in_frames(&mut app, &ctx, 600);
    }
    println!("{}", app.drive.console.lock().unwrap().console.text());
    assert_eq!(app.status, "Writing disk.d64 to drive 8: done");
    let to = d.join("back.d64");
    app.drive.read_format = drive::Format::D64(40);
    app.drive_read(to.clone(), None);
    finish_drive_job_within(&mut app, 600);
    assert!(std::fs::read(&to).unwrap() == image, "{}", app.status);
}

/// The real 1541 as drive 8, only reading: run by hand with a formatted
/// floppy in it, of `$S64_TRACKS` tracks (35 if that's not set).
/// `cargo test -p sector64-gui on_a_real_1541_reads -- --ignored --nocapture`
/// keeps the image as `$S64_READ_TO`, if that's set.
#[cfg(unix)]
#[test]
#[ignore = "needs a 1541 with a formatted floppy in it"]
fn on_a_real_1541_reads_the_tracks_the_floppy_has() {
    let d = scratch("drive-hardware-read");
    let to = std::env::var_os("S64_READ_TO").map_or_else(|| d.join("read.d64"), PathBuf::from);
    let tracks = std::env::var("S64_TRACKS").map_or(35, |t| t.parse().unwrap());
    let mut app = App::default();
    app.drive.temp_root = d;
    app.drive.read_format = drive::Format::D64(40);
    app.drive_read(to.clone(), None);
    finish_drive_job_within(&mut app, 900);
    println!("{}", app.drive.console.lock().unwrap().console.text());
    println!("{}", app.status);
    // With an error table (a byte a sector) when it has bad sectors.
    let size = std::fs::metadata(&to).unwrap().len();
    let blocks = 683 + 17 * (tracks - 35);
    assert!(size == blocks * 256 || size == blocks * 257, "{size}");
}

/// The commands run in a folder that's made if it isn't there: a new
/// Flatpak's cache folder isn't.
#[cfg(unix)]
#[test]
fn drive_commands_work_before_any_temporary_folder_is_made() {
    let (tools, temp) = fake_drive_tools("drive-no-temp", &[("cbmctrl", "echo '00, ok,00,00'")]);
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.join("not/made/yet");
    app.drive_run("Status of drive 8".into(), drive::status_steps(8), None);
    finish_drive_job(&mut app);
    assert!(!app.status.contains("failed"), "{}", app.status);
}

/// The question names the disk that would be written, so it goes when
/// another one shows.
#[test]
fn changing_disk_withdraws_the_question_about_writing_it() {
    let mut app = app_with_disk();
    let asked = |app: &mut App| {
        app.drive.pending = Some(crate::drive_ui::Pending::Write(drive::Format::D64(35)));
    };
    asked(&mut app);
    app.apply(Act::NewTab);
    assert!(app.drive.pending.is_none());
    asked(&mut app);
    app.dual = true;
    app.apply(Act::FocusOther);
    assert!(app.drive.pending.is_none());
}

/// A tool that ignores Ctrl+C is ended, and one whose output is held open
/// by something it left running doesn't keep the job going.
#[cfg(unix)]
#[test]
fn a_cancelled_job_ends_though_something_holds_its_output() {
    let (tools, temp) = fake_drive_tools(
        "drive-held",
        &[(
            "cbmctrl",
            "sleep 30 & trap '' INT; while :; do sleep 0.1; done",
        )],
    );
    let mut app = App::default();
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp;
    app.drive_run("Status of drive 8".into(), drive::status_steps(8), None);
    std::thread::sleep(std::time::Duration::from_millis(300));
    app.drive.cancel();
    let started = std::time::Instant::now();
    while app.drive.busy() {
        app.drive_poll(None);
        assert!(started.elapsed().as_secs() < 14, "still busy");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}
