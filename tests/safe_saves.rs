//! A save that can't finish leaves the file that was there (the whole-code
//! review of 2026-12-31): it's written beside it first, then put in place.

use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::{Disk, FileType};

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("s64-saves-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sample() -> Vec<u8> {
    let mut d = Disk::format("SAVES", "S1");
    d.write_file("ONE", FileType::Prg, &[1; 2000]).unwrap();
    d.as_bytes().to_vec()
}

fn listed(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// A limit on how big a file can get stands in for a full disk.
#[cfg(unix)]
#[test]
fn a_disk_that_fills_up_keeps_the_old_image() {
    let dir = temp("full");
    let image = dir.join("a.d64");
    std::fs::write(&image, sample()).unwrap();
    let limited = |exe: &str, args: &str| {
        Command::new("sh")
            .arg("-c")
            .arg(format!("trap '' XFSZ; ulimit -f 80; \"$0\" {args}"))
            .arg(exe)
            .arg(&image)
            .output()
            .unwrap()
    };
    let r = limited(env!("CARGO_BIN_EXE_s64write"), "rename \"$1\" ONE TWO");
    assert!(!r.status.success(), "{r:?}");
    assert!(std::fs::read(&image).unwrap() == sample(), "{r:?}");
    assert_eq!(listed(&dir), ["a.d64"], "nothing left behind");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn replacing_a_file_keeps_what_it_is() {
    use sector64::savefile::save;
    let dir = temp("keeps");
    let file = dir.join("a.bin");
    save(&file, b"new").unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"new");
    save(&file, b"newer").unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"newer");
    assert_eq!(listed(&dir), ["a.bin"]);
    // A folder that isn't there, or a folder in the file's place.
    assert!(save(&dir.join("no/such"), b"x").is_err());
    std::fs::create_dir(dir.join("sub")).unwrap();
    assert!(save(&dir.join("sub"), b"x").is_err());

    // A file that can't be written isn't replaced by one that can.
    let mut p = std::fs::metadata(&file).unwrap().permissions();
    p.set_readonly(true);
    std::fs::set_permissions(&file, p).unwrap();
    let root = std::fs::OpenOptions::new().write(true).open(&file).is_ok();
    if !root {
        assert!(save(&file, b"x").is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"newer");
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let set =
            |mode| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
        set(0o640);
        save(&file, b"1").unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().mode() & 0o777, 0o640);

        // Through a link, the file it names; and every name of a file.
        let link = dir.join("link");
        std::os::unix::fs::symlink("a.bin", &link).unwrap();
        save(&link, b"2").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(std::fs::read(&file).unwrap(), b"2");
        let twin = dir.join("twin");
        std::fs::hard_link(&file, &twin).unwrap();
        save(&file, b"3").unwrap();
        assert_eq!(std::fs::read(&twin).unwrap(), b"3");

        // A folder no new file can go in: written where it is.
        std::fs::remove_file(&twin).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let r = save(&file, b"4");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        r.unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"4");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
