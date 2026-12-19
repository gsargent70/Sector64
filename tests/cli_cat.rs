//! `s64cat` through the command: making a catalog, keeping it up to date,
//! searching it, and finding duplicates.

use std::path::{Path, PathBuf};
use std::process::Command;

use sector64::convert::{convert_disk, Target};
use sector64::{Disk, FileType};

fn dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("cli_cat")
        .join(tag);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("c64/more")).unwrap();
    dir
}

fn cat(at: &Path, args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_s64cat"))
        .current_dir(at)
        .args(args)
        .output()
        .unwrap();
    let text = |b: Vec<u8>| {
        // The folder the test runs in, and Windows' slashes, left out.
        let t = String::from_utf8(b).unwrap().replace('\\', "/");
        t.replace(&format!("{}/", at.display()).replace('\\', "/"), "")
    };
    (o.status.code().unwrap(), text(o.stdout), text(o.stderr))
}

fn disk(title: &str, files: &[(&str, &[u8])]) -> Disk {
    let mut d = Disk::format(title, "01");
    for (name, data) in files {
        d.write_file(name, FileType::Prg, data).unwrap();
    }
    d
}

#[test]
fn a_collection_is_cataloged_searched_and_kept_up_to_date() {
    let at = dir("whole");
    let put = |name: &str, bytes: &[u8]| std::fs::write(at.join("c64").join(name), bytes).unwrap();
    let elite = disk(
        "ELITE DISK",
        &[("ELITE", &[1, 8, 1, 2, 3]), ("DATA", &[0; 600])],
    );
    put("elite.d64", elite.as_bytes());
    put(
        "more/elite.g64",
        &convert_disk(&elite, Target::G64).unwrap().bytes,
    );
    put("more/copy of elite.d64", elite.as_bytes());
    put(
        "other.d64",
        disk("OTHER", &[("UNLIKE", &[1, 8, 1, 2, 3])]).as_bytes(),
    );
    put("tool.prg", &[1, 8, 9, 9]);
    put("notes.txt", b"not cataloged");

    assert_eq!(cat(&at, &["update", "my.cat"]).0, 2, "no folder yet");
    let (code, out, err) = cat(&at, &["update", "my.cat", "c64"]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out, "my.cat: 5 images, 8 files (5 read, 0 gone)\n");

    let (code, out, _) = cat(&at, &["find", "my.cat", "elite"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "c64/elite.d64: disk \"ELITE DISK\"\n\
         c64/elite.d64: \"ELITE\" prg 5\n\
         c64/more/copy of elite.d64: disk \"ELITE DISK\"\n\
         c64/more/copy of elite.d64: \"ELITE\" prg 5\n\
         c64/more/elite.g64: disk \"ELITE DISK\"\n\
         c64/more/elite.g64: \"ELITE\" prg 5\n"
    );
    let (code, out, _) = cat(&at, &["find", "my.cat", "un*"]);
    assert_eq!(
        (code, out.as_str()),
        (0, "c64/other.d64: \"UNLIKE\" prg 5\n")
    );
    assert_eq!(cat(&at, &["find", "my.cat", "nothing"]).0, 1);

    let (code, out, _) = cat(&at, &["dups", "my.cat"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "3 images with the same 2 files:\n  c64/elite.d64\n  \
         c64/more/copy of elite.d64 (identical to the first)\n  c64/more/elite.g64\n"
    );
    let (_, out, _) = cat(&at, &["dups", "--files", "my.cat"]);
    assert!(out.starts_with("3 copies of 600 bytes:\n"), "{out}");
    assert!(out.contains("4 copies of 5 bytes:\n"), "{out}");
    assert!(out.contains("  c64/other.d64: \"UNLIKE\" prg\n"), "{out}");

    // Nothing changed, nothing read; then one changed, one new, one gone.
    let (_, out, _) = cat(&at, &["update", "my.cat"]);
    assert_eq!(out, "my.cat: 5 images, 8 files (0 read, 0 gone)\n");
    put("tool.prg", &[1, 8, 9, 9, 9]);
    put("broken.d64", b"short");
    std::fs::remove_file(at.join("c64/other.d64")).unwrap();
    let (code, out, err) = cat(&at, &["update", "my.cat"]);
    assert_eq!(code, 1);
    assert_eq!(out, "my.cat: 5 images, 7 files (2 read, 1 gone)\n");
    assert!(err.starts_with("s64cat: c64/broken.d64: "), "{err}");
    let (code, out, _) = cat(&at, &["list", "my.cat"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("c64/elite.d64: D64, \"ELITE DISK\", 2 files\n"),
        "{out}"
    );
    assert!(out.contains("c64/broken.d64: can't be read: "), "{out}");
}

#[test]
fn a_drive_thats_not_connected_loses_nothing() {
    let at = dir("drive");
    let image = disk("A", &[("A", &[1, 8, 1])]);
    std::fs::write(at.join("c64/a.d64"), image.as_bytes()).unwrap();
    assert_eq!(cat(&at, &["update", "my.cat", "c64"]).0, 0);
    let before = std::fs::read(at.join("my.cat")).unwrap();
    // Its folder is empty, as a mount point is, and then gone.
    std::fs::rename(at.join("c64/a.d64"), at.join("a.d64")).unwrap();
    let (code, _, err) = cat(&at, &["update", "my.cat"]);
    assert_eq!(code, 2);
    assert!(err.contains("is its drive connected?"), "{err}");
    std::fs::remove_dir_all(at.join("c64")).unwrap();
    assert_eq!(cat(&at, &["update", "my.cat"]).0, 2);
    assert!(std::fs::read(at.join("my.cat")).unwrap() == before);
    assert_eq!(cat(&at, &["find", "my.cat", "a"]).0, 0);
    // Said to be gone for good.
    let (code, out, _) = cat(&at, &["update", "--forget", "c64", "my.cat"]);
    assert_eq!(
        (code, out.as_str()),
        (0, "my.cat: 0 images, 0 files (0 read, 1 gone)\n")
    );

    // A file that isn't a catalog is never written over.
    std::fs::create_dir(at.join("c64")).unwrap();
    let (code, _, err) = cat(&at, &["update", "a.d64", "c64"]);
    assert_eq!(code, 2);
    assert!(err.contains("not a Sector64 catalog"), "{err}");
    assert!(std::fs::read(at.join("a.d64")).unwrap() == image.as_bytes());
}

#[cfg(unix)]
#[test]
fn a_folder_that_cant_be_read_is_passed_over_and_remembered() {
    use std::os::unix::fs::PermissionsExt;
    let at = dir("locked");
    for name in ["c64/a.d64", "c64/more/b.d64"] {
        std::fs::write(at.join(name), disk("A", &[("A", &[1, 8, 1])]).as_bytes()).unwrap();
    }
    assert_eq!(cat(&at, &["update", "my.cat", "c64"]).0, 0);
    let more = at.join("c64/more");
    let mode = |m| std::fs::set_permissions(&more, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    let readable = std::fs::read_dir(&more).is_ok(); // run by root
    let (code, out, err) = cat(&at, &["update", "my.cat"]);
    mode(0o755);
    if readable {
        return;
    }
    assert_eq!(code, 1, "{err}");
    assert_eq!(out, "my.cat: 2 images, 2 files (0 read, 0 gone)\n");
    assert!(err.contains("what was known of it is kept"), "{err}");
}

#[test]
fn disks_in_a_zip_and_zip_code_sets_are_looked_into() {
    let at = dir("zip");
    let one = disk("ONE", &[("FIRST", &[1, 8, 1])]);
    let two = disk("TWO", &[("SECOND", &[1, 8, 2])]);
    std::fs::write(at.join("one.d64"), one.as_bytes()).unwrap();
    std::fs::write(at.join("two.d64"), two.as_bytes()).unwrap();
    let python = "import zipfile\n\
                  z = zipfile.ZipFile('c64/both.zip', 'w', zipfile.ZIP_DEFLATED)\n\
                  z.write('one.d64'); z.write('two.d64'); z.writestr('readme.txt', 'hi')\n\
                  z.close()\n";
    let made = Command::new("python3")
        .current_dir(&at)
        .args(["-c", python])
        .status();
    if !made.is_ok_and(|s| s.success()) {
        eprintln!("skipping: python3 not found on PATH");
        return;
    }
    assert_eq!(cat(&at, &["update", "my.cat", "c64"]).0, 0);
    let (_, out, _) = cat(&at, &["find", "my.cat", "second"]);
    assert_eq!(out, "c64/both.zip (two.d64): \"SECOND\" prg 3\n");
}

/// What couldn't be read is tried again the next time; what's known of an
/// image isn't given up for a failed read.
#[cfg(unix)]
#[test]
fn a_failed_read_is_tried_again() {
    use std::os::unix::fs::PermissionsExt;
    let at = dir("again");
    let file = at.join("c64/a.d64");
    std::fs::write(&file, disk("A", &[("FIRST", &[1, 8, 1])]).as_bytes()).unwrap();
    let mode = |m| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    if std::fs::read(&file).is_ok() {
        return; // run by root
    }
    assert_eq!(cat(&at, &["update", "my.cat", "c64"]).0, 1);
    mode(0o644);
    let (code, out, _) = cat(&at, &["update", "my.cat"]);
    assert_eq!(
        (code, out.as_str()),
        (0, "my.cat: 1 images, 1 files (1 read, 0 gone)\n")
    );

    // Changed, and not readable: the old entry stays, and it's said.
    std::fs::write(&file, disk("B", &[("SECOND", &[1, 8, 1])]).as_bytes()).unwrap();
    mode(0o000);
    let (code, _, err) = cat(&at, &["update", "my.cat"]);
    mode(0o644);
    assert_eq!(code, 1, "{err}");
    assert_eq!(cat(&at, &["find", "my.cat", "first"]).0, 0);
    assert_eq!(cat(&at, &["update", "my.cat"]).0, 0);
    assert_eq!(cat(&at, &["find", "my.cat", "second"]).0, 0);
}

/// Each part of a Zip-Code set counts, not only the first.
#[test]
fn a_zip_code_sets_other_parts_are_watched() {
    let at = dir("parts");
    let parts = |d: &Disk| sector64::write_zipcode(d.image_bytes()).unwrap();
    let put = |n: usize, bytes: &[u8]| {
        std::fs::write(at.join(format!("c64/{}!game", n + 1)), bytes).unwrap()
    };
    let old = parts(&disk("OLD", &[("FIRST", &[1, 8, 1])]));
    put(0, &old[0]);
    assert_eq!(cat(&at, &["update", "my.cat", "c64"]).0, 1);
    (1..4).for_each(|n| put(n, &old[n]));
    let (code, out, _) = cat(&at, &["update", "my.cat"]);
    assert_eq!(
        (code, out.as_str()),
        (0, "my.cat: 1 images, 1 files (1 read, 0 gone)\n")
    );
    // The directory's track is in the third part or so: change them all but
    // the first.
    let new = parts(&disk("NEW", &[("SECOND", &[1, 8, 1])]));
    (1..4).for_each(|n| put(n, &new[n]));
    let (_, out, _) = cat(&at, &["update", "my.cat"]);
    assert!(out.ends_with("(1 read, 0 gone)\n"), "{out}");
    assert_eq!(cat(&at, &["find", "my.cat", "second"]).0, 0);
}

/// A link to a drive that isn't there keeps what was behind it.
#[cfg(unix)]
#[test]
fn a_link_that_leads_nowhere_loses_nothing() {
    let at = dir("link");
    let image = disk("A", &[("A", &[1, 8, 1])]);
    std::fs::write(at.join("c64/here.d64"), image.as_bytes()).unwrap();
    std::fs::create_dir(at.join("usb")).unwrap();
    std::fs::write(at.join("usb/there.d64"), image.as_bytes()).unwrap();
    std::os::unix::fs::symlink(at.join("usb"), at.join("c64/usb")).unwrap();
    assert_eq!(cat(&at, &["update", "my.cat", "c64"]).0, 0);
    std::fs::rename(at.join("usb"), at.join("away")).unwrap();
    let (code, out, err) = cat(&at, &["update", "my.cat"]);
    assert_eq!(out, "my.cat: 2 images, 2 files (0 read, 0 gone)\n");
    assert_eq!(code, 1);
    assert!(err.contains("c64/usb"), "{err}");
}

/// A disk with a file that can't be read isn't the same as one without it.
#[test]
fn a_disk_with_a_damaged_file_is_no_duplicate() {
    let at = dir("damaged");
    let good = disk("A", &[("GOOD", &[1, 8, 1])]);
    std::fs::write(at.join("c64/good.d64"), good.as_bytes()).unwrap();
    let both = disk("A", &[("GOOD", &[1, 8, 1]), ("HURT", &[0; 600])]);
    let hurt = both.find_entry("HURT").unwrap().unwrap();
    let chain = both
        .file_block_chain(hurt.first_track, hurt.first_sector)
        .unwrap();
    let mut bytes = both.as_bytes().to_vec();
    let (t, s) = chain[1];
    assert!(t < 18);
    let at_byte = ((usize::from(t) - 1) * 21 + usize::from(s)) * 256;
    bytes[at_byte..at_byte + 2].copy_from_slice(&[99, 99]);
    std::fs::write(at.join("c64/hurt.d64"), &bytes).unwrap();
    cat(&at, &["update", "my.cat", "c64"]);
    assert_eq!(cat(&at, &["dups", "my.cat"]).0, 1);
    let (code, out, _) = cat(&at, &["find", "my.cat", "hurt"]);
    assert_eq!(code, 0);
    assert!(out.contains("\"HURT\" prg, can't be read"), "{out}");
}

/// Names that aren't UTF-8 (from an old system) are known again.
#[cfg(target_os = "linux")]
#[test]
fn odd_names_are_known_again() {
    use std::os::unix::ffi::OsStrExt;
    let at = dir("odd_names");
    let odd = std::ffi::OsStr::from_bytes(b"caf\xe9.d64");
    let image = disk("A", &[("A", &[1, 8, 1])]);
    std::fs::write(at.join("c64").join(odd), image.as_bytes()).unwrap();
    assert_eq!(cat(&at, &["update", "my.cat", "c64"]).0, 0);
    let (_, out, _) = cat(&at, &["update", "my.cat"]);
    assert_eq!(out, "my.cat: 1 images, 1 files (0 read, 0 gone)\n");
    // A collection's own folder is found again by its name, so there it's
    // refused.
    let folder = at.join(std::ffi::OsStr::from_bytes(b"d\xe9j\xe0"));
    std::fs::create_dir(&folder).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_s64cat"))
        .current_dir(&at)
        .args(["update", "odd.cat"])
        .arg(&folder)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(!at.join("odd.cat").exists());
}
