Read, write, check and mend Commodore disk images, and read the archives
people packed them in. No dependencies, no `unsafe`, and no input that can
make it read outside a file: a damaged or hostile image gives an error.

It's the engine of [Sector64](https://github.com/gsargent70/Sector64), a
disk image editor for Linux, Windows and macOS, and of the fifteen
command-line tools that `cargo install sector64` installs (`s64ls`,
`s64extract`, `s64val`, `s64conv` and the rest; see
[CLI.md](https://github.com/gsargent70/Sector64/blob/main/CLI.md)).

```no_run
use sector64::Disk;

let disk = Disk::load(std::fs::read("games.d64")?)?;
println!("{}", disk.header()?.name);
for entry in disk.directory()? {
    println!("{:>4} {}", entry.blocks, entry.name);
    let bytes = disk.read_entry(&entry)?;
    // ...
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

Making a disk and putting a program on it:

```
use sector64::{Disk, FileType};
use sector64::basic::Dialect;

let program = sector64::tokenize::tokenize("10 PRINT \"HELLO\"\n", Dialect::V2, None)
    .expect("no mistakes in the program");
let mut disk = Disk::format("MY DISK", "01");
disk.write_file("HELLO", FileType::Prg, &program.prg)?;
assert_eq!(disk.directory()?[0].name, "HELLO");
let d64: &[u8] = disk.as_bytes(); // ready to save
assert_eq!(d64.len(), 174_848);
# Ok::<(), Box<dyn std::error::Error>>(())
```

# What's in it

- **Disks:** [`Disk`] reads and writes D64 (35, 40 and 42 tracks), D71,
  D81, D80, D82 and X64, and CMD's D1M, D2M, D4M and DHD a [`partition`] at
  a time. [`g64`] and [`nib`] read disks as the drive's head sees them.
  [`Disk::validate`] and [`mod@repair`] check and mend them; [`compare`],
  [`undelete`], [`blockmap`] and [`health`] do what they say.
- **Archives:** [`listing::read_archive`] opens any of them by its
  extension: T64, LNX, LBR, ARC and SDA, LHA, Wraptor, P00, Zip-Code, ZIP,
  TAP and CRT.
- **What's in the files:** [`basic`] lists BASIC programs and
  [`mod@tokenize`] makes them; [`disasm`] and [`asm`] do machine code;
  [`gfx`], [`picture`], [`screendump`], [`sid`] and [`cvt`] read sprites,
  paint programs' pictures, text screens, SID tunes and GEOS files.
- **Making things:** [`convert`] turns one kind of disk or archive into
  another, [`tapwrite`] makes tapes, [`cartridge`] and [`easyflash`] make
  cartridges, and [`bootmenu`] a disk's start menu.

It was written from published descriptions of the formats and checked
against other programs: VICE's `c1541`, `petcat`, `cartconv` and `x64sc`
(a C64 running the real ROMs), nibtools, 64tass and ACME.

# Versions

The crate has the program's version number, and a release every week or so.
Functions may change between releases, so name the exact version you've
tried:

```toml
sector64 = "=1.0.26"
```

# Licence

MIT or Apache-2.0, as you like.
