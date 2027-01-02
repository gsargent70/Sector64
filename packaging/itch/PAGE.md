# The itch.io page

What goes on Sector64's itch.io page (https://gsargent.itch.io/sector64),
kept here so it changes with the program. `packaging/itch-publish.sh`
uploads the files; the page itself is edited on itch.io. When a release
adds something worth a line, change the description here first, then paste
it in.

## Settings

- **Kind of project:** Tool. **Classification:** Tools.
- **Title:** Sector64
- **Short description:** Browse, extract and build Commodore 64 disk
  images and archives, on Linux, Windows and macOS.
- **Pricing:** No payments, with donations open ("$0 or donate").
- **Cover image:** `sector64-itchio-cover.png` (630 × 500), drawn by
  `make_art.py`.
- **Theme (Edit theme on the page):** banner `sector64-itchio-banner.png`
  (1920 × 560), drawn by `make_art.py`, centred; BG `#6c5eb5` (the C64's
  border), BG 2 `#352879` (its screen), text `#e4e0ff`, links and buttons
  `#edf171` (its yellow). The banner's frame is the page's own colour, so
  the page looks like a C64 screen.
- **Screenshots:** the seven pictures `make-screenshots.sh` takes, in
  order, of made-up disks from `make_demo.py`.
- **Release status:** Released. **Platforms:** set by the channels.
- **Source code:** https://github.com/gsargent70/Sector64
- **Licence:** MIT or Apache-2.0

## Uploads (channels)

| Channel | File | Shown as |
|---|---|---|
| `linux` | `sector64-linux.zip` | Linux |
| `windows` | `sector64-windows.zip` | Windows |
| `mac` | `sector64-mac.zip` | macOS |

## Pictures

    python3 packaging/itch/make_art.py           # banner and cover
    OFFSCREEN=…/offscreen.sh sh packaging/itch/make-screenshots.sh

The screenshots need a debug build of the GUI (`cargo build -p
sector64-gui`) for its `SECTOR64_DEBUG` hooks. Everything on the demo
disks is made up by `make_demo.py`; never use a commercial disk.

## Description

**The Commodore 64 disk toolkit for Linux, Windows and Mac.**

Sector64 opens Commodore 64 disk images and archives, shows you what's
inside, lets you fix and change them, and writes them back to a real
floppy. It looks like a C64 screen, runs on Linux, Windows and Mac, and
comes with fifteen command-line tools for scripts. Made by gsargent and
Claude.

### Opens almost anything

**Disks:** D64 (35, 40 and 42 tracks), D71, D81, D80, D82, G64, NIB, NBZ,
X64, and CMD floppies and hard drives (D1M, D2M, D4M, DHD) with their
partitions and subdirectories.
**Archives and more:** T64, LNX, LBR, P00, Zip-Code sets, ARC/SDA,
LHA/SFX, Wraptor 3, GEOS CVT, TAP tapes, CRT cartridges, SID tunes, and
ZIP files holding any of them.

### Look inside

- BASIC listings (V2, 3.5, 4.0, 7.0 and Simons' BASIC) and 6502 disassembly with labels, saved as source for 64tass or ACME
- Koala Painter, Art Studio, Drazpaint, Amica Paint, FLI and AFLI pictures, sprites and character sets, and a
  gallery of every picture on a disk
- Hex, PETSCII text, SID tune details and cartridge banks
- Extract one file or the whole disk
- Identify a disk by its checksums, with a DAT file you supply

### Edit and repair

- Make new disks, drag files in, and copy between two disks side by side,
  with several disks open in tabs
- Rename, reorder, lock and add separator lines, with undo
- Check and repair damaged disks; the disk map shows which file owns each
  block
- Mend broken REL and GEOS files instead of losing them
- A sector editor, a hex editor, and a BASIC editor with renumber, find and
  replace
- Start a disk in the VICE emulator with one click, or send it to a 1541
  Ultimate, Ultimate 64 or C64 Ultimate over your network
- Make an autostarting cartridge (CRT) or a tape image (TAP) from a program,
  or an EasyFlash cartridge with a start menu from many
- Export a folder of disks for SD2IEC, Pi1541 or Kung Fu Flash, with names
  those devices take
- Catalog a whole collection: search every disk at once and find duplicate
  files
- Menus in the C64 font or an ordinary one, C64 blue, light and
  high-contrast colours, and full screen with F11

### Real drives

Format a floppy, write a disk image to a real 1541, 1571 or 1581, or read a
floppy into an image, through a ZoomFloppy (or another XUM1541) and the
free OpenCBM tools.

### For scripts

Fifteen command-line tools list, extract, convert, check and build disks,
with JSON output, man pages and shell completions, and they work on whole
folders at once. Everything is written from scratch in safe Rust, so a
damaged or crafted disk image can't crash it.

### Which download?

- **Windows:** unzip it and run `Sector64.exe`. Nothing to install.
- **Linux:** unzip it and run `bin/sector64-gui`; `INSTALL.txt` shows how
  to add it to your menu. Needs glibc 2.35 or newer (Ubuntu 22.04 and
  later). There's also an AppImage and a Flatpak on GitHub.
- **Mac** (Apple Silicon and Intel): experimental, and not signed by Apple,
  so macOS blocks it until you allow it; `README-MACOS.txt` explains how.
  The Intel version has been tried by hand on macOS 14; please tell us how
  Apple Silicon goes.

A new version comes out every Friday. **Help > Check for Updates** can
install it for you, after checking its signature. It only checks if you
say so, and nothing about you or your files is sent.

It's free and open source (MIT or Apache-2.0). If it saves you time, a
donation is welcome but never needed. The manual, the full feature list
and the source are [on GitHub](https://github.com/gsargent70/Sector64).
