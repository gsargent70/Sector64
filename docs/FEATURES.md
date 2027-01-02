# Sector64 feature list

Sector64 is a clean-room, dependency-free Rust toolkit for Commodore disk
images and archives, with a C64-styled GUI and fifteen command-line tools. This
is the project's single list of features: what's built, what's planned, and
ideas for later.

## How to use this list

- Pick features by ID (e.g. `EDIT-08`). Each ID is one implementable,
  testable unit, and IDs never change.
- New ideas go in the **Ideas inbox** as soon as they come up, then move
  into a section once discussed.
- A feature's row is updated in the same change that builds it.

**Status:** `Idea` (captured) · `Planned` (wanted) · `Doing` (on a branch,
PR in Notes) · `Done vX.Y.Z` (shipped; `Done (unreleased, #162)` until the
release) · `Dropped` (reason in Notes)

**Size:** `S` an afternoon · `M` a day or two · `L` several PRs

**Where:** `core` = the library (`src/`), `GUI`, `CLI`. Most features touch
the core plus one front end.

---

## Ideas inbox

| ID | Idea | Notes |
|---|---|---|
| TOOL-12 | Real Drive through a Greaseweazle: read a 1541, 1571 or 1581 floppy in a PC drive as a D64, D71, D81 or (from the flux) a G64, and write those back, by launching Greaseweazle Tools (`gw`) as OpenCBM's tools are launched | follow-up to TOOL-03, asked for 2026-12-26; C64 formats only; `gw` is a separate public-domain program; the code for running it is to be shared with a separate floppy-imaging program, kept dependency-free so it can live here; needs a Greaseweazle and a 5.25-inch drive to test on |
| CLI-14 | Command-line tools: accept file names that aren't UTF-8 (`s64arc`, `s64cvt`, `s64lha`, `s64pack`, `s64tap` and `s64wr3` stop with a crash message); refuse to replace an existing output without `--force` in `s64pack`, `s64basic`, `s64cvt` and `s64wr3`, as `s64conv` does; and `s64conv` with many inputs says what each conversion changed, as it does for one | found 2026-12-31 by an independent review of the whole program; refusing to replace is a change scripts would notice, so the user decides |
| APP-64 | Packaging: `install.sh` follows `CARGO_TARGET_DIR` (it can install old programs), `itch-publish.sh` stops when the signature can't be downloaded, release builds use a locked `Cargo.lock` and actions pinned to a commit, and publishing waits for the `crate` job | found 2026-12-31 by an independent review of the whole program; `Cargo.lock` is untracked on purpose today, so the user decides |
| APP-65 | Saving runs in the background, so a big CMD image going to a slow stick or a NAS doesn't freeze the window | found 2026-12-31 by the reader of #194 to #198: since APP-60 a save waits until the drive has the data |
| APP-66 | Quitting asks about a program typed in the BASIC editor that hasn't been added to a disk or saved | found 2027-01-01 while building APP-63, which covers only the Sector and Hex Editors; its "changed" mark is there already (`BasicEditor::modified`) |
| TOOL-07 | Real Drive for 8050/8250 (and SFD-1001) disks through `imgcopy` and the ZoomFloppy's IEEE-488 port: write and read D80/D82 | follow-up to TOOL-03; needs an IEEE drive to test on |
| VIEW-19 | Packed FLI Graph and Hires Manager pictures, and more paint programs (Vidcom 64, Blazing Paddles, Saracen Paint, Hi-Eddi, Image System, Artist 64, Interpaint) | follow-up to VIEW-15; the two packers work backwards and their published description is marked as unsure, so real files are needed to check against; the rest are plain layouts, planned for set G |

---

## 1. Formats (FMT)

Reading and writing disk images and archives (core, used by both front
ends).

