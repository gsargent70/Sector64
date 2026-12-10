//! Real drives (TOOL-03), with fake OpenCBM and nibtools programs.

use super::*;

/// TOOL-03: a folder of fake OpenCBM tools (shell scripts), for the Real
/// Drive jobs. Each logs its arguments to `<tool>.args` beside it.
#[cfg(unix)]
fn fake_drive_tools(tag: &str, scripts: &[(&str, &str)]) -> (PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let d = scratch(tag);
    let tools = d.join("tools");
    std::fs::create_dir_all(&tools).unwrap();
    for (name, body) in scripts {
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

/// Poll the drive job until it ends (at most 20 s).
#[cfg(unix)]
fn finish_drive_job(app: &mut App) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while app.drive.busy() {
        assert!(std::time::Instant::now() < until, "the job never ended");
        std::thread::sleep(std::time::Duration::from_millis(20));
        app.drive_poll();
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
    let body = format!("cp '{}' \"$2\"\n{FAKE_D64COPY_OUTPUT}", blank.display());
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
        "8 disk.d64"
    );
    let loading = app.loading.as_ref().expect("the image is being opened");
    assert_eq!(loading.path, to);
    assert_eq!(
        std::fs::read_dir(&temp).unwrap().count(),
        0,
        "temp folder removed"
    );

    // With unsaved changes, it asks first.
    let mut app = app_with_disk();
    app.add("GAME".into(), b"\x01\x08");
    app.drive.dir = tools.display().to_string();
    app.drive.temp_root = temp.clone();
    app.drive_read(to.clone(), None);
    finish_drive_job(&mut app);
    assert!(matches!(&app.confirm, Some(Confirm::OpenFile(p)) if *p == to));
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
    assert!(app.status.contains("cancelled"), "{}", app.status);
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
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
    let disk = app.pane.disk.take().unwrap().disk;
    app.pane.ro_disk = Some(disk);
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