| ID | Feature | Size | Status | Notes |
|---|---|---|---|---|
| FMT-01 | Read D64, D71, D81 disk images | M | Done v1.0.0 | |
| FMT-02 | Read G64 (GCR bitstream, decoded to D64) | M | Done v1.0.0 | read-only |
| FMT-03 | Read CMD D2M: native (DNP) and 1581 partitions | M | Done v1.0.0 | |
| FMT-04 | Read T64, LNX, LBR and P00 | M | Done v1.0.0 | |
| FMT-05 | Read and write Zip-Code sets | M | Done v1.0.0 | |
| FMT-06 | ARC/SDA: store, pack, squeeze, crunch, squash | L | Done v1.0.0 | methods reversed from 6502 code |
| FMT-07 | LHA/SFX `-lh1-` | M | Done v1.0.0 | |
| FMT-08 | Wraptor 3 (WR3) | M | Done v1.0.0 | |
| FMT-09 | GEOS ConVerT (CVT), VLIR records split out | M | Done v1.0.0 | |
| FMT-10 | TAP datasette images | M | Done v1.0.0 | |
| FMT-11 | Write T64, LNX, LBR and P00 archives | M | Done v1.0.0 | |
| FMT-12 | Write to D64/D71/D81 and CMD-native D2M | L | Done v1.0.0 | DNP BAM bit-order fix in v1.0.6 |
| FMT-13 | Format conversion in one step (e.g. D64 → D81, archive or T64 → disk) | M | Done v1.0.14 | core `sector64::convert` (`convert_disk`, `convert_files`); CLI `s64conv` (13th tool); GUI File > Convert To; disk to disk keeps names, locks, separators, name and ID; a T64 stores every file as PRG (c1541's `tape` reads them so), so it notes SEQ/USR; REL and GEOS skipped with the reason (EDIT-08) |
| FMT-16 | Open disk images and archives inside ZIP files | M | Done v1.0.15 | core `sector64::zip` + a clean-room DEFLATE decoder (`sector64::inflate`, RFC 1951) with CRC-32; a ZIP of one image opens it (read-only), others list members (double-click opens one); CLI tools take .zip; checked against Python zlib/zipfile and Info-ZIP |
| FMT-15 | Extract PRGs from TAP files by decoding the C64's own (KERNAL) tape format | M | Done v1.0.16 | core `sector64::tapdecode` (speed calibrated per leader, check bits, checksums, either copy); .tap opens in the GUI and reads in s64ls/s64conv/s64cmp/s64find; s64tap lists files; turbo-loaded parts reported; on the real Azimuth tape, VICE loads the same bytes |
| FMT-19 | GEOS VLIR files: read every record, so their size is right and extracting gives the whole file, as a CVT | M | Done v1.0.17 | core `src/vlir.rs` (`Disk::is_vlir`, `read_whole`, `vlir::is_cvt`); found from the entry, so CMD and plain-header disks too; listed at full size, extracted as NAME.cvt; byte for byte as `c1541 geosread` (tests/c1541_geos.rs), except fonts with leading missing records, where c1541 drops the data; disk-to-disk copy and s64conv now refuse VLIR files on any disk instead of copying the index |
| FMT-17 | CRT cartridge info (type, banks, chip packets) in the preview, and extract the ROM banks | S | Done v1.0.17 | core `src/crt.rs` (C64, C128, CBM-II, VIC-20, Plus/4 signatures; hardware names for the types cartconv lists); .crt lists as the cartridge then one row per chip; GUI CRT preview mode; s64ls/s64cmp/s64find/s64conv read it; 18 types checked against cartconv -f and its CRT-to-bin output |
| FMT-18 | X64 (header-wrapped D64) and CBM 8050/8250 D80/D82 disk images | M | Done v1.0.17 | `Geometry::Cbm8050`/`Cbm8250` (four zones; header 39/0, BAM 38/0,3,6,9; directory 39/1), `format_d80`/`format_d82` byte for byte as c1541 formats them, both ways with c1541 and its -validate (`tests/c1541_d80.rs`); X64 read past its 64-byte header and saved with it (`is_x64`, `image_bytes`); GUI New Disk, Convert To, Open/Save, s64write format, s64conv; Run in VICE refuses an 8050 disk and gives VICE an X64's plain disk |
| FMT-20 | Convert a GEOS disk to a GEOS disk (keep the GEOS header, so its GEOS files come along) | S | Done v1.0.19 | `convert_disk` makes a D64/D71/D81 target GEOS (`Disk::make_geos`: the signature and a border block where the source keeps its own, on the directory track for a 1581) and copies the border's files there (`border_files`, `geos_border`); D80/D82 stay plain (GEOS doesn't use them); `c1541 geosread` reads every GEOS file of a converted disk as from the original, and `c1541 -validate` changes nothing; the sample 1581 GEOS disk converts with all 13 GEOS files whole |
| FMT-14 | CMD-native subdirectories: list and map the files inside them | M | Done v1.0.19 | core `src/cmddir.rs`: `Disk::tree` (each subdirectory's files after its entry, with `DIR/NAME` paths), `subdirectory`, `find_path`, `is_subdirectory`; the block map, validate and repair see every file (repair fixes them where they are, and frees lost blocks again on such disks); a non-empty subdirectory can't be scratched (as CMD's RD); type mnemonics `dir` and `cbm`; CLI `s64ls` lists the tree (JSON adds `path`, `depth`), `s64extract` takes `DIR/NAME`, `s64find`/`s64cmp` see them; convert skips a subdirectory with the reason; GUI shows what a subdirectory row is, and its Disk Map and Validate cover them; no CMD ROM for an oracle, so fixtures are built from the published layout |
| FMT-21 | GUI: open a CMD subdirectory in the pane (browse into it and back, extract, add, rename, scratch there) | M | Done v1.0.20 | core: a current directory, as CMD DOS's CD (`Disk::enter_subdirectory`, `leave_subdirectory`, `leave_to_top`, `current_path`): `directory`, `find_entry` and every file operation act there; a subdirectory's directory grows anywhere on the disk and its entry counts the new block; tree, block map, validate, repair and convert always read from the top; GUI: Enter or a double-click opens a DIR row, Backspace (Cmd+Up on a Mac) or View > Up a Directory goes back, the title shows the path; add, drop, rename, delete, lock, move, type, undelete and F5 both ways act in it; a boot menu only at the top |
| FMT-22 | Copy and convert CMD subdirectories: their files come along (to another CMD disk as subdirectories, or flattened with a choice of names) | S | Done v1.0.20 | core `Disk::make_subdirectory` (CMD DOS's MD), `copy_subdirectory_from` (whole onto a CMD disk, nested ones too; flattened elsewhere), `files_under`, `subdirectory_members`, `cmddir::FlatNames` (`Path`: `DIR/NAME` cut to 16, or `Name`); `convert_disk` flattens by path (`convert_disk_with` chooses), `s64conv --names path\|name`; GUI F5 on a DIR row copies it whole onto a CMD disk (into its open directory) or flattened by path onto other disks and into a new archive, one Undo step; `copy_file_from` now refuses a DIR entry (F5 used to copy its header blocks as a file); `c1541` reads a flattened D64 by path name and its validate changes nothing |
| FMT-23 | Read NIB/NBZ (nibtools raw images): decode to a D64 as a G64 is, with the same health report | M | Done v1.0.23 | `nib::to_d64_with_extras` (`src/nib.rs`): unpacks an NBZ, cuts each track to one turn (header to the same header again) and shares the G64 decoder (`g64::decode_tracks`); read-only, in every tool and the GUI, with the file types registered; Write to Drive gives an open NIB or NBZ to nibwrite as it is, and now a G64 or NIB opened from a ZIP too; checked against `nibconv`'s own NIB and NBZ of a D64, one with read errors and the Epyx G64 (`tests/nibconv_nib.rs`). NB2 (sixteen reads a track) is refused |
| FMT-24 | Write a G64 from a D64, with the error table's bad sectors written bad, for emulators and `nibwrite` | M | Done v1.0.23 | File > Convert To > G64 and `s64conv`; `g64::from_disk`: 20, 21, 22, 23, 27 and 29 read as the same error on a 1541 (24 as 23, since a 1541 never gives 24); 40 tracks too; other disks and archives go onto a D64 first; refused for a disk read from a G64 or NIB, whose protection isn't kept. Checked with `nibconv`, `c1541` and the 1541's ROM in VICE (`tests/g64_write.rs`) |
| FMT-25 | More CMD images: D1M and D4M, and DHD hard-drive images with several partitions | M | Done v1.0.25 | core `src/partition.rs`: `partition::table` reads the partition table of a D1M, D2M, D4M or DHD, `Disk::load_partition` opens a 1541, 1571, 1581 or native partition in place (edits stay in the image), `partition::build` makes an image from disks; GUI: a Partition box, Save writes the whole image, Save As .d64/.d71/.d81 the partition alone, images over 32 MB read-only; CLI: `s64ls --partitions`, `--partition=N` on `s64ls`, `s64extract`, `s64conv`, `s64write`. A real two-partition D2M matches `c1541`; no DHD, D1M or D4M file was to hand (built from the published layout) |
| FMT-26 | 40- and 42-track D64s as SpeedDOS and Dolphin DOS keep them: their BAM layouts, format, write | S | Done v1.0.22 | started 2026-12-08: new 40-track disks in SpeedDOS ($C0), DolphinDOS ($AC) or stock layout (`Disk::format_40`, `s64write format … speeddos/dolphindos/d64-40`, New Disk's D64/40); files run onto 36-40 under SpeedDOS/DolphinDOS; 42-track D64s (205,312/206,114 bytes) open, and 41-42 are never written (no DOS's BAM has them); `c1541` reads back files written across 36-40 (it knows neither extended BAM, so the layouts come from the published format); a disk with 36-40 all full can't show its DOS and opens as stock |
| FMT-27 | Write a TAP from PRGs in the KERNAL's tape format (for TAPuino and real datasettes) | M | Done v1.0.24 | the reverse of FMT-15: `src/tapwrite.rs`, File > Convert To > TAP and `s64conv` (a `.prg` as input too); programs only, the rest listed with why; `tests/vice_tap.rs` loads them from tape on a C64 in VICE and compares memory |
| FMT-28 | Turbo tape decoders (Turbo Tape 64, Novaload and the other common loaders) | L | Planned | set H; FMT-15 reports turbo parts but can't read them |
| FMT-29 | Make a cartridge: a PRG into an autostarting 8K/16K generic CRT | M | Done v1.0.24 | File > Make Cartridge… on the selected program, `s64conv [--program NAME] [--start ADDRESS] … out.crt`; `src/cartridge.rs`: BASIC runs from 8K only (16K covers BASIC's ROM), machine code or a `SYS` line up to 16K; `tests/vice_cartridge.rs` starts them on a C64 in VICE and reads them with `cartconv` |
| FMT-30 | Make an EasyFlash cartridge: many PRGs (picked, or all of a disk's programs) into one EasyFlash CRT (up to 1 MB) with a start menu that lists them and runs the one picked | M | Done v1.0.26 | the user's idea, 2026-12-08; File > Make EasyFlash… and `s64conv --easyflash`; our own menu and loader in 6502 assembly (`src/easyflash/menu.asm`), no EasyFlash or EasyProg code; keyboard and joystick; programs up to all of $0400-$FFFF; tried on a C64 in VICE only, not on a real EasyFlash |
| FMT-31 | TAP to WAV and WAV to TAP: a sound file to record onto a real cassette, and a recording of a tape back into a TAP | M | Planned | added 2026-12-26; follow-up to FMT-27; the WAV reader and writer stay in the core, no dependency; set H |
| FMT-32 | VICE snapshots (VSF): show the screen a snapshot holds and save its memory as a PRG | M | Planned | added 2026-12-26; checked against snapshots `x64sc` writes; set L |
| FMT-33 | Make a Magic Desk cartridge: many PRGs into one CRT with a start menu, for the cheaper cartridge boards | S | Planned | added 2026-12-26; follow-up to FMT-29 and FMT-30 (EasyFlash, set E); checked in `x64sc` and with `cartconv`; set L |
| FMT-37 | More files to open: DFI (DreamLoad) images, M2I listings, `.hdd` hard-drive images, and ARK and SPY archives | M | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; read only is enough for M2I and `.hdd`; set M |
| FMT-38 | CMD native disks on their own: open a bare `.dnp`, and New Disk makes one of a chosen size | S | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; a native partition can already be saved as a `.dnp`; goes with FMT-35; set M |
| FMT-39 | 40-track D64s as PrologicDOS keeps them (its BAM place, and its disk name and ID), and Add Tracks: turn a 35-track D64 into a 40-track one | S | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; follow-up to FMT-26 (SpeedDOS and Dolphin); set M |
| FMT-40 | 1581 partitions (the CBM entries of a D81): open one and work in it, as a CMD subdirectory is opened | M | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; today they are listed and refused; set M |
| FMT-36 | CMD images: say so when two partitions of a table overlap, or one covers the system area, instead of opening both for editing (a change to one would change the other) | S | Planned | found 2026-12-27 by the review of set D; only a damaged or hand-made table has this; set Q |
| FMT-41 | Damaged and crafted files can't crash, hang or fill the memory, and nothing is written or read wrongly in silence: a CMD disk claiming more tracks than it has, an LNX with absurd numbers, a ZIP or T64 that repeats its data, a program too high in memory for a T64, a damaged LHA member; some valid ZIPs were called damaged | S | Done v1.0.26 | found 2026-12-31 by an independent review of the whole program. T64: a program reaching `$FFFF` was written with an end address of 0 and read back as 2 bytes; it's now refused by name (`container::t64_refusal`). Inflate threw away bytes read ahead when a stored block followed a short end code, as ZIPs written on the fly have (since v1.0.23); checked against zlib with flushes. A ZIP unpacks to at most 1 GB. LHA's CRC is checked |
| FMT-34 | `--partition=N` on the other tools that read a disk (`s64val`, `s64find`, `s64cmp`, `s64cat`), so a partition past the first can be validated and repaired from the command line | S | Planned | found 2026-12-27 while building FMT-25, which gave it to `s64ls`, `s64extract`, `s64conv` and `s64write`; set Q |
| FMT-35 | Make and change CMD images: a new D1M, D2M, D4M or DHD from disks (`partition::build` is in the core already), add or delete a partition, and format a native partition | M | Planned | found 2026-12-27 while building FMT-25, which only reads and edits the partitions that are there; set Q |

## 2. Browse and preview (VIEW)

Seeing inside files without extracting them.

| ID | Feature | Size | Status | Notes |
|---|---|---|---|---|
| VIEW-01 | Directory listing with type badges, sort and filter | M | Done v1.0.0 | |
| VIEW-02 | HEX and PETSCII TEXT preview | S | Done v1.0.0 | |
| VIEW-03 | BASIC listing preview, C64 BASIC V2 | M | Done v1.0.5 | |
| VIEW-04 | BASIC 7.0 (C128) and Simons' BASIC dialects | M | Done v1.0.6 | checked against petcat |
| VIEW-05 | GFX: sprites and characters, hires or multicolour | M | Done v1.0.7 | |
| VIEW-06 | DIS: 6502 disassembly, starting at the SYS target | M | Done v1.0.8 | all 256 opcodes checked against VICE |
| VIEW-07 | PIC: Koala, Art Studio, Advanced Art Studio, Doodle! | M | Done v1.0.8 | pixel-checked against VICE |
| VIEW-08 | geoPaint pictures in PIC | L | Planned | set G; needs a GEOS geoPaint decoder first |
| VIEW-09 | SID music info: title, author, release, load/init/play addresses, songs | S | Done v1.0.14 | core `sector64::sid` (PSID/RSID v1-4, from the published format); GUI SID preview mode; DIS starts at a SID's init; a `.sid` opens as a one-tune listing (so s64find/s64cmp/s64conv read it too) |
| VIEW-10 | Search by name across a listing, or inside files for text or hex bytes | M | Done v1.0.12 | core `sector64::search`; GUI Find window (Ctrl+F) shows matches in the hex preview or the Sector Editor |
| VIEW-11 | Play a SID tune: Run in VICE (Ctrl+R) starts a selected SID tune in VICE's `vsid` player | S | Done v1.0.14 | a .sid, or a PSID/RSID on a disk or in an archive; the parser is now checked against vsid (tests/vsid_sid.rs) |
| VIEW-12 | Screen dumps: show 1000-byte screen plus colour RAM files as a PETSCII screen | S | Done v1.0.20 | PIC preview, Save as PETSCII; `screendump` |
| VIEW-13 | Hex diff in Compare Panes: two differing files side by side with the changed bytes marked | M | Done v1.0.20 | Bytes button in Compare, `s64cmp --bytes` |
| VIEW-14 | More BASIC dialects: BASIC 3.5 (Plus/4, C16) and 4.0 (PET, with the CBM-II's extra keywords at `$0003`), listed and tokenized, and told apart from VIC-20 programs, which load at the same addresses | M | Done v1.0.24 | follow-up to VIEW-04; `--list=3.5`, `--dialect=4.0` and the BASIC editor too; checked byte for byte against petcat and against the keyword tables in the machines' ROMs (VICE's copies). Not done: the VIC-20 Super Expander's keywords, which can't be told from a PET's or Plus/4's |
| VIEW-15 | More picture formats: FLI Graph, FLI Designer, AFLI, Hires Manager, Drazpaint, Amica Paint, and packed Koala and Doodle! | M | Done v1.0.24 | for PIC and the gallery; `tests/vice_pictures.rs` compares them pixel by pixel with the VIC-II in VICE, FLI shown by a real raster routine; layouts from Codebase64's list. Not shown: FLI Graph's and Hires Manager's packed files (VIEW-19) |
| VIEW-16 | Disassembler labels: KERNAL and I/O names, branch targets as labels, export as assembler source (ACME/64tass) that builds back to the same bytes | M | Done v1.0.24 | follow-up to VIEW-06; core `src/names.rs` (KERNAL, vectors, VIC-II, SID, CIA names) and `src/asm.rs`; DIS shows labels and Save as Source; CLI `s64extract --asm[=64tass|acme]`; `tests/asm_rebuild.rs`: every opcode, random files and VICE's BASIC and KERNAL ROMs build back byte for byte with 64tass and with ACME |
| VIEW-17 | Export the directory as the C64 shows `LOAD"$",8`: a PNG in the C64 font, or PETSCII text, for sharing | S | Done v1.0.20 | core `src/dirlisting.rs`: `c64_listing` (each line as the drive sends it, with reverse flags) and `to_petscii`; `s64ls --petscii`; GUI File > Export Directory ▸ Picture (PNG, drawn with C64 Pro Mono through `ab_glyph`, saved with `png`, both already in eframe's build), PETSCII File, Text; `tests/vice_dirlisting.rs`: after `LOAD"$",8` on a C64 in VICE, the BASIC lines in memory are Sector64's PETSCII lines byte for byte, on a 1541 and a 1581 disk (the DOS's fixed line length included) |
| VIEW-18 | Estimated load time of each file on a stock 1541, from where its blocks lie | S | Dropped | measured in VICE (x64sc, true drive emulation, stock KERNAL, 36 loads): a block takes about 617,000 cycles (0.62 s PAL) whatever the interleave, since the C64's serial transfer is slower than the drive reading ahead; interleaves 1 to 20 load a 40-block file within about 2% of each other, so a stock estimate is blocks × 0.62 s and says nothing about layout; a fast-loader model can't be checked here (their ROMs aren't free to use). EDIT-18/DISK-11's wording corrected to match |
| VIEW-20 | Recognise crunchers and packers: name the one a program was packed with (Exomizer, ByteBoozer, PuCrunch and others) in the preview | S | Planned | added 2026-12-26; goes with EDIT-21 (unpacking, set F); set F |
| VIEW-21 | Print a disk sleeve or label: a printable jacket (PDF or PNG) with the directory in the C64 font | M | Planned | two disks on one sleeve too (2026-12-28 audit); added 2026-12-26; follow-up to VIEW-17; set L |
| VIEW-22 | More ways out of a preview: a BASIC listing, text or disassembly as HTML or RTF or a PNG of the C64 screen; a picture, sprite sheet or character set saved as PNG or copied to the clipboard; the directory as CSV or HTML | M | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; today: text, assembler source, and the directory as PNG, PETSCII or text; check first what each preview can already save; set O |
| VIEW-23 | GEOS documents: Photo Album and photo scrap pictures, and a geoWrite document as readable text | M | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; geoPaint is VIEW-08; with set G; set G |
| VIEW-24 | Still more paint programs in PIC: Centauri, GigaPaint, MonoMagic, Paint Magic, Picasso 64, Rainbow Painter, Run Paint, Micro Illustrator, CDU Paint, Face Painter, Cheese, Dolphin Ed and Garfield | M | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; follow-up to VIEW-15 and VIEW-19; each layout from its published description, checked against VICE as VIEW-15 was; set O |
| VIEW-25 | Preview options: character sets shown as 2x2 fonts, and the text preview in 40 or 80 columns with or without word wrap | S | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; check first what GFX and TEXT do today; set O |

## 3. Editing (EDIT)

Changing disks and building archives.

| ID | Feature | Size | Status | Notes |
|---|---|---|---|---|
| EDIT-01 | Create blank D64/D71/D81; add, rename, delete; save | M | Done v1.0.0 | |
| EDIT-02 | Build a new archive and save it as T64/LNX/LBR/P00 | M | Done v1.0.0 | |
| EDIT-03 | Undo and redo | M | Done v1.0.5 | |
| EDIT-04 | Copy files between two disks (Copy window) | M | Done v1.0.7 | exact names, types, lock flags; the window was retired in APP-15 for Dual Panes |
| EDIT-05 | Copy across panes with F5 | S | Done v1.0.9 | |
| EDIT-06 | BASIC text → runnable PRG (V2, 7.0, Simons'), the reverse of VIEW-03/04 | L | Done v1.0.10 | core `sector64::tokenize`, `s64basic`, GUI BASIC editor; checked against petcat and the C64/C128 ROMs |
| EDIT-07 | Directory editing: reorder, separator/"art" entries, disk name and ID, lock/unlock | M | Done v1.0.14 | core `sector64::diredit` (`move_entry`, `add_separator`, `set_locked`, `set_header`); GUI Edit menu, Alt+Up/Down, Ctrl+Shift+L; checked with c1541 -dir/-validate (D64, D81); separators read empty and copy as separators; Rename/Delete now act on the row, not the first entry with that name, and deleting directory art no longer frees the directory's own blocks |
| EDIT-08 | Proper REL and GEOS copy between disks (side sectors, VLIR records) | M | Done v1.0.18 | core `Disk::write_rel` (side sectors, and a super side sector on 1581/8250/CMD) and `copy_file_from`; GEOS files keep the info block and every VLIR record's blocks whole, onto a GEOS disk only (VICE's validate frees VLIR records on a disk that isn't GEOS); `c1541` reads REL copies as its own on all five disk kinds, `geosread` gets the same CVT; also fixed: `read_rel` found no records past a super side sector, and a new file in a freed first directory slot cut off the rest of the directory |
| EDIT-10 | Add Files: pick several at once; each one's type from its name (`.prg`/`.seq`/`.usr`/`.del`) or PC64 header (`.P00`/`.S00`/`.U00`/`.D00`), dropped files too; one undo step | S | Done v1.0.13 | other files keep their whole name and get the "other files as" type; REL (`.rel`, `.R00`) refused, see EDIT-16 |
| EDIT-14 | Boot menu: a BASIC program, first on the disk, that lists the disk's programs and loads the one picked | M | Done v1.0.15 | core `sector64::bootmenu` (BASIC V2 text through the EDIT-06 tokenizer); Edit > Add Boot Menu; `s64write menu`; up to 40 (two columns); RUN or SYS; run on a C64 in VICE (tests/vice_bootmenu.rs) |
| EDIT-11 | Directory art: a PETSCII character picker for entry names (Edit > Name Characters…) | M | Done v1.0.15 | core `Disk::set_name_raw`; glyphs from C64 Pro Mono's U+E000+code layout (hex without the font); listing draws graphics names with glyphs; the dialog takes the keyboard so Delete edits the name |
| EDIT-12 | Change a file's type (PRG/SEQ/USR/DEL) and a PRG's load address without the sector editor | S | Done v1.0.16 | core `Disk::set_type`, `Disk::set_load_address`, `diredit::parse_address`; GUI Edit > Type and Address… (disk or new archive, one undo step); `s64write type`/`address`; REL refused |
| EDIT-13 | Text files in and out: a .txt added as a SEQ with ASCII-to-PETSCII conversion, and SEQs extracted as readable text | S | Done v1.0.16 | core `petscii::text_to_petscii`/`petscii_to_text` (lossless: no-text codes as `{$xx}`); Add Files takes .txt; File > Extract as Text; `s64write add … text`, `s64extract --text`; checked against petcat -text |
| EDIT-16 | Add `.cvt` and `.R00` files to a disk as GEOS and REL files | S | Done v1.0.19 | core `Disk::write_cvt` (sequential and VLIR CVTs, the inverse of `read_vlir_cvt`; GEOS disks only) and `p00_record_length`; GUI Add Files and drag-and-drop take `.cvt` and `.R00`; `s64write import` takes both (it used to write an `.R00` as a REL entry without side sectors, a broken file); a CVT added by Sector64 reads in `c1541 geosread` as `c1541 geoswrite`'s own does, and an imported `.R00` reads record for record in `c1541`, on every disk kind |
| EDIT-17 | REL and GEOS files into archives: LNX records a REL file's record length, and a GEOS file can go as its CVT | S | Done v1.0.19 | `ImportFile` gains `record_len`; LNX writes and reads REL files as the LyNX description has them (record length between type and last-block size, side sectors in front; the reader had the two lines swapped and read side sectors as data); P00/R00 keep the record length; `Disk::archive_member` and `geos_cvt` (sequential GEOS files too); convert, the GUI's new-archive pane and `s64write import` use them, and a CVT member goes back onto a GEOS disk whole; T64/LBR refuse REL with the reason; `c1541 unlynx` takes no REL files, so LNX REL is checked against the description's example |
| EDIT-19 | Copy a REL member of an LNX from an archive pane onto a disk in the GUI, and let Convert To take REL members of an archive | S | Done v1.0.20 | listings carry a REL file's record length (`ListedFile::record_len`, from a disk, an LNX or an R00), and so do the GUI's rows; F5 and Convert To / `s64conv` write it with new side sectors onto any disk kind, or into an LNX, and leave out a REL file whose archive doesn't record its length (with the reason); `c1541` reads an LNX's REL member converted onto each of the five disk kinds record for record, and its validate changes nothing |
| EDIT-09 | BASIC editor: renumber, find/replace, and keep machine code after a listed program | M | Done v1.0.25 | follow-up to EDIT-06; core `sector64::renumber` (GOTO, GOSUB, THEN, RUN, ON lists, GO TO; ELSE, RESUME, TRAP, RESTORE and COLLISION where the BASIC has them; a jump to a missing line is left and reported), checked against RENUMBER on a C128 and a Plus/4 in VICE; `basic::tail` and `with_tail` put what followed the BASIC back at its address (shorter BASIC is padded, longer refused); CLI `s64basic --renumber=START,STEP` and `--keep-code <prg file>`; GUI: Renumber, Find/Replace/All with an Undo, Ctrl+F and F3 in the editor, and List Selected keeps the code |
| EDIT-15 | Hex editor for a whole file, with undo (the sector editor works one block at a time) | M | Done v1.0.20 | Tools > Hex Editor (Ctrl+H); `Disk::rewrite_entry` |
| EDIT-18 | Write new files with the drive's own interleave (10 on a 1541, as CBM DOS lays them out), not one block after another | S | Done v1.0.19 | core `src/alloc.rs`: first block on the track nearest the directory, then the drive's interleave (10 on a 1541, 6 on a 1571 and 8050, 5 on an 8250, 1 on a 1581 and CMD native), directory blocks 3 apart; every writer uses it (new files, copies, REL, GEOS); `tests/c1541_alloc.rs` writes and scratches the same files as `c1541` on every disk kind and gets the same image byte for byte; also: new D81s get the 1581's I/O byte `$C0` in their BAM blocks, as `c1541` writes it; CMD native corrected in DISK-13 (#110): from track 1 sector 64, block after block |
| EDIT-20 | Make a disk from a folder: drop a folder in the GUI, or `s64write build` from a manifest (names, types, order, separators) for build pipelines | S | Done v1.0.20 | core `src/build.rs`: `host_file` (Add Files' typing by name, moved from the GUI), `parse_manifest` (`disk`, `file PATH [as NAME] [type] [locked]`, `separator`, `menu`; errors name the line), `folder_manifest`, `build` (all or nothing); `s64write build <image> <folder\|manifest> [--force]`; GUI File > New > Disk from Folder…, a dropped folder makes a D64 (D81 when it doesn't fit) or adds to the open disk; `tests/s64write_build.rs`: `c1541` lists and reads the built disks and its validate changes nothing |
| EDIT-21 | Unpack crunched programs: run the decruncher in a built-in 6502 emulator until it jumps to the program, and save the unpacked PRG | L | Planned | set F; clean room, no packer code; checked against VICE memory dumps |
| EDIT-22 | Sprite and character-set editor: edit what GFX shows pixel by pixel and save it back; export to and import from PNG | L | Planned | added 2026-12-26; follow-up to VIEW-05; set L |
| EDIT-23 | PNG to a C64 picture: turn a PC picture into a Koala or hires picture file on the disk | M | Planned | added 2026-12-26; the reverse of VIEW-07; set G |
| EDIT-24 | Add a BASIC start line to a machine-code program (`10 SYS2061`), so it runs with `RUN` | S | Planned | added 2026-12-26; the program has to be moved or already load above the line; set F |
| EDIT-25 | Batch rename and sort: rename many entries by pattern (case, prefix, numbering) and sort the directory by name, type or size | S | Planned | added 2026-12-26; follow-up to EDIT-07; CLI `s64write` too; set I |
| EDIT-27 | Directory entry details: switch the "closed" flag (the `*` of a splat file), set the block count shown (to any number, or back to what the chain has), add an empty entry, show scratched entries in the listing, and remove an entry without freeing its blocks | M | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; for directory art and for looking at damaged disks; undelete (DISK-09) already brings scratched files back; set N |
| EDIT-28 | Line names up: pad the selected names to 16 characters at the left, centre or right | S | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; goes with EDIT-25 (batch rename and case); set I |
| EDIT-29 | Separator set: a list of separator lines the user keeps and edits, to pick from in Add Separator (today it adds one fixed line to rename) | S | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; kept in the settings; set I |
| EDIT-30 | Clipboard: cut, copy and paste files between panes and windows, and in the Sector and Hex Editors copy bytes as hex, decimal or text, paste them, and fill a block or a selection with one byte | M | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; set N |
| EDIT-26 | BASIC renumber: Simons' BASIC `RESET <line>` keeps its old line number, and a jump to a number of more than nine digits is reported as "jumps to 4294967295" | S | Planned | found 2026-12-27 by the review of set D; set F |

## 4. Disk tools (DISK)

Checking and inspecting a disk's structure.

| ID | Feature | Size | Status | Notes |
|---|---|---|---|---|
| DISK-01 | Validate: every file chain against the BAM | M | Done v1.0.0 | |
| DISK-02 | Disk map: every block, coloured by owner | M | Done v1.0.6 | |
| DISK-03 | Compare Panes: same / differs (first byte) / only on one side | M | Done v1.0.9 | core `sector64::compare` |
| DISK-04 | Validate **and repair**: rebuild the BAM, free orphaned blocks, drop broken entries, with undo | L | Done v1.0.10 | core `sector64::repair`; also ends broken chains and splits cross-linked files; BAM checked against `c1541 -validate` |
| DISK-05 | Sector editor: view/edit any track and sector in hex, jump from the disk map, follow chains | L | Done v1.0.12 | GUI; Write is one undo step; read-only disks view only |
| DISK-08 | Sector editor: type text into the PETSCII column, and search the whole disk for text or bytes | M | Done v1.0.14 | click the text column to type characters (C64 upper-case set); Find (TEXT/HEX with ??) goes block by block from the cursor, across block boundaries, wraps, highlights the match; Back returns |
| DISK-09 | Undelete: list scratched files the directory remembers and bring back those whose blocks are still free | M | Done v1.0.15 | core `sector64::undelete` (`Disk::scratched`, `Disk::undelete`); GUI Tools > Undelete…; `s64write deleted`/`undelete`; checked with c1541 (it scratches, we undelete, it reads back and validates) |
| DISK-06 | Compare window: "Copy missing files" button that copies everything that's only on one side across | S | Done v1.0.10 | either direction; follow-up to DISK-03 |
| DISK-10 | Disk health report: the D64 error-table bytes, tracks 36-40, unusual interleave, signs of copy protection | S | Done v1.0.18 | core `Disk::health` (`src/health.rs`), `Disk::error_table`; CLI `s64val --health [--json]`; GUI Tools > Disk Health…; a G64 now gets an error table from the sectors that don't decode (`g64::to_d64_with_errors`), matching `c1541 -bread` block by block, and a sector a track holds twice reads as its first copy, as in VICE |
| DISK-07 | Repair broken REL and GEOS files (rebuild side sectors, VLIR index) | L | Done v1.0.25 | core `src/repair/mend.rs`, in Validate / Repair and `s64val --repair`. REL: side sectors written again from the data chain; a chain that breaks, ends early or strays into another file linked again from the side sectors' list; both broken, it ends at the last whole record. GEOS VLIR: a broken record ends at its last readable block or is emptied, the others untouched. Checked with `c1541` (reads + validate) and on a 1541's ROM in VICE (`tests/vice_rel_repair.rs`). Removal is only offered when nothing can be made of the file |
| DISK-11 | Re-lay a disk: rewrite every file contiguously with the standard interleave (defragment, fix slow loads) | S | Done v1.0.19 | core `Disk::relaid` (`src/relay.rs`): on a copy, frees the files' blocks and the directory's, then writes each entry again in directory order with EDIT-18's layout; header, lost blocks, tracks 36-40, GEOS border, error table and files on the directory track stay put; refuses a disk that needs repair, 1581 partitions, a file whose chain runs through the header/BAM/directory (Zip-Code's loader does) and CMD native (DISK-13); CLI `s64val --relay [--dry-run] [-o]`; GUI Tools > Re-lay Disk (one Undo step); `tests/c1541_alloc.rs`: a disk `c1541` fragmented, re-laid, is the disk `c1541` makes writing the same files afresh; on a stock 1541 load times barely change, as VICE measured for VIEW-18: the layout matters to fast loaders |
| DISK-13 | Re-lay CMD native disks, subdirectories included | S | Done v1.0.20 | `Disk::relaid` now takes CMD native disks: files packed from the start, each subdirectory made again (`make_subdirectory`) with its entries written into it in order, nested ones too; every re-laid entry keeps its own bytes (a CMD file's date, the directory's block count) but for where its blocks are; **fix to EDIT-18 for CMD native**: new files now go from track 1 sector 64 on, the next free block after the last, as `c1541` writes a D2M and as the real CMD-written sample shows (they went from track 2, alternating round the directory track); blocks free still leaves track 1 out, as `c1541` counts; `tests/c1541_d2m_write.rs`: a D2M `c1541` fragmented, re-laid, has every file's blocks and the BAM `c1541` gives the same files written afresh, and `c1541` reads every re-laid file |
| DISK-12 | Health report: a sector a G64 track holds twice (copy protection), and tracks past 35 in a G64 | S | Done v1.0.19 | `g64::to_d64_with_extras` → `G64Extras` (sectors held more than once with their copy counts, tracks 36-42 with a sync and how many sectors read there, half tracks with a sync), kept by `Disk::load` (`Disk::g64_extras`); health report: Tracks 36-40 covers the G64's, new Sectors held twice and Half tracks checks, each a sign of protection; the Epyx sample shows its known 13/3 duplicate and a written track 36; fixtures are G64s built with a test GCR encoder (`c1541` can't make tracks past 35) |
| DISK-14 | BAM editor: allocate or free blocks by clicking in the Disk Map, with undo | S | Done v1.0.20 | Edit BAM in the Disk Map; `Disk::set_allocated` |
| DISK-15 | Collection catalog: index every file in a folder tree of images (names, types, hashes), find duplicates across images and search the whole collection | M | Done v1.0.24 | Tools > Collection… and `s64cat`; `src/catalog.rs`: a text file, SHA-1 of every file, only new or changed images read again (size and date), disks in ZIPs and Zip-Code sets too; a folder that's gone or empty never wipes the catalog; `tests/cli_cat.rs` |
| DISK-16 | Identify files against a DAT file the user supplies (TOSEC-style, CRC/MD5/SHA-1) | S | Done v1.0.23 | Tools > Identify… and `s64val --dat`; Logiqx XML and ClrMamePro text, one file or a folder of them (remembered); a ZIP by each file in it; nothing fetched from the internet. `src/dat.rs`, checked against Python's `hashlib` (`tests/dat_python.rs`) |
| DISK-17 | Merge several dumps of one floppy: build one image from the good sectors of two or more reads of the same disk, with a report of which read each sector came from | M | Planned | added 2026-12-26; D64s with error tables, G64s and NIBs as inputs; a sector that differs between two good reads is reported, not guessed; set K |
| DISK-18 | Recover files from a wrecked directory: find block chains no directory entry points to and offer them back as files | M | Planned | added 2026-12-26; today DISK-04 only frees those blocks; follow-up to DISK-09 (undelete); set K |
| DISK-19 | Block-level compare: two images sector by sector (G64s track by track), shown on the Disk Map | S | Planned | added 2026-12-26; Compare Panes (DISK-03) works file by file; CLI `s64cmp` too; set K |
| DISK-21 | Edit a D64's error table: set or clear a sector's error code (20 to 29) from the Disk Map, adding the table when the image has none | S | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; the table is read and shown today (DISK-10) and written to a G64 (FMT-24); set K |
| DISK-22 | Fill the free blocks with a chosen byte (wipes what scratched files left), and a setting for the byte new disks are filled with | S | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; makes undelete impossible, so it has to say so; set N |
| DISK-23 | GEOS: a command that makes the open disk a GEOS disk, and a window for a GEOS file's info (date, description, class) with the date and description editable | M | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; `Disk::make_geos` is in the core already (FMT-20 uses it); needs the GEOS boot disk to check, with set G; set G |
| DISK-24 | A setting for the interleave new files are written with (the drive's own stays the default) | S | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; follow-up to EDIT-18; set N |
| DISK-25 | Edits that fail change nothing, and 1581 partitions are never taken for files: a failed delete, write or copy leaves the disk byte for byte as it was; a 1581 partition can't be deleted, changed, copied or converted as a file; a CMD subdirectory that's moved keeps counting its own blocks | S | Done v1.0.26 | found 2026-12-31 by an independent review of the whole program (the user asked for it). `Disk::atomic` keeps what an edit overwrites and puts it back on an error. Deleting a partition could free another file's blocks, a REL file with broken side sectors was half deleted, and moving a subdirectory left its header pointing at another entry, whose block count then grew |
| DISK-26 | Deleting a GEOS file frees all its blocks: the info block and every VLIR record, not just the index; Undelete brings them all back | S | Done (unreleased, #201, #204) | found 2026-12-31 by an independent review of the whole program: a 7-block VLIR file freed 1. `Disk::geos_extra_blocks`; checked with `c1541 -validate`, which finds nothing left to free. Blocks another file uses and a broken record's blocks stay as they are. Undelete also takes a file a real drive scratched, whose records the drive leaves marked used |
| DISK-20 | Repair: when a REL file needs new side sectors and the disk is full, reuse its old side-sector blocks (today they only count as room when the file can still reach them, so removal is all that's offered; and old side sectors on the directory track count as room in the plan but are never handed out, so on a full disk the repair can be offered and then refused with nothing changed) | S | Planned | found 2026-12-27 while building DISK-07; a full disk whose directory lost the pointer is rare; set K |

## 5. Working with other tools (TOOL)

| ID | Feature | Size | Status | Notes |
|---|---|---|---|---|
| TOOL-01 | Run in VICE: start the disk or selected program (x64sc / x128) | M | Done v1.0.8 | runs a temp copy |
| TOOL-02 | Drag files out of the list to the file manager | M | Idea | blocked until winit supports dragging out |
| TOOL-03 | Real drives through OpenCBM: launch its tools from Sector64 to write the open disk to a real 1541/1571/1581 (`d64copy`, `imgcopy`; `nibwrite` for a G64) through an XUM1541/ZoomFloppy, and to read a real disk in (`d64copy`, `nibread`), plus `cbmctrl` for drive status and commands | M | Done v1.0.22 | GUI Tools > Real Drive… (`gui/src/drive.rs` logic, `drive_ui.rs` window and jobs): a launcher only, as Run in VICE is for VICE; finds the tools on PATH, in a chosen folder or the usual places; writes a temp copy (unsaved edits included) with `d64copy` (D64, 40 tracks with `-e 40`; D71 `-2 --no-warp`), `imgcopy` (D81) or `nibwrite` (an open G64); reads with the same, G64 with `nibread` + `nibconv`, then saves and opens the image; Detect, Status, Directory, Reset Bus and DOS commands with `cbmctrl`; confirms writes and commands that can change the disk; output and progress live; Cancel sends Ctrl+C so the tools reset the bus; failures found in the output, since d64copy, imgcopy and nibtools exit with 0 when they fail; a directory or DOS command fails on a drive error (20 and up but 73), and the status line shows the drive's answer; tested with fake tools, and on a real JiffyDOS 1541 through a ZoomFloppy (a D64 read matches `c1541`; format, write, byte-identical read-back and Cancel on a scratch floppy) and a real 1571 (double-sided format, D71 write and identical read-back, G64 read and nibwrite leaving the disk identical); the tools run through `stdbuf -o0` so nibtools' output and progress show live; nibtools need an XP1541 parallel cable on a 1541 (a 1571 uses its fast serial line); on a real JiffyDOS 1581 (2026-12-08, fixed in #137): imgcopy needs `-d 1581` (otherwise it takes the drive for an 8050 and refuses the D81) and `--no-warp` to read (warp segfaults), a crashed tool is reported as a crash, and D81 writes use `-b` (only the blocks the BAM uses: 399 blocks in 2 min 21 s instead of 25 min for the whole disk); a whole-disk write read back identical (29 min); never copies or links their code (OpenCBM and nibtools are GPL) |
| TOOL-04 | Send to a 1541 Ultimate or Ultimate 64 over its network API: run a PRG, mount the open disk | M | Done v1.0.25 | Tools > Send to Ultimate…; GUI only (the core has no networking); tested against a stand-in device, and item 95 on a real one |
| TOOL-05 | Run in VICE reuses a VICE that's already running (attach and autostart through its remote monitor) instead of starting a new one | S | Done v1.0.24 | follow-up to TOOL-01; only a VICE Sector64 started, of the same machine; Sector64 connects, then has VICE close the port, so nothing else can give it orders (`ViceLine` in `gui/src/vice.rs`); Settings has "A new VICE for each run" |
| TOOL-06 | Export for SD2IEC, Pi1541 and Kung Fu Flash: a folder of images with names those devices take, and optionally a file browser PRG | S | Done v1.0.24 | File > Export for a Device… and `s64conv --for DEVICE`; `src/device.rs`: formats and name limits from each device's own docs, anything else made a D64 or D81; the browser is the user's own, copied first; a second run only brings the card up to date; `tests/device_export.rs` |
| TOOL-08 | Read from Drive keeps the NIB `nibread` makes, as well as the G64 | S | Done v1.0.23 | "Keep the NIB too", shown when reading a G64: on at first, remembered; saved beside the G64 with the same name, or a number added when there's one already |
| TOOL-09 | Real Drive: show or hide the tools' output while a job runs, leaving the progress bar; the choice is remembered | S | Done v1.0.23 | shown at first; hidden, a job leaves its name, spinner, progress bar and Cancel, then how it went, with the reason if it failed; what Detect, Status, Directory and DOS commands answer shows either way |
| TOOL-11 | Fix: Read from Drive as a D64 hung for good on a track the drive can't find (an unformatted or badly damaged one, or a 35-track floppy read as 40 tracks), and stopping it could leave the ZoomFloppy stuck until it was unplugged | S | Done v1.0.23 | in `d64copy`'s warp mode the drive waits for a missing track forever, so D64s are read with `--no-warp` (97 s rather than 73 for a healthy disk, the same bytes). First the drive's job queue is asked, through `cbmctrl`, whether tracks 18, 1, 35 and any past 35 are there (a third of a second each): a 35-track floppy is read as 35 tracks, and a blank one says so. A missing track among the rest takes about a minute and a half and goes in the error table. A cancelled read no longer says the floppy may be half written. On the real 1541 (2026-12-16): the floppy that hung reads in 100 s, and with track 30 wiped in 170 s, only that track in the error table; a 40-track floppy reads whole. The job is a seek (`$B0`): a read job never ends on a track past 35 that's there, as the ROM has no sector count for it |
| TOOL-16 | Real Drive: when a floppy was read but can't be saved to the chosen place, keep the copy and say where it is | S | Done (unreleased, #202) | found 2026-12-31 by an independent review of the whole program: the temporary folder went, and the floppy had to be read again. The NIB kept beside a G64 too |
| TOOL-10 | Real Drive: Format Disk, and an offer to format when Write to Drive finds the floppy isn't | S-M | Done v1.0.23 | 1541 (`UJ`, then the drive's `N0:`), 1541 with 40 tracks (`cbmformat -x`), 1571 both sides (`U0>M1` first) and 1581; asks for a name and ID, warns, and reads the disk back. A write first checks the floppy: a D64 through TOOL-11's track check (a 40-track image needs 40 tracks), a D71 or D81 by the drive's answer to `I0`; a G64 needs no format. Format and Write writes the image that was confirmed, even if another disk has been opened since. Also fixed: `UJ` typed as a DOS command hung, as the drive was asked for its status while still resetting. On the real 1541 (2026-12-16): a floppy wiped to blank, for a 35-track image and again for a 40-track one, was offered a format, formatted, written and read back identical |
| TOOL-15 | Run in other emulators: launchers the user sets up (a name, the program, and its arguments with places for the disk, the file's name and its number), for CCS64, Hoxs64, Emu64 and the like, beside Run in VICE | M | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; set P |
| TOOL-13 | Send to Ultimate: find the Ultimates on the network (they answer a UDP ident call) and offer them in a list, so no address has to be typed | S | Planned | found 2026-12-27 while building TOOL-04; set P |
| TOOL-14 | Send to Ultimate: "Run Disk" (mount the open disk, then load and run its first or selected program, as Run in VICE does), and saving a disk the C64 changed back into Sector64 | M | Planned | found 2026-12-27 while building TOOL-04; needs a way to type on the C64 (the firmware has a keyboard-buffer call) and to read a drive's image back; set P |

## 6. Command-line tools (CLI)

| ID | Feature | Size | Status | Notes |
|---|---|---|---|---|
| CLI-01 | Ten tools: s64ls, s64extract, s64write, s64val, s64pack, s64arc, s64lha, s64wr3, s64cvt, s64tap | L | Done v1.0.0 | see CLI.md |
| CLI-02 | `s64extract --list` (BASIC listing) and `s64val --map` (block map) | S | Done v1.0.7 | |
| CLI-03 | Compare two disks or archives from the command line | S | Done v1.0.10 | `s64cmp`; core `sector64::listing` reads any disk or archive |
| CLI-04 | `--json` output for scripts: `s64ls`, `s64val`, `s64cmp`, `s64find` | M | Done v1.0.15 | a small JSON writer in the CLI's `common` (the core stays dependency-free); exit statuses unchanged; tests read it back with a strict reader |
| CLI-07 | Directory editing from the command line: `s64write name`, `lock`/`unlock`, `move`, `separator`; `#N` picks an entry by place | S | Done v1.0.14 | core from EDIT-07; `delete`/`rename` take `#N` too; checked with c1541 |
| CLI-06 | Search from the command line: `s64find [--hex] [-l] [--max N] <pattern> <files>...`, text or hex inside the files of disks and archives | S | Done v1.0.14 | core from VIEW-10; offsets plus the first match's track/sector on a disk; grep-like exit codes; the 14th tool; s64cmp/s64conv/s64find share one loader |
| CLI-08 | `s64ls` lists archives and ZIP files too, not just disks | S | Done v1.0.16 | size, name, type, packed size and method, or why a file can't be read; `--json` for archives too; the shared loader now carries the archive's kind |
| CLI-05 | Repair from the command line (`s64val --repair`) | S | Done v1.0.17 | safe fixes by default, `--all` for those that can lose data, `--dry-run`, `-o`, `--json`; repeats until nothing more applies; a G64 needs `-o`; c1541 -validate changes nothing on the result |
| CLI-09 | Shell completions and man pages for the CLI tools | S | Done v1.0.18 | made from CLI.md by `tests/cli_docs.rs` into `packaging/man` and `packaging/completions/{bash,zsh,fish}` (a golden test; `SECTOR64_BLESS=1` remakes them); every tool takes `-h`/`--help` and `-V`/`--version`; `install.sh` and the Linux tarball install them; checked with `groff -ww` and by completing in `bash` |
| CLI-10 | `s64sh`: an interactive shell and script runner with c1541-style commands and history | M | Planned | set I |
| CLI-11 | Batch over many files: the tools take folders and globs, `-r`, and `-d OUTDIR` | S | Done v1.0.20 | `common::expand_inputs`: a folder stands for the disk images and archives in it, in name order (`-r` into its folders; dot-names left out), and a `*`/`?` pattern a Windows shell leaves alone is matched; `s64ls`, `s64val` (every mode; `-o` with one image only) and `s64find` take many, each after a `==> path <==` line, or with `--json` one array with each report's `path`, exiting with the worst status; `s64conv -d OUTDIR --to FMT` converts many (no overwriting without `--force`, nor one input over another's output); `s64extract -d OUTDIR` writes every file of each input to `OUTDIR/<input>/`, named as the window's Extract names them (`listing::host_name`, moved from the GUI) |
| CLI-12 | Publish the core crate on crates.io, with docs.rs pages and examples | S | Doing (#191) | ready to publish: metadata, a front page (`docs/CRATE.md`, its code run as tests), three examples, no broken links in the docs, and `packaging/check-crate.sh`, which CI runs; 86 files, 321 KB; **waits for the user**: a crates.io account and `cargo publish`, which can't be undone |
| CLI-13 | Bug: `s64val` on a folder took the archives in it too, each failing with "unknown D64 image size", so a collection with any archive always failed. A folder now stands for its disk images only (the user's choice, 2026-12-08); an archive named on its own says it's an archive, not a disk | S | Done v1.0.22 | found running `s64val -r` over the samples |

## 7. GUI and app (APP)

| ID | Feature | Size | Status | Notes |
|---|---|---|---|---|
| APP-01 | C64-styled egui GUI with PETSCII font, manual in Help | M | Done v1.0.0 | |
| APP-02 | Linux and Windows builds and the release workflow | M | Done v1.0.1 | itch.io publishing added in v1.0.5 |
| APP-03 | Drop a file on the window to open or add it | S | Done v1.0.4 | needs X11 on Linux |
| APP-04 | Open Recent and a recent-files start screen | S | Done v1.0.5 | |
| APP-05 | File / Disk / Preview / Help menus with shortcut hints; disk logo | S | Done v1.0.8 | |
| APP-06 | Dual-pane view: two disks side by side, Tab to switch | M | Done v1.0.9 | |
| APP-07 | Background loading with a progress bar | M | Done v1.0.15 | Open, Open Recent, drops and the unsaved-changes prompt read and decode on a thread; an OPENING overlay (after 150 ms) shows bytes read, then Decoding, with Cancel; the result goes to the pane that asked; a failed open now keeps the pane |
| APP-08 | Grow the window to fit the preview or long names | S | Done v1.0.26 | the user's choice, 2026-12-30: turning the preview or Dual Panes on widens a window too narrow for both sides, never wider than the screen; turning it off gives the width back, also after a restart; it never moves while browsing, and a window resized by hand since is left alone; checked live on floating and tiled Wayland and on X11; Wayland doesn't say where a window is, so one near the right edge can run past it; `gui/src/grow.rs` |
| APP-09 | macOS build: universal, unsigned Sector64.app and CLI tools in a zip | M | Done v1.0.11 | CI builds, tests and starts it; v1.0.11 (Intel) tried by hand on macOS 14, incl. Run in VICE: all worked; Apple Silicon not tried by hand |
| APP-14 | Menus regrouped as File / Edit / View / Tools / Help; Quit, Select All (Ctrl+A), Preview (Ctrl+P), F1, Help pages for shortcuts and About | S | Done v1.0.13 | from the 2026-11 review: File held 19 items |
| APP-15 | Retire the Copy window: Dual Panes does all it did | S | Done v1.0.13 | Copy window from EDIT-04 (v1.0.7) predates Dual Panes (APP-06, v1.0.9) |
| APP-17 | New Disk dialog (File > New > Disk Image…, Ctrl+N): name, ID, D64/D71/D81 with blocks free; Enter creates, Esc cancels | S | Done v1.0.13 | from the 2026-11 review; New disk and New archive now ask before replacing unsaved edits, as Open does |
| APP-18 | Split `gui/src/main.rs` (8,400 lines) into modules; one Esc chain; one "listing changed" reset | M | Done v1.0.13 | from the 2026-11 review; fixes: one Esc closed two or three windows at once; New Disk/Archive left a read-only disk behind the disk map; GUI crate now rustfmt-clean |
| APP-19 | Fix: a new archive with unsaved files was thrown away without asking (Open, New, Quit); it now gets the same Save first / Discard / Cancel prompt as a disk | S | Done v1.0.13 | found building APP-17; the title shows (unsaved)/(saved) |
| APP-16 | Fix: Up or Down with a filter typed could crash (indexed past the filtered rows) | S | Done v1.0.13 | found in the 2026-11 review |
| APP-13 | Fix: the preview pane left part of a narrow window unpainted (other windows showed through) | S | Done v1.0.12 | its header now wraps to fit; DIS scrolls sideways like HEX; a test runs the whole UI headless at several widths |
| APP-20 | File associations: double-clicking a .d64 etc. opens Sector64 (Linux MIME types in the installer and .desktop file, Windows "Open with") | S | Done v1.0.17 | `packaging/sector64-mime.xml` (shared-mime-info names; adds D2M and PC64, CRT by magic so certificates stay certificates); the .desktop file now names the real types; install.sh/uninstall.sh and the Linux tarball's INSTALL.txt register them and make Sector64 the app only where none is set; Windows zip gets register-file-types.cmd / unregister-file-types.cmd (HKCU only, OpenWithProgids, default only where none is set), tested in a Wine prefix; macOS stays APP-10 |
| APP-21 | Picture gallery: thumbnails of every picture on a disk at once, using the PIC decoder | M | Done v1.0.18 | View > Picture Gallery (Ctrl+G); the focused pane's disk or archive, found as PIC's AUTO finds them; framed in the border colour; a click selects the file and shows it in the PIC preview; made again when the listing changes |
| APP-10 | Open disk images from Finder (double-click, "Open with", drop on the Dock icon) | M | Planned | macOS sends these as Apple events winit 0.30 ignores; follow-up to APP-09 |
| APP-11 | Sign and notarize the Mac app | S | Idea | once enrolled; needs an Apple Developer account ($99/yr) |
| APP-12 | Test the Mac GUI by remote control in CI (or a Mac over SSH): file dialogs, drag-and-drop, shortcuts, Run in VICE | M | Idea | less urgent now v1.0.11 was tried by hand; follow-up to APP-09; needs the runners to allow scripted clicks and keys, not tried yet |
| APP-22 | Settings: text size and UI scale, colour themes (C64 blue, light, high contrast), remembered pane layout | M | Done v1.0.26 | text size and the panes came with APP-33 (v1.0.22); Settings > Colours: C64 blue (as it was), Light, High contrast; pictures keep the C64's colours; a test holds text to WCAG contrast, 4.5 in Light and 7 in High contrast; `gui/src/theme.rs` |
| APP-23 | A browser (WASM) build, so people can try Sector64 on its itch page | M | Planned | set J; egui runs in the browser; files through upload and download |
| APP-24 | Flatpak and AppImage packages, and an AUR package once the account exists | M | Done v1.0.26 | AppImage (updates itself) and a Flatpak to install from GitHub, not Flathub (the user's choice 2026-12-30), allowed to start the user's VICE and OpenCBM outside its sandbox; both checked in CI on clean systems. Two AUR packages are written and build; putting them there is APP-59 |
| APP-25 | Tabs: several disks open in each pane | S | Done v1.0.26 | opening, New Disk and New Archive never replace what's open (the user's choice, 2026-12-30): each gets a tab, so only closing a tab or quitting asks about unsaved changes, naming every one; an open file is shown, not opened twice, and read again if it has changed on disk; Open and drops take several files (40 at once); a ZIP's disks open beside its listing; Ctrl+T, Ctrl+W, Ctrl+Tab, middle click; `gui/src/tabs.rs` |
| APP-26 | Update checker: look for a new version on GitHub or itch.io on a schedule the user sets (off, at start, daily, weekly, monthly), show what's new, and download and install it with one button | M | Done v1.0.21 | Help > Check for Updates… (cadence Never / each start / daily / weekly / monthly, Check Now, notes, Skip This Version); asked once on the first run (Check weekly / Don't check), off until then; GitHub `releases/latest`, or itch's `wharf/latest` for an itch app install (then: update in the itch app); Download and Install only for a release package unpacked into a writable folder (detected from the program's place: tarball `bin/` + INSTALL.txt, Windows README-WINDOWS.txt, Mac app in its package or alone), else Open Download Page with the reason; the package's own `.minisig` must check against the built-in key with the comment `sector64 <tag> <file>` (APP-27); unpacked with the core's inflate/ZIP reader (paths checked, no links); installed by staging beside the copy, swapping file by file and putting everything back on any failure; Restart Now goes through the unsaved-changes check and starts the new copy on exit; `gui/src/update.rs`, `update_ui.rs`; ureq (rustls) + serde_json + minisign-verify in the GUI crate only; tests: a fake HTTP server (404, cut short, forged signature, unsigned, nobody answering), whole-window clicks through check → install → Restart Now, GNU tar and Python zipfile as independent package writers, planted bugs caught; tried live on the Linux build against a local fake release: found at start-up, installed, restarted into the new files |
| APP-27 | Sign releases with minisign: the release workflow signs every asset and `SHA256SUMS` (key in a GitHub Actions secret), the public key goes in the README and the app, and the docs say how to check a download | S | Done v1.0.21 | `packaging/sign-release.sh` signs each package and `SHA256SUMS` (trusted comment `sector64 <tag> <file>`) and checks each against `packaging/minisign.pub` before upload; the publish job installs minisign and reads the key and password from the secrets; PR builds try it with a throwaway key; `itch-publish.sh` checks `SHA256SUMS.minisig`; README says how to check a download; user's choice 2026-12-07: free (ISC), done before APP-26; doesn't replace Apple or Windows code signing, so the macOS and SmartScreen warnings stay (APP-11) |
| APP-28 | Faster ZIP files: opening a ZIP that holds one disk no longer unpacks every member first, and DEFLATE and CRC-32 use lookup tables | S | Done v1.0.22 | from the 2026-12 review; a 500-disk, 51 MB ZIP opened in the GUI in 3.5 s, now 0.9 s; `s64ls` 3.3 s → 0.73 s, listings identical |
| APP-29 | A file that won't open says why in plain words, naming it (a disk image's size and the sizes it could be, a moved or deleted file, an unknown type with the ones Sector64 opens), in the middle of an empty window with Open Another… | S | Done v1.0.22 | from the 2026-12 review: a cut-short D64 said only "malformed or unrecognized container archive" |
| APP-30 | An open disk or archive with no files shows its header and "No files on this disk yet" with how to add some; a disk listing none with blocks in use points to Disk Health and Undelete | S | Done v1.0.22 | from the 2026-12 review: it showed the start screen, as if nothing had opened |
| APP-31 | Start screen: what Sector64 is for, Open… (the main button) and New Disk…, the drop hint only where drops arrive; the status line says "42 files in NAME" instead of "42 item(s) loaded" | S | Done v1.0.22 | from the 2026-12 review: the start screen had no buttons and told Wayland users to drag files in |
| APP-32 | The first-run "check for updates?" question waits for the start screen instead of popping up over the first file opened | S | Done v1.0.22 | from the 2026-12 review |
| APP-33 | Edit > Settings… (Ctrl+,): Folders (Output with Open, VICE, OpenCBM), Updates (schedule, Check Now), Appearance (text size, kept; the preview pane and its mode, kept; panes), Reset Appearance that leaves folders and schedules alone | M | Done v1.0.22 | from the 2026-12 review: settings were spread over the Output row, View menu, Help and Real Drive, and text size couldn't be kept |
| APP-34 | A small icon toolbar under the menus: Open, Save, New Disk, Extract, Preview, Dual Panes, in the C64 pixel-icon style, with names and shortcuts on hover; View > Toolbar (and Settings) hide it, kept, Reset Appearance brings it back | S | Done v1.0.22 | from the 2026-12 review: every action needed a menu or a shortcut |
| APP-35 | Bug: Ctrl+Q froze the window instead of quitting (Linux and Windows, since #54): the shortcut sent Close from inside egui's input closure, which holds the context lock | S | Done v1.0.22 | found 2026-12-08 while automating hand checks |
| APP-36 | Bug: Settings ran off both sides of a small window at a large text size (900×600 at 150%), and the saved text size lost to egui's own remembered zoom when the two differed. The folder fields now take what their buttons leave, the Appearance rows wrap, the window scrolls sideways if it must, and the saved size is applied first | S | Done v1.0.22 | found 2026-12-08 while automating hand checks |
| APP-37 | Bug: picking from a File submenu (New ▸, Open Recent ▸, Convert To ▸, Add Files ▸, Export Directory ▸) left the File menu open over the window: a submenu's close only closes itself | S | Done v1.0.22 | found 2026-12-08 while automating hand checks |
| APP-38 | Bug: a long notice at the top right (e.g. the error for a cut-short D64) ran off the window's left edge instead of wrapping | S | Done v1.0.22 | found 2026-12-08 while automating hand checks; the notice is at most 360 wide, never wider than the window allows, and wraps |
| APP-39 | Bug: with nothing open and the preview pane on, the start screen's Open… and New Disk… ran under the preview pane at a large text size, or below the bottom panel | S | Done v1.0.22 | found 2026-12-08 while automating hand checks; the buttons stack when there's no room side by side, and the start screen fits its height or scrolls |
| APP-40 | A built-in C64 font, so C64 Pro Mono needn't be installed | M | Done v1.0.22 | user's idea and choice 2026-12-08: an installed C64 Pro Mono wins, Settings > Use the built-in C64 font switches; `gui/assets/sector64-c64.ttf` made by `tools/c64-font/make_font.py` from Viznut's public-domain Unscii-8 (as NightCarrier's built-in Commodore font, same shapes and shades), each pixel a square, C64 Pro Mono's metrics and PETSCII code points (U+E000/U+E100 + PETSCII, U+EE00/U+EF00 + screen code); directory pictures and text-screen previews no longer need C64 Pro Mono; all 512 screen-code glyphs checked pixel for pixel against NightCarrier's table; egui's font covers what Unscii lacks (⚠) |
| APP-41 | Bug (tests): the GUI tests left a temp folder per test per run (~800 `/tmp/s64gui-*` after a day), and a cancel test that hung could leave its fake `d64copy` looping for ever | S | Done v1.0.22 | found at the 2026-12-08 wrap-up; now one root per run, `<temp>/s64gui-tests/<pid>` (`gui/src/test_temp.rs`), and each run removes the roots of runs that have ended (Linux: PID gone; elsewhere: untouched for a day); the fake loop gives up after 10 s |
| APP-42 | Bug: with the preview pane on, in a narrow window at a large text size, the start screen's "or drop a disk image" line ran under the bottom panel (Windows, macOS and X11; Wayland doesn't draw it) | S | Done v1.0.22 | found 2026-12-09 from failing CI; the logo makes way when the rest doesn't fit. Two GUI tests also passed only here: they used this desktop's Wayland session and its installed `nibconv` |
| APP-43 | Fix: on a first run started with a file that can't be opened, the "Check for Updates" question covered the "Couldn't open that" message | S | Done v1.0.23 | it waits while the message is up, as it does while a file is open |
| APP-46 | Fix: what a review of set A found | S | Done v1.0.23 | Cancel just after Format could still let the format through; `s64write` wrote a D64 over a G64 or NIB it was asked to edit, and so did Save when one was named `.d64`; the drive number could be changed under the offer to format; blocks `d64copy` gave up writing counted as written, and a 42-track image was written to a floppy with 40; a G64 sector with no data could read as the next one's; `U:` hung as `UJ` did; a long path to OpenCBM pushed the Format button out of the window |
| APP-44 | Bug (Linux, NVIDIA): the window stopped answering while hidden on another workspace, so the desktop said it wasn't responding | S | Done v1.0.22 | user's report 2026-12-11. With vsync on, NVIDIA's Wayland driver blocks `swap_buffers` on the UI thread until the window is shown again; vsync is now off on Linux, and `FramePacer` limits drawing to 120 frames a second |
| APP-45 | Bug (Linux): while a file window was open the program waited for it and answered nothing, so the desktop said it wasn't responding | M | Done v1.0.22 | user's report 2026-12-11, while choosing a disk. Every file window now runs on its own thread (`gui/src/ask.rs`); the main window dims, takes no input and says what it's waiting for |
| APP-47 | A setting for the interface font: Regular (an ordinary font) for menus, buttons, windows and messages, with the C64 font kept for the directory, the previews and the editors | M | Done v1.0.24 | the user's idea and choices, 2026-12-16: C64 stays the default, for v1.0.24. Edit > Settings > Interface font; `load_font` sets the Proportional family, `fixed_text()` is for interface text in columns; symbols the ordinary font lacks come from the fixed-width one. Also: the folder rows in Settings no longer cut off their last button |
| APP-48 | Full screen with F11, Alt+Enter and View > Full Screen | S | Done v1.0.24 | set C (the user's choice, 2026-12-19); on every system; Esc leaves it when it has nothing to close; Sector64 always starts in a window, with the size it had before; `gui/src/fullscreen.rs` takes the keys out of the input, so Alt+Enter doesn't also extract. Seen under Wine with `SECTOR64_DEBUG=fullscreen=6` |
| APP-49 | Fixes found by automating hand checks: the Picture Gallery wraps its thumbnails to its width, Disk Health fits a short screen, Compare's byte view stays quick on large files | S | Done v1.0.24 | found 2026-12-20 writing tests for hand checks 26-32 (the user asked for the list to be automated where it could be). Gallery: each thumbnail took the rest of its row's width and then grew, so four always shared the first row: the window was 730 points wide, couldn't be narrowed and ran off narrow screens; each now asks for its whole size (`allocate_ui`). Disk Health: its list of checks was up to 380 high whatever the screen, so on a 360-high one the window ran off both edges; it takes what's left. Compare's Bytes: the two files were compared and 4096 rows laid out every frame (32 ms on 100 KB, optimised); the diff is kept in egui's frame cache and only rows in sight are laid out (0.2 ms) |
| APP-50 | Fixes from the independent review of v1.0.24: Enter in a text field no longer also extracts the selected file, `s64conv --for` expands `*` on Windows, Compare's byte view fills its area, BASIC for another machine is refused as a cartridge, a save name typed without its ending never replaces a file, quitting lets a device export finish its file | S | Done v1.0.24 | found 2026-12-24 by one reader of everything since v1.0.23; the user asked for the review. The Enter and save-name faults were in v1.0.23 too (output folder, filter and Settings fields; Convert To) |
| APP-51 | Reopen what was open: start with the same disks and panes (and tabs, after APP-25) as when the program was closed, as a setting | S | Planned | added 2026-12-26; set J |
| APP-54 | File manager extras: an "Extract here" entry in Windows Explorer's right-click menu, and a preview or thumbnail of a disk's directory in Explorer and in Linux file managers | M | Planned | added 2026-12-28; from the 2026-12-28 audit against other Commodore disk editors; follow-up to APP-20 (file associations); set P |
| APP-55 | One running copy: a file opened from the file manager goes to the Sector64 that's already open, as a setting | S | Done v1.0.26 | from the 2026-12-28 audit against other Commodore disk editors; on unless Settings turns it off (the user's choice, 2026-12-30); a lock file says one is running, and it takes names over 127.0.0.1 with a secret only this user can read, from the same desktop session; `--new-window`; Wayland lets a program only ask for attention, not come forward; `gui/src/one_copy.rs`, run on Windows by `packaging/check-wine.sh` |
| APP-56 | Use a VICE palette file (`.vpl`) for the colours pictures and the C64 screen are drawn in | S | Done v1.0.26 | from the 2026-12-28 audit against other Commodore disk editors; Settings > Pictures > VICE Palette…; the PIC preview, gallery and directory PNG; the colours are kept, not the path; every C64 palette VICE 3.10 ships loads, and its Pepto (PAL) equals ours; GFX (sprites and characters) keeps its fixed colours, which stand for bit pairs; `gui/src/palette.rs` |
| APP-57 | Bug: on a Windows PC without a Vulkan driver, Sector64 closed at once without a word. It now draws with Direct3D 12, which every Windows 10 and 11 has, in software if need be | S | Done v1.0.25 | found 2026-12-29 on a new Windows 11 with no graphics driver; v1.0.1 to v1.0.24 were all built with Vulkan only, as eframe leaves wgpu's defaults off (v1.0.0 had OpenGL only and quits there too). `packaging/build-windows.sh` now refuses a program without Direct3D |
| APP-58 | Bug: on Windows, a window closed maximised comes back unmaximised and slightly bigger than the screen | S | Planned | found 2026-12-29 on Windows 11 while testing APP-57; eframe's own `persist_window`. NightCarrier fixed the same kind of bug by maximising just after the window opens |
| APP-60 | Saving never risks the file that's there: it's written beside it and put in its place once whole, in the GUI and the command-line tools; saving one partition of a CMD image as a disk of its own is a copy, and the image stays open and unsaved | M | Done v1.0.26 | found 2026-12-31 by an independent review of the whole program. `savefile::save` keeps permissions, owner and links, and writes in place where a new file can't go. A save on a full disk used to leave the image cut short. Saving partition 3 as a D81 marked the whole image as saved, so changes in the others were lost, and the next Save wrote another partition over the D81; a CMD image named `.d81` was cut down to one partition by Save |
| APP-61 | Extracting never replaces a file, and a dialog about one file never changes another: a name that's taken gets ` (2)`; Type and Address and Name Characters close if the list changes while they're open; `s64extract -d` gives two inputs with the same name a folder each | S | Done v1.0.26 | found 2026-12-31 by an independent review of the whole program. The user's choice: number the name rather than ask. `A/B` and `A:B` both became `A_B`, one over the other, and files already in the output folder were replaced. The same file extracted again is left as it is (`savefile::save_new`). A disk file called `..` stopped `s64extract -d` |
| APP-62 | A failed update keeps the old files it can't put back and says where they are, and closing Sector64 waits for an update that's replacing its files | S | Done v1.0.26 | found 2026-12-31 by an independent review of the whole program: the old files were deleted whether or not they'd gone back, and the window said nothing had changed. A download that hasn't begun to install just stops on closing |
| APP-63 | Quitting asks about Sector and Hex Editor changes that haven't been written | S | Done (unreleased, #203, #204) | found 2026-12-31 by an independent review of the whole program: only unsaved disks were asked about. Save first writes them to their disk, in a hidden tab or the other pane too, then saves it; if one can't be written, nothing is saved and it says why. The Sector Editor's Write also refuses a block that has changed since the edit began, instead of putting the old bytes back. `gui/src/unwritten.rs` |
| APP-59 | Put `sector64` and `sector64-bin` on the AUR | S | Planned | split from APP-24, 2026-12-30: both are in `packaging/aur` and build; **waits for the user's AUR account** (registration was closed on 2026-11-30); then `packaging/aur/update.sh` after each release |
| APP-53 | Register `.d1m`, `.d4m` and `.dhd` with Windows and macOS too (FMT-25 added them to the Linux file types and the Open dialog only) | S | Planned | found 2026-12-27; set Q |
| APP-52 | Tests: `vice_dirlisting` and `vice_screendump` have their own copy of the VICE monitor code and now and then time out on a busy machine (VICE drops a command sent while it's answering the one before). Move them to `tests/vice/mod.rs`, which sends a dropped command again | S | Planned | found 2026-12-27 while building EDIT-09's VICE test, which hit the same thing and fixed it in the shared harness; set F |

---

## Feature sets: the next releases (a design choice; the user decides)

Written 2026-12-08, after v1.0.22 was finished (cut Fri 2026-12-11). One set
a release, one release every Friday. Call a set by its letter ("start set
A"); each feature in it is its own PR, stacked, merged together. A set that
runs late ships on the following Friday with whatever is merged, and the
rest moves up. Dec 25 and Jan 1 are release weeks too (the user's choice, 2026-12-08). Set C was merged early (2026-12-20) to ship with set B in v1.0.24, so the later sets moved up a week. Sets F to K were added 2026-12-20 (the user's choice): every open feature that isn't waiting on hardware, an account or winit has a release. Thirteen ideas from 2026-12-26 were placed on the same day (the user's choice): the small ones beside the feature they go with in sets F to J, the rest in set K, which had been left open, and a new set L. v1.0.26 went out on Jan 1 instead of Jan 8 (the user's choice), so the later sets moved up a week again.

| Set | Release | Theme | Features |
|---|---|---|---|
| A | v1.0.23 (Dec 18) | Preservation, with the real drives | FMT-23, TOOL-08, FMT-24, DISK-16, TOOL-10, TOOL-09 |
| B | v1.0.24 (Dec 25) | Collections and more ways out | DISK-15, TOOL-06, TOOL-05, FMT-27, FMT-29, APP-47 |
| C | v1.0.24 (Dec 25, with set B) | Previews | VIEW-14, VIEW-15, VIEW-16, APP-48 |
| D | v1.0.25 (Dec 29) | Fix and edit, and the Ultimate | EDIT-09, DISK-07, FMT-25, TOOL-04 |
| E | v1.0.26 (Jan 1) | Reach and polish | APP-24, APP-25, APP-22, APP-08, CLI-12, FMT-30, APP-55, APP-56; the fixes from the 2026-12-31 review: DISK-25, FMT-41, APP-60, APP-61, APP-62 |
| F | v1.0.27 (Jan 8) | Unpacking | EDIT-21, VIEW-20, EDIT-24, EDIT-26, APP-52 |
| G | v1.0.28 (Jan 15) | GEOS and more pictures | VIEW-08, VIEW-19 (the plain layouts), EDIT-23, DISK-23, VIEW-23 |
| H | v1.0.29 (Jan 22) | Tapes | FMT-28, FMT-31 |
| I | v1.0.30 (Jan 29) | The shell, and the ROM hand checks | CLI-10, EDIT-25, EDIT-28, EDIT-29, automating hand checks 18, 19, 57–59, 61, 62, 64, 65 |
| J | v1.0.31 (Feb 5) | Try it in a browser | APP-23, APP-51 |
| K | v1.0.32 (Feb 12) | Rescue | DISK-17, DISK-18, DISK-19, DISK-21, DISK-20 |
| L | v1.0.33 (Feb 19) | Make and show | EDIT-22, FMT-33, FMT-32, VIEW-21 |
| M | v1.0.34 (Feb 26) | More disks to open | FMT-37, FMT-38, FMT-39, FMT-40 |
| N | v1.0.35 (Mar 5) | Entries and blocks | EDIT-27, EDIT-30, DISK-22, DISK-24 |
| O | v1.0.36 (Mar 12) | More to see and to save | VIEW-22, VIEW-24, VIEW-25 |
| P | v1.0.37 (Mar 19) | Other programs | TOOL-15, APP-54, TOOL-13, TOOL-14 |
| Q | v1.0.38 (Mar 26) | CMD images, the rest | FMT-34, FMT-35, FMT-36, APP-53 |

- **Set A: Preservation, with the real drives.** Builds on TOOL-03
  while the hardware is on the desk.
  - FMT-23: open NIB and NBZ files as a G64 opens, with the same health
    report.
  - TOOL-08: Read from Drive keeps the NIB as well as the G64.
  - FMT-24: write a G64 from a D64, with bad sectors from its error table,
    so `nibwrite` can make a protected copy.
  - DISK-16: identify images against a DAT file the user supplies.
  - TOOL-10: format a floppy in the Real Drive window (Format… button, and
    an offer when Write to Drive finds the disk unformatted); the user's
    idea, added 2026-12-11.
  - TOOL-09: hide the Real Drive output, leaving the progress bar (the
    user's idea, 2026-12-11).
- **Set B: Collections and more ways out.**
  - DISK-15: a catalog of a whole folder tree of images, with duplicates
    and search.
  - TOOL-06: export a folder of images for SD2IEC, Pi1541 and Kung Fu Flash.
  - TOOL-05: Run in VICE reuses a VICE that's already running.
  - FMT-27: write a TAP from PRGs.
  - FMT-29: turn a PRG into an autostarting cartridge.
  - APP-47: an ordinary font for the interface, as a setting (the
    user's idea, added 2026-12-16).
  - Each is checked against VICE (`c1541`, `cartconv`, `x64sc`).
- **Set C: Previews.**
  - VIEW-14: BASIC 3.5 (Plus/4, C16), 4.0 (PET) and VIC-20 programs,
    checked against `petcat`.
  - VIEW-15: FLI, AFLI and other picture formats, pixel-checked against
    VICE.
  - VIEW-16: disassembler labels, and assembler source that builds back to
    the same bytes.
  - APP-48: full screen with F11 and Alt+Enter (added 2026-12-19).
- **Set D: Fix and edit.**
  - EDIT-09: BASIC renumber and find/replace.
  - DISK-07: repair broken REL and GEOS files, where today DISK-04 can
    only remove them.
  - FMT-25: D1M and D4M, and CMD hard-drive images with several
    partitions.
  - TOOL-04: send to a C64 Ultimate, 1541 Ultimate or Ultimate 64 over
    its network: run a PRG, mount the open disk (added 2026-12-20, tested
    on the user's C64 Ultimate).
- **Set E: Reach and polish.**
  - APP-24: Flatpak and AppImage (the AUR is APP-59).
  - APP-25: tabs, several disks in each pane.
  - APP-22: what's left of it, the colour themes; text size and the panes
    are already in Settings (APP-33).
  - APP-08: the window grows to fit the preview.
  - CLI-12: the core crate on crates.io.
  - FMT-30: an EasyFlash cartridge holding many PRGs, with a start
    menu (follows FMT-29 in set B).
  - APP-55: a file opened from the file manager goes to the copy
    that's already running (with the tabs, APP-25).
  - APP-56: a VICE palette file for the colours (with APP-22).

- **Set F: Unpacking.**
  - EDIT-21: unpack crunched programs by running the decruncher in a
    built-in 6502 emulator, checked against VICE memory dumps. Test files
    are made with exomizer, which is installed.
  - VIEW-20: name the cruncher a program was packed with, in the
    preview.
  - EDIT-24: add a BASIC start line (`10 SYS2061`) to a machine-code
    program.
  - EDIT-26: renumber follows Simons' BASIC `RESET`, and says a jump
    to an overlong number as it is.
  - APP-52: the two older VICE tests move to the shared harness, so
    they stop timing out on a busy machine.
- **Set G: GEOS and more pictures.**
  - VIEW-08: geoPaint pictures in PIC.
  - VIEW-19: the plain layouts only (Vidcom 64, Blazing Paddles, Saracen
    Paint, Hi-Eddi and the others). Packed FLI Graph and Hires Manager
    wait for real files.
  - EDIT-23: a PC picture (PNG) into a Koala or hires picture on the
    disk, pixel-checked through the PIC decoder.
  - DISK-23: make the open disk a GEOS disk, and a GEOS file's info
    with its date and description editable.
  - VIEW-23: Photo Album and photo scrap pictures, and geoWrite
    documents as text.
  - Needs the user's GEOS boot disk, which also lets hand checks 52–55
    be automated.
- **Set H: Tapes.**
  - FMT-28: Turbo Tape 64, Novaload and the other common loaders, so FMT-15
    can read the turbo parts it now only reports. Needs real turbo tape
    files to test against (downloading them needs the user's OK).
  - FMT-31: TAP to WAV for recording onto a real cassette, and a WAV
    recording back into a TAP. Checked by round trip and by loading the
    result in VICE.
- **Set I: The shell, and the ROM hand checks.**
  - CLI-10: `s64sh`, an interactive shell and script runner with
    c1541-style commands and history.
  - EDIT-25: batch rename by pattern and sort the directory, in the GUI
    and `s64write`.
  - EDIT-28: pad names to the left, centre or right (with EDIT-25).
  - EDIT-29: a kept set of separator lines to pick from.
  - Automate the hand checks that need ROMs: CMD (57–59, 61, 62),
    SpeedDOS or DolphinDOS (18, 19), JiffyDOS or Action Replay (64, 65).
    Needs those ROM files from the user.
- **Set J: Try it in a browser.**
  - APP-23: a browser (WASM) build for the itch page, with files through
    upload and download.
  - APP-51: reopen the disks, panes and tabs that were open, as a
    setting.
- **Set K: Rescue.** Getting data back from bad disks and bad dumps.
  - DISK-17: merge several dumps of one floppy into one image from the
    good sectors of each.
  - DISK-18: recover files from a wrecked directory by finding the
    block chains nothing points to.
  - DISK-19: compare two images block by block, on the Disk Map and in
    `s64cmp`.
  - DISK-21: set or clear a sector's error code in a D64's error table.
  - DISK-20: repair reuses a REL file's old side-sector blocks when
    the disk is full.
- **Set L: Make and show.**
  - EDIT-22: a sprite and character-set editor, with PNG export and
    import. The largest of the four; it moves to the next release if
    the set runs late.
  - FMT-33: a Magic Desk cartridge from many PRGs, checked in `x64sc`.
  - FMT-32: VICE snapshots: the screen, and memory saved as a PRG.
  - VIEW-21: a printable disk sleeve or label with the directory.
- **Set M: More disks to open.**
  - FMT-37: DFI, M2I and `.hdd` images, and ARK and SPY archives.
  - FMT-38: a bare `.dnp` opens, and New Disk makes one.
  - FMT-39: PrologicDOS 40-track D64s, and Add Tracks (35 to 40).
  - FMT-40: 1581 partitions open as CMD subdirectories do.
  - Fixtures come from the published layouts; real files of each kind
    would help (downloading them needs the user's OK).
- **Set N: Entries and blocks.**
  - EDIT-27: the closed flag, the block count shown, empty entries,
    scratched entries in the listing, and removing an entry without
    freeing its blocks.
  - EDIT-30: cut, copy and paste files; copy, paste and fill bytes in
    the Sector and Hex Editors.
  - DISK-22: fill the free blocks with a chosen byte, and a fill byte
    for new disks.
  - DISK-24: a setting for the interleave new files get.
- **Set O: More to see and to save.**
  - VIEW-22: listings and text as HTML, RTF or PNG, pictures as PNG or
    to the clipboard, the directory as CSV or HTML.
  - VIEW-24: thirteen more paint programs in PIC.
  - VIEW-25: 2x2 fonts, and 40 or 80 columns with word wrap in the text
    preview.
- **Set P: Other programs.**
  - TOOL-15: launchers for other emulators, beside Run in VICE.
  - APP-54: "Extract here" in Windows Explorer, and directory previews
    in file managers. The Explorer part needs a hand check on Windows.
  - TOOL-13: find the Ultimates on the network, so no address is typed.
  - TOOL-14: Send to Ultimate runs a disk, and saves back a disk the
    C64 changed. Both are tried on the user's C64 Ultimate (ask first).
- **Set Q: CMD images, the rest.** What FMT-25 left.
  - FMT-34: `--partition=N` on `s64val`, `s64find`, `s64cmp` and
    `s64cat`.
  - FMT-35: make a new D1M, D2M, D4M or DHD, add or delete a
    partition, format a native one.
  - FMT-36: say so when a table's partitions overlap.
  - APP-53: `.d1m`, `.d4m` and `.dhd` registered on Windows and macOS.

Sets M to P hold the twenty ideas of the 2026-12-28 audit, and the nine
found while building set D went into sets F, K, P and Q, all placed the
same day (the user's choice). Nothing unblocked is left after set Q:
what stays in the inbox is waiting, as listed below. Later sets take
new ideas, or any waiting item that has been unblocked.

Things that need the user in sets D and E: TOOL-04 is tested on the
user's C64 Ultimate (ask first); CLI-12 is published to crates.io by the
user's own login; APP-59 (the AUR) waits for the AUR account.

**Not in a set** (waiting on something outside the code):
- TOOL-07: needs an IEEE-488 drive.
- TOOL-12: waits for the shared Greaseweazle code to exist, and needs the
  user's Greaseweazle to test on.
- APP-11: needs an Apple Developer account.
- VIEW-19's two packed formats: need real files, since their published
  description is marked as unsure.
- TOOL-02 and APP-10: wait on winit (dragging out; Finder's Apple events).
- APP-12: needs the Mac runners to allow scripted clicks and keys, not
  tried yet.

**Earlier order, kept for the record:**
- Groups 1-3 (builders, finishing started work, inspecting and
  comparing) shipped in v1.0.20, and APP-26 and APP-27 in v1.0.21.
- v1.0.22 holds TOOL-03 (real drives), the 2026-12 review fixes
  (APP-30 to APP-40), CLI-13 and FMT-26.
- The rest of groups 4-8 became the sets above.

## Done by release

Releases v1.0.0–v1.0.4 established the formats, GUI, CLI and packaging;
the rows above give each feature's first release.

- **v1.0.5:** VIEW-03, EDIT-03, APP-04
- **v1.0.6:** VIEW-04, DISK-02
- **v1.0.7:** VIEW-05, EDIT-04, CLI-02
- **v1.0.8:** VIEW-06, VIEW-07, TOOL-01, APP-05
- **v1.0.9:** EDIT-05, DISK-03, APP-06
- **v1.0.10:** DISK-04, DISK-06, EDIT-06, CLI-03
- **v1.0.11:** APP-09
- **v1.0.12:** DISK-05, VIEW-10, APP-13
- **v1.0.13:** EDIT-10, APP-14, APP-15, APP-16, APP-17, APP-18, APP-19
- **v1.0.14:** EDIT-07, FMT-13, CLI-07, CLI-06, DISK-08, VIEW-09, VIEW-11
- **v1.0.15:** CLI-04, EDIT-11, APP-07, DISK-09, FMT-16, EDIT-14
- **v1.0.16:** CLI-08, EDIT-12, EDIT-13, FMT-15; fix: GEOS mixed-case names showed as dots (#81)
- **v1.0.17:** CLI-05, FMT-19, FMT-17, FMT-18, APP-20
- **v1.0.18:** EDIT-08, DISK-10, APP-21, CLI-09; fixes: a new file in a freed first directory slot cut off the rest of the directory, and REL files on D81/D82 read as empty (#89)
- **v1.0.20:** EDIT-20, CLI-11, VIEW-17, EDIT-19, FMT-21, FMT-22, DISK-13, VIEW-13, EDIT-15, DISK-14, VIEW-12; fixes: new files on CMD native disks are laid out as CMD DOS does (#110), and on macOS Cmd+Up out of a subdirectory no longer also moved the selection
- **v1.0.21:** APP-27, APP-26
- **v1.0.22:** FMT-26, TOOL-03, CLI-13, APP-28, APP-29, APP-30, APP-31, APP-32, APP-33, APP-34, APP-35, APP-36, APP-37, APP-38, APP-39, APP-40, APP-41, APP-42, APP-44, APP-45
- **v1.0.23:** FMT-23, FMT-24, DISK-16, TOOL-08, TOOL-09, TOOL-10, TOOL-11, APP-43, APP-46
- **v1.0.24:** DISK-15, TOOL-06, TOOL-05, FMT-27, FMT-29, VIEW-14, VIEW-15, VIEW-16, APP-47, APP-48, APP-49, APP-50
- **v1.0.25:** EDIT-09, DISK-07, FMT-25, TOOL-04, APP-57
- **v1.0.26:** APP-25, APP-55, APP-22, APP-56, APP-08, FMT-30, APP-24, DISK-25, FMT-41, APP-60, APP-61, APP-62
- **v1.0.19:** EDIT-18, DISK-11, FMT-14, EDIT-16, FMT-20, EDIT-17, DISK-12; fixes: `s64write import` wrote `.R00` files as broken REL files, and the LNX reader misread REL entries (#100, #102)
