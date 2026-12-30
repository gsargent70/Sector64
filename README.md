# Sector64

A small, clean-room Rust library (crate `sector64`) for Commodore **D64**
(1541), **D71** (1571), **D81** (1581) and **D80/D82** (CBM 8050/8250) disk
images, plain or in an X64 file — reading, writing, and validation.

Written from the publicly documented 1541 disk format. 
It is intended as the format-engine core you can build a
native Linux GUI (wxWidgets/Qt/egui) around.

## Why it exists / what's different

A static audit of a Windows D64 utility found its track/sector→offset math had
no bounds clamp and its directory walk had no cycle detection, so a crafted
image could drive reads out of range or loop forever. This crate does the same
job with those failure modes designed out:

- **Total, checked addressing** (`geometry::ts_to_offset`): every track/sector
  is validated against the real speed-zone geometry before it becomes an offset.
- **Start-and-length block checks** (`Disk::block`): a read is rejected unless
  the whole 256-byte block fits the data area, not just its first byte.
- **Hardened directory walk** (`Disk::directory`): the chain is followed with a
  visited-set (rejects cycles) and a hard cap (rejects over-long chains), and
  every link is bounds-checked.
- `#![forbid(unsafe_code)]`, overflow checks on in release, zero dependencies.

Using it from Rust: [docs/CRATE.md](docs/CRATE.md) has an overview, and
`examples/` has three small programs.

## Supported

- 35- and 40-track images, with or without the trailing per-block error map
  (174848 / 175531 / 196608 / 197376 bytes).
- Disk header (name, id, DOS type), blocks-free (standard 35-track BAM),
  directory walk with file type, flags (splat/locked), first block, size.
- **File extraction** (`Disk::read_file` / `read_entry`, `find_entry`): walks a
  file's track/sector data chain, handling the final block's byte count, with
  the same cycle and bounds guards as the directory walk.
- **Block chain** (`Disk::file_block_chain`): the ordered blocks a file
  occupies — the basis of extraction and validation.
- **BAM** (`Disk::bam` → `Bam`): per-track free counts and the allocation
  bitmap, with a bounds-checked `is_allocated(track, sector)`.
- **40-track BAM** (`DosFormat`): the tracks 36–40 extension for DolphinDOS
  (`$AC`) and SpeedDOS (`$C0`). The format is detected at load by a
  self-consistency heuristic (`Disk::dos`) and can be forced with
  `Disk::set_dos`. **Caveat:** the extended offsets are from the documented
  formats and are *not* verified against hardware-written images; when
  detection declines to guess, the extended tracks are simply not counted.
- **Validation** (`Disk::validate` → `ValidationReport`): cross-checks every
  file's chain against the BAM, reporting cross-linked blocks and blocks used
  but marked free.
- **Repair** (`Disk::repair_plan` → `RepairPlan`, `Disk::repair`): lists what can
  be fixed and applies the chosen fixes, all or nothing. It rebuilds the BAM
  (checked against `c1541 -validate`), ends broken chains, separates
  cross-linked files and mends a broken directory. Fixes that might lose data
  start switched off.
- **BASIC tokenizer** (`tokenize`): turns a program's text into a PRG, for BASIC
  V2, 3.5, 4.0, 7.0 and Simons' BASIC. It matches VICE's `petcat` byte for
  byte on full keywords, and the C64 and C128 ROMs (run in VICE) on abbreviations.
- **Relative files** (`Disk::side_sector_chain`, `rel_data_blocks`,
  `read_rel` → `RelFile`): follows a REL file's side-sector chain, gathers the
  data-block pointers it indexes (past the super side sector a 1581, 8250 or
  CMD disk puts first), and splits the data into fixed-length records — same
  cycle/bounds guards as the other walks. `write_rel` writes one, side
  sectors and all, and `copy_file_from` copies one to another disk that way;
  `c1541` reads the copies record for record as it reads its own
  (`tests/c1541_rel.rs`).

- **Writing** (`Disk::format`, `write_file`, `scratch`, `rename`, `as_bytes`):
  format a blank disk, allocate blocks through the BAM where the drive itself
  would put them (its interleave, from the directory outwards; `c1541` puts
  every block in the same place), write a file's data
  chain and directory entry (extending onto a second directory sector when
  needed), delete a file (freeing its blocks and side sectors and reusing the
  slot), and rename in place. What it writes and edits is read back
  byte-for-byte by `c1541` (see Testing).

- **1581 / D81** (`Disk::format_d81`, and `load` auto-detects by size): the
  80-track geometry, two-sector BAM on track 40, and 1581 header. Reading,
  writing, scratch/rename and validation all work the same as for the 1541;
  what it reads and writes is confirmed byte-for-byte against `c1541` in both
  directions (see Testing).

- **1571 / D71** (`Disk::format_d71`, `load` auto-detects by size): the
  70-track double-sided geometry (side 1 mirrors side 0's speed zones) with the
  split BAM — free counts at `$DD` in 18/0, bitmaps in 53/0. Reading, writing
  (including files that span both sides), scratch/rename and validation all
  work, confirmed byte-for-byte against `c1541` in both directions.

- **8050 / D80 and 8250 / D82** (`Disk::format_d80`, `format_d82`, `load`
  auto-detects by size): the PET and CBM-II drives' 77-track (154 on the
  double-sided 8250) geometry in four speed zones, the header at 39/0 and
  the BAM in 38/0 and 38/3 (and 38/6, 38/9). A blank disk is byte for byte
  what `c1541` formats; files go both ways, and `c1541 -validate` leaves
  the BAM Sector64 writes unchanged.

- **X64** (`load`; `Disk::is_x64`, `image_bytes`): an old VICE disk file, a
  64-byte header and then a disk image of any of the sizes above. It's read
  past the header and saved with it; `image_bytes` is the disk alone (what
  VICE, which no longer reads X64 files, is given).

- **Archive creation** (`write_t64`, `write_lnx`, `write_lbr`, `write_p00`,
  `s64pack`): builds **T64**, **LNX**, **LBR** and **P00** archives from a set
  of files. Each writer round-trips through its own parser, and the T64/LNX
  output is read back byte-for-byte by `c1541`'s independent `tape`/`unlynx`
  (see Testing). `s64pack out.t64 a.prg b.prg …` creates one from the shell.

- **Archive import** (`parse_t64`, `parse_lnx`, `parse_lbr` → `ImportFile`,
  `s64write import`): reads **T64** tape archives, **LNX** (Lynx) archives, and
  **LBR** libraries and reconstructs each file. T64/LNX are confirmed
  byte-for-byte against `c1541`'s independent readers (`tape` and `unlynx`), and
  `parse_lnx` was validated against a real-world `.lnx`. **LBR** (the C64
  library format — a CR-delimited `DWB` text directory plus concatenated,
  uncompressed member data; not the CP/M `.lbr`) was validated against a real
  7-member library: its directory parses exactly, and every member round-trips
  byte-for-byte when written to a disk and read back by `c1541`.

- **Zip-Code** (`parse_zipcode` / `write_zipcode`, `s64write unzip`): decodes
  and encodes the four-file `1!`…`4!` disk-compression format (raw / fill / RLE
  per sector). A D64 round-trips through it, and `c1541 unzip` reproduces the
  source from our encoding — so our bytes are real Zip-Code.

- **G64** (`g64::to_d64`, and `Disk::load` auto-detects the `GCR-1541`
  signature): the GCR *bitstream*-level 1541 format. Where a D64 stores decoded
  sectors, a G64 stores each track's raw recorded bitstream (sync marks and
  all), which is how it represents copy protection. The reader walks the track
  table, scans each track's bitstream for syncs, GCR-decodes every sector (5
  recorded bits → 4 data bits) and verifies the header and data checksums,
  assembling a standard 35-track D64 that the ordinary machinery then reads.
  Undecodable/protected sectors are left zero rather than erroring, and the
  reason goes in a D64 error table (`to_d64_with_errors`; error 20, 21, 22,
  23 or 27) that `Disk::load` keeps when there's an error. A sector a track
  holds twice reads as its first copy. Confirmed byte-for-byte against
  `c1541` reading the G64 directly (every file on a real Epyx disk), and
  block by block, readable or not, against `c1541 -bread`
  (`tests/c1541_g64.rs`). `s64ls`/`s64extract`/`s64val` therefore work on a
  `.g64` directly.

  `g64::from_disk` writes one from a 1541 disk, 40 tracks included, with the
  error table's bad sectors bad in the same way. `nibconv` reads back the
  same D64 and errors, `c1541` the same files, and the 1541's own ROM (in
  VICE) gives the same error numbers (`tests/g64_write.rs`).

- **NIB, NBZ** (`nib::to_d64_with_extras`, and `Disk::load` auto-detects them):
  the raw bytes nibtools' `nibread` got from each track, a little more than
  one turn of it, and the same packed with a small LZ77 scheme. Each track is
  cut to one turn, from a header to the same header come round again, then
  decoded as a G64's is. Checked against `nibconv` (`tests/nibconv_nib.rs`):
  the NIB and NBZ it makes of a D64, of one with read errors, and of a real
  protected Epyx disk all read as the original does.

- **Disk health** (`Disk::health` → `HealthReport`, `s64val --health`, GUI
  Tools > Disk Health): read errors from the error table (`Disk::error_table`)
  with the file each bad block is in, data on tracks 36-40 (36-42 on a G64,
  with sectors a G64 track holds twice and its half tracks:
  `Disk::g64_extras`), lost blocks,
  interleave, the DOS type and directory block counts, and the signs of copy
  protection among them.

- **The directory as a C64 lists it** (`dirlisting::c64_listing`,
  `to_petscii`; `s64ls --petscii`; GUI File > Export Directory as a PNG in
  the C64 font, PETSCII or text): byte for byte what a C64 in VICE gets
  from `LOAD"$",8`.

- **Making a disk from host files** (`build::parse_manifest`,
  `folder_manifest`, `build`, `host_file`; `s64write build`; GUI File > New >
  Disk from Folder and folder drops): a folder's files in name order, or a
  manifest that names, types, orders and locks them, with separators and a
  boot menu, for build pipelines. `c1541` lists and reads the built disks,
  and its validate changes nothing.

- **Re-laying a disk** (`Disk::relaid`, `s64val --relay`, GUI Tools > Re-lay
  Disk): every file written again in directory order, laid out as the drive
  lays out a new file, so scattered files end up together and ones another
  tool wrote block after block get the drive's interleave. (On a stock
  1541 that hardly changes load times, which the KERNAL's slow transfer
  sets; it matters to fast loaders.) Only files and the directory move; the
  header, blocks no file has, tracks 36-40, the error table and files hidden
  on the directory track stay put. A CMD native disk is re-laid with its
  subdirectories, each made again with its files in it. A
  re-laid disk is the disk `c1541` makes writing the same files afresh
  (D64, D71, D81, D80, D82 and D2M).

- **ARC archive** (`parse_arc` → `ArcEntry`, `s64arc`): walks a Commodore
  **ARC** archive (ARC230 and compatibles — the C64 format, unrelated to MS-DOS
  ARC) into its entries, validating every header field and the 254-byte block
  arithmetic, rejecting cycles/overflow, and stopping at the trailing padding.
  Each entry exposes its version, compression method, 16-bit checksum, original
  size, file type and name. **Listing** is validated against real archives'
  known contents, and **every method 0–5 now extracts** byte-for-byte:
  **store** (0); **pack** (1, the `0xFE` run-length stream); **squeeze** (2) and
  **squash** (4), a static Huffman stored as a 256-entry table of 5-bit lengths
  plus codes, read least-significant bit first, with squash adding the run-length
  layer; and **crunch** (3 and 5, the most common), the C64 ARC LZW variant
  (big-endian, bit-reversed within bytes, 9–12-bit with early-change growth and
  `first_free = 258`) over the run-length stream. The LZW and Huffman grammars
  were recovered by reverse-engineering the ARC 2.50 decoder and are verified
  byte-for-byte against real archives' original files. Only an unknown method
  byte returns `Error::UnsupportedArcMethod`.

- **CMD partitions** (`sector64::partition`): a D1M, D2M or D4M floppy or a DHD
  hard-drive image holds a partition table; `partition::table` reads it,
  `Disk::load_partition` opens any 1541, 1571, 1581 or native partition in place
  (edits go back into the image), and `Disk::load` opens the first. Both
  partitions of a real two-partition D2M match `c1541`. No DHD, D1M or D4M file
  was to hand, so those are tested with images built from the published layout.
- **CMD D2M** (`Disk::load` auto-detects by size): the CMD FD-2000 native image.
  A D2M holds one partition — either **CMD-native (DNP)** geometry (256 sectors
  per track, `block = (track−1)×256 + sector`, header at 1/1, directory at 1/34)
  or a **1581** partition — and `load` probes the two header positions to pick
  the right one, then reads it with the ordinary directory/extraction machinery
  (a new `Geometry::CmdNative`). Confirmed against `c1541` on two real disks
  (a DNP and a 1581-partition D2M): every regular file extracts byte-for-byte.
  The DNP **BAM** is decoded too (a 32-byte-per-track bitmap at track 1 sectors
  2–33, sector 0 in bit 7, with the track count read from the BAM header), so
  `blocks_free` and `validate` work: `blocks_free` matches c1541 (5610 on the
  sample) and the sample validates clean.
  **Writing a DNP works too** — `write_file`/`scratch`/`rename` update the
  bitmap (no free-count byte exists), confirmed both ways with `c1541`: it
  reads back a file this crate added to a real D2M (and every file already
  there is unchanged), and a file it adds validates clean here.
  **Subdirectories** (`Disk::tree`, `subdirectory`, `find_path`): a `DIR`
  entry's start block is the subdirectory's header, laid out like the one at
  1/1, which names its first directory block. `s64ls` lists each
  subdirectory's files after it as `DIR/NAME`, `s64extract` takes such a
  path, and the block map, validate and repair see every file, so repair
  frees lost blocks on such disks too. A subdirectory with files in it can't
  be scratched, as CMD DOS's `RD` won't remove one. `enter_subdirectory`
  makes one the current directory, as CMD DOS's `CD` does, so adding,
  renaming and scratching act there; `make_subdirectory` is `MD`.
  `copy_subdirectory_from` copies one whole onto another CMD disk, or its
  files named by their paths (or names) onto any other disk, and
  `convert_disk` brings them along that way.

- **CRT** (`crt::parse_crt` → `Crt`, `crt::describe`): cartridge images as
  emulators keep them. The header (machine, version, hardware type with its
  name for the ninety-odd types VICE's `cartconv` knows, EXROM/GAME and the
  C64 mapping they give, revision, name) and every CHIP packet (type, bank,
  load address, bytes), big-endian, bounds-checked, damage noted. A `.crt`
  lists as the cartridge (the GUI's CRT preview describes it) then one row
  per chip, which extracts as that bank. Checked against `cartconv`
  (tests/cartconv_crt.rs): eighteen cartridge types built by it read the same
  as `cartconv -f` reads them, and the chips' bytes are the binary it turns
  each back into.

- **TAP** (`parse_tap` → `TapImage`, `tapdecode::tape_files`, `s64tap`): the raw
  datasette pulse stream, version 0/1/2, and the files on it in the C64's own
  (KERNAL) tape format: pulses classified short/medium/long against each
  block's leader, bytes from their bit pairs and check bit, blocks from their
  countdown and checksum, each read from whichever of its two copies is good,
  and header plus data paired into PRGs. Checked on a real tape (Azimuth 3000):
  the checksums pass, and VICE loading the tape gives the same bytes. Most
  commercial tapes load the rest with a turbo loader of their own, which is
  reported, not guessed at.

- **GEOS CVT** (`parse_cvt` → `CvtInfo`, `s64cvt`): the ConVerT container that
  linearises a GEOS file (its INFO block plus a sequential or **VLIR** payload)
  for transport. `parse_cvt` reads the 254-byte signature block (GEOS name, CBM
  and GEOS file types, structure, `"… formatted GEOS file"` signature), the
  INFO block, the record index, and the data **split into records**
  (`record_data`): VLIR records are whole 254-byte sectors strung together, each
  record's content `(sectors-1)*254 + (last_size-1)` bytes per the index, with
  the final record clamped to the data present. `s64cvt file.cvt outdir` writes
  the INFO block and each record. Validated against real samples
  (DESKTOPV1.32.CVT, GEOSSYM.CVT): the header parses exactly, the 254-byte blocks
  tile the file, and each record's length matches its index entry. (No local
  GEOS tool exists to check the bytes, so the split follows the documented
  record geometry rather than an oracle.)
- **GEOS VLIR files on a disk** (`Disk::is_vlir`, `Disk::read_whole`,
  `vlir::is_cvt`): a VLIR file's entry points at a record index, not data,
  so read as a plain file it's 254 bytes. `read_whole` reads every record and
  gives the file as a CVT, laid out exactly as VICE's `c1541 geosread`
  writes one (tests/c1541_geos.rs; the samples' records come back
  identical). It's detected from the entry itself, so it works whatever the
  disk header says (CMD disks too). The listing, the GUI (which names the
  extracted file `.cvt`), `s64ls`, `s64extract`, `s64find` and `s64cmp`
  use it. One difference from c1541: a VLIR file whose first records are
  missing (fonts number their records by point size) comes out whole here;
  `c1541 geosread` writes it with no data.

- **ZIP** (`zip::parse_zip`, `inflate::inflate`): stored and deflated
  members, each checked against its CRC-32, with a DEFLATE decoder written
  from RFC 1951 (the core takes no dependencies). A ZIP holding one disk
  image or archive opens as that file. Checked against Python's
  `zlib`/`zipfile` at every strategy and level, and against Info-ZIP's `zip`.

- **SID music** (`sid::parse_sid`): the PSID/RSID header of a High Voltage
  SID Collection tune, versions 1 to 4 — title, author and release (Latin-1),
  songs and start song, load/init/play addresses (the load address from the
  data when the header's is 0), per-song speed, clock, SID models and any
  second or third SID. Written from the published format and checked with
  headers built field by field; no `.sid` files are committed.

- **PC64 single-file** (`parse_p00`, `s64write import`): the `.P00`/`.S00`/
  `.U00`/`.R00`/`.D00` container — a 26-byte `C64File` header (16-byte CBM name,
  reserved and REL-record bytes) in front of the raw file. The CBM type comes
  from the extension letter, which `s64write import` applies. Validated against
  a real `.p00`: the name and payload parse exactly, and the payload round-trips
  byte-for-byte when written to a disk and read back by `c1541`.

- **Self-extracting archives** (`parse_sda`, `parse_lha` → `LhaEntry`, `s64arc`,
  `s64lha`): two self-extractor families that bundle an archive behind a C64
  loader. A **`.SDA`** (self-dissolving) is an ARC archive behind a BASIC
  dissolver — `parse_sda` finds the embedded archive at `(line − 6) × 254` and
  reads it with [`parse_arc`]. A **`.SFX`** is an **LHA** archive behind a
  loader — `parse_lha` locates the first level-0 header past the stub by its
  checksum, walks the entries (name, CBM type, method, sizes, CRC) and ends at
  the terminator or trailing padding. Both **list** real samples correctly
  (SURVIVOR.SDA, and RAS-1.SFX's 20 members / SWB.SFX). **LHA `-lh0-` (stored)
  and `-lh1-` (LZHUF) members fully extract** — the lh1 decoder (`src/lzhuf.rs`)
  is a clean-room port of the public `lzhuf.c`, and every member of both real
  `.sfx` archives decodes to the exact length *and* matching CRC-16 (the
  archive's own integrity check). **`.sda` members fully extract** (via the ARC
  decoders above). Other LHA methods still return their `Unsupported…Method`
  error.

- **Wraptor 3** (`parse_wr3` → `Wr3Entry`, `decompress_wr3` → `Wr3File`,
  `s64wr3`): the `.wr3` archive. Each entry is introduced by the marker
  `FF "BL" FF`, its NUL-terminated name, a one-byte file-type field, and its
  compressed bitstream; `parse_wr3` recovers the entries by scanning for markers
  and validating the name after each (the marker does not appear inside the
  compressed streams). **Decompression is implemented**: a custom LZ bitstream
  (MSB-first, 4 KiB sliding window, growing index width) recovered by reverse-
  engineering the original 6502 `Wraptor-3.0` decoder. Members share one window,
  so `decompress_wr3` decodes the whole archive together; each decoded stream
  carries a nine-byte per-file header before its content. Validated byte-for-byte
  against all seventeen supplied plaintext members of Loadstar #128 (all 43
  decode). `s64wr3 extract <archive> [out-dir]` writes the files out.

Not yet: GEOS/graphics formats. Those are the next layers.

## GUI

A native front-end (`gui/`, a separate workspace member so the engine stays
dependency-free) built on [`egui`](https://github.com/emilk/egui). It opens a
disk image or any supported archive, lists the contents, and extracts files,
with disk and archive editing on top.

```sh
cargo run -p sector64-gui                 # open the window
cargo run -p sector64-gui -- disk.d64     # open a file on launch
```

Open a `.d64/.d71/.d81/.d80/.d82/.x64/.g64/.nib/.nbz/.d2m` disk, an `.arc/.sda/.lha/.lzh/.sfx/.lbr/
.t64/.lnx/.p00/.wr3` archive, a `.sid` tune or a `.zip` holding any of them, click a file, and **Extract selected** (or
**Extract all**) to the chosen output directory. The side pane **previews** the
selected file as a hex dump, PETSCII text, or a BASIC program listed as
`LIST` shows it, in BASIC V2, 3.5 (C16, Plus/4), 4.0 (PET), 7.0 (C128) or Simons' BASIC (detected
automatically, or picked by hand), as 6502 machine code (disassembled, with labels and the KERNAL's names, from the
address a BASIC `SYS` line jumps to), as a Koala Painter, Art Studio, Advanced
Art Studio, Doodle!, Drazpaint, Amica Paint, FLI or AFLI picture (View > **Picture Gallery** shows every picture
on a disk or in an archive as thumbnails), as sprites and characters (hires or
multicolour, lined up with the memory a PRG loads to), or as a SID tune's
details (title, author, songs, load/init/play addresses, clock and SID chip); for an open disk, **Validate
/ Repair** cross-checks every file chain against the BAM and offers fixes to
tick. The **disk map** draws
every block of any disk image as a track-by-sector grid, coloured by the file
(or DOS structure) that owns it, with free, orphaned and conflicting blocks
marked; hover a block to see its file, click to select it, double-click to open
it in the **Sector Editor**, which shows any track and sector in hex, follows
block links through a file's chain, and writes typed changes back as one undoable
edit. **Find in Files** searches every listed file for text (matched in any C64
case) or hex bytes (with `??` wildcards) and jumps to each match in the hex
preview or the Sector Editor. **Dual Panes** splits the window into two panes,
each with its own disk or archive, and F5 copies the selected files from one to
the other: from any disk or archive onto a D64/D71/D81/D80/D82/D2M or a new archive. **Compare
Panes** lists which files match byte for byte, which differ (and where),
and which are on only one side, and can copy the missing ones across. The **BASIC editor** writes a program, or
lists one from a disk to change, and puts it on the disk as a PRG. **Run in VICE** starts the open disk, or the selected program, in the
VICE emulator (on a copy, unsaved edits included), and plays a selected SID tune in
VICE's `vsid` player. **Send to Ultimate** runs the selected program, or mounts the open disk, on a 1541 Ultimate, Ultimate 64 or C64 Ultimate over your network. **Real Drive** writes the open disk to a real 1541, 1571 or 1581, reads
a floppy into an image and opens it, and sends drive commands, by running
[OpenCBM](https://github.com/OpenCBM/OpenCBM)'s tools (and nibtools for G64s) through a ZoomFloppy or XUM1541
(installed separately). Members that need a
not-yet-implemented decoder are listed with the reason instead of bytes.

For the writable formats (`.d64/.d71/.d81/.d80/.d82/.x64` and CMD-native `.d2m`) it is also an
**editor**: create a blank image (File > New > Disk Image…, Ctrl+N), add host
files (File > Add Files…, several at once, or drag-and-drop; `.prg`/`.seq`/`.usr`
and PC64 `.P00` files keep their type), rename, delete, reorder the directory
(Alt+Up/Down), undelete scratched files, add a boot menu (a BASIC program
that loads the program you pick), add separator lines, type PETSCII graphics into names (a
character picker, for directory art), lock files, change the disk's name and ID,
and Save / Save As. G64 and
archives are read-only. A CMD image with several partitions (D1M, D2M, D4M, DHD) shows a
Partition box to switch between them.
Double-click a file to extract it; the Open dialog filters to known types.
Drag a disk or archive onto the window to open it (when nothing editable is
open). On Linux, drag-and-drop needs X11: on a Wayland desktop, start the GUI
with `SECTOR64_X11=1 sector64-gui` to run it through XWayland, because the
windowing library doesn't support drag-and-drop on Wayland yet.
**New archive** starts an empty staging list — add host files, then **Save
archive as…** a `.t64/.lnx/.lbr/.p00`.

## Install

**Prebuilt downloads** are on the
[Releases page](https://github.com/gsargent70/Sector64/releases):

- `sector64-<ver>-x86_64-linux.tar.gz`: the GUI, all CLI tools, a launcher
  and icon, and the docs (see `INSTALL.txt` inside). Needs glibc 2.35 or
  newer (Ubuntu 22.04 and later), as the AppImage does.
- `sector64-<ver>-x86_64.AppImage`: the same in one file. Make it executable
  and run it. The CLI tools are inside: `./sector64-<ver>-x86_64.AppImage
  s64ls disk.d64`.
- `sector64-<ver>-x86_64.flatpak`: for `flatpak install --user <file>`, which
  also gets the runtime it needs from Flathub (Sector64 itself isn't listed
  there). It's allowed to read and write your files, and to start programs
  outside its sandbox, because it runs your own VICE, OpenCBM and nibtools:
  so the sandbox doesn't protect you from it, or from a fault in it. CLI
  tools: `flatpak run --command=s64ls io.github.gsargent70.Sector64 disk.d64`.
- `sector64-<ver>-x86_64-windows.zip`: a portable Windows 10/11 build.
  Unzip it anywhere and run `Sector64.exe`; the `s64*.exe` tools are
  alongside it. Run `register-file-types.cmd` once to open disk images by
  double-clicking them (for your user only; `unregister-file-types.cmd`
  undoes it).
- `sector64-<ver>-universal-macos.zip` (**experimental**): `Sector64.app` and
  the CLI tools for macOS 11 or newer, Apple Silicon and Intel. The Intel
  version has been tried by hand on macOS 14 (Sonoma); the Apple Silicon one
  has only been built, tested and started on GitHub's build machines. It isn't
  signed, so macOS blocks it until you allow it; `README-MACOS.txt` inside
  says how.

**Checking a download.** From v1.0.21 on, every package and `SHA256SUMS`
has a [minisign](https://jedisct1.github.io/minisign/) signature beside it
(`<file>.minisig`). With minisign installed, and the public key below saved
as `minisign.pub` (it's also `packaging/minisign.pub` in this repo):

```sh
minisign -V -p minisign.pub -m sector64-<ver>-x86_64-linux.tar.gz
```

It should say `Signature and comment signature verified`, with the trusted
comment `sector64 v<ver> <file name>`. The public key:

```
untrusted comment: minisign public key 10CF3B91A5B2F44F
RWRP9LKlkTvPELIaFR2dFZSZ5RJdHqhiejMEk/PV2UcGHRisqzdj9Y9J
```

The GUI's update checker (Help > Check for Updates…) does the same
check before it installs a new version: it has this key built in, and
refuses a package whose signature or comment doesn't match. It's off
until you turn it on (it asks on the first run), and it only asks GitHub
(or itch.io) for the newest version number.

This only proves a download is the one the release published. It isn't
Apple or Microsoft code signing, so macOS and Windows still warn about an
unknown developer the first time.

They're built by the `release` GitHub Actions workflow when a `v*` tag is
pushed. To build them yourself, run `sh packaging/build-linux.sh` (then
`build-appimage.sh` or `build-flatpak.sh`),
`sh packaging/build-windows.sh` to cross-compile from Linux with MinGW-w64, or
`sh packaging/build-macos.sh` on a Mac.

**From source**, a no-root installer builds from source and installs everything for the current
user under `~/.local` (XDG-aware; honours `PREFIX` and `XDG_DATA_HOME`):

```sh
sh packaging/install.sh      # the GUI + all s64* CLI tools, a launcher, icon, and docs
sh packaging/uninstall.sh    # remove it again (settings and your images are left alone)
```

It installs `sector64-gui` (also in your app launcher as **Sector64**) and the
command-line tools to `~/.local/bin`, a desktop entry and app icon, and the
manuals to `~/.local/share/doc/sector64`, with a man page for each command-line
tool (`man s64ls`) and their bash, zsh and fish completions. It also registers the Commodore file
types (`.d64`, `.d71`, `.d81`, `.d80`, `.d82`, `.g64`, `.nib`, `.nbz`, `.x64`, `.d2m`, `.t64`,
`.tap`, `.crt`, `.p00`, `.sid`) so double-clicking one opens Sector64, except a
type already set to open in another program. Requires `cargo` (install Rust from
<https://rustup.rs>).

## Build and run

```sh
cargo test                           # unit tests, incl. malformed-image rejections
cargo run --bin s64ls -- disk.d64    # directory listing (or any archive)
cargo run --bin s64extract -- disk.d64 GAME > game.prg   # extract one file
cargo run --bin s64val -- disk.d64                       # validate vs. the BAM
cargo run --bin s64extract -- --list disk.d64 MENU       # list a BASIC program
cargo run --bin s64extract -- --text disk.d64 README     # a SEQ as readable text
cargo run --bin s64val -- --map disk.d64                 # draw the block map
cargo run --bin s64val -- --repair disk.d64              # fix what's safe to fix
cargo run --bin s64basic -- menu.txt menu.prg            # BASIC text to a PRG
cargo run --bin s64cmp -- a.d64 b.d64                    # compare two disks
cargo run --bin s64conv -- disk.d64 disk.d81             # convert to another format
cargo run --bin s64find -- "high score" *.d64            # search inside the files
cargo run --bin s64cat -- update c64.cat ~/c64          # catalog a whole collection
cargo run --bin s64ls -- --json disk.d64                # the listing as JSON
cargo run --bin s64val -- -r ~/c64                      # check a whole collection
cargo run --bin s64conv -- -d out --to d81 games/        # convert a folder of disks
cargo run --bin s64write -- build game.d64 disk.txt     # a disk from a manifest
cargo run --bin s64write -- format disk.d64 "my disk" 01 # create a blank image
cargo run --bin s64write -- add disk.d64 hello hello.prg # write a host file in
cargo run --bin s64write -- move disk.d64 hello 1        # first in the directory
cargo run --bin s64write -- separator disk.d64 hello     # a ---- line after it
cargo run --bin s64write -- lock disk.d64 hello          # lock (shown <)
cargo run --bin s64write -- name disk.d64 "games" g1     # disk name and ID
cargo run --bin s64write -- unlock disk.d64 hello        # unlock it again
cargo run --bin s64write -- rename disk.d64 hello hi     # rename
cargo run --bin s64write -- delete disk.d64 hi           # scratch
```

Example listing:

```
0 "MY DISK         " ID 2A
10   "GAME"             prg
664 blocks free.
```

## Testing

What can only be checked by hand (real drives, GEOS, other systems, look and
feel) is listed in [docs/HAND-TESTING.md](docs/HAND-TESTING.md).

Three tiers, the latter two validating against implementations this crate does
not share code with:

1. **Unit tests** (`src/*.rs`): synthetic images and the malformed-input
   rejections. Always run.
2. **`c1541` read differential** (`tests/c1541_diff.rs`): builds a disk with
   VICE's `c1541`, then checks directory, blocks-free, and per-file extraction
   byte-for-byte against `c1541`'s own output.
   **`c1541` write round-trip** (`tests/c1541_write.rs`): formats and writes
   files with this crate, then confirms `c1541` reads them all back
   byte-for-byte and agrees on the file count and free blocks. Both run when
   `c1541` is on `PATH`, skip cleanly otherwise.
   The `t64`/`lnx`/`zipcode` importers have their own `c1541` differentials too.
3. **Robustness fuzzing** (`tests/fuzz_robustness.rs`): a dependency-free,
   deterministic fuzzer that throws random and corrupted input at every parser
   and asserts none panic — including buffers at the exact image sizes and valid
   disks with bytes flipped. For coverage-guided libFuzzer fuzzing, see
   [`fuzz/`](fuzz/) (needs nightly).
4. **Emulator-minted REL** (`tests/rel_fixture.rs`): reads `fixtures/rel.d64`, a
   relative file created by the emulated 1541 DOS (VICE `x64sc` running
   `fixtures/makerel.bas`), and checks the side-sector path returns the exact
   records written. (`c1541` reads a REL file only record by record through
   its DOS, which `tests/c1541_rel.rs` uses to check REL copies.) The fixture is committed; regenerate it by
   autostarting `makerel.bas` from a formatted disk under `x64sc`.

Still synthetic-only: the **40-track DolphinDOS/SpeedDOS** BAM (neither `c1541`
nor a stock emulated 1541 produces one), so those offsets remain unverified
against a real disk.

## Layout

| file | contents |
|------|----------|
| `src/geometry.rs`  | speed zones, bounds-checked track/sector → block/offset |
| `src/disk.rs`      | image loading, block accessor, header, BAM, directory walk |
| `src/directory.rs` | 32-byte slot layout and entry parsing |
| `src/bam.rs`       | Block Availability Map: free counts + allocation bitmap |
| `src/container.rs` | T64 / LNX / LBR / Zip-Code importers |
| `src/g64.rs`       | G64 GCR bitstream decode → D64, and D64 → G64 |
| `src/nib.rs`       | NIB and NBZ (nibtools raw tracks) decode → D64 |
| `src/cvt.rs`       | GEOS ConVerT (CVT) container describe |
| `src/dat.rs`       | identify a file by its checksums in a DAT (TOSEC-style) |
| `src/cartridge.rs` | a program as an autostarting 8K or 16K cartridge (CRT) |
| `src/device.rs` | a collection copied for SD2IEC, Pi1541 and Kung Fu Flash |
| `src/anyfile.rs` | opening a path as whatever it holds; finding files in folders |
| `src/catalog.rs` | a collection's catalog: what's in every image, search, duplicates |
| `src/crt.rs`       | CRT cartridge images: header and chip packets |
| `src/vlir.rs`      | GEOS VLIR files on a disk, read whole as a CVT |
| `src/bin/s64cvt.rs` | CLI: describe a GEOS CVT container |
| `src/tap.rs`       | TAP datasette pulse-stream decode |
| `src/tapdecode.rs` | the C64's own tape format: the files on a TAP |
| `src/tapwrite.rs`  | programs to a TAP, in that format |
| `src/bin/s64tap.rs` | CLI: summarise a TAP tape image and list its files |
| `src/wr3.rs`       | Wraptor-3 archive container walk + LZ decompressor |
| `src/bin/s64wr3.rs` | CLI: list / extract a Wraptor-3 archive |
| `src/petscii.rs`   | minimal PETSCII→UTF-8 for display |
| `src/error.rs`     | error type (every malformed input is a recoverable error) |
| `src/bin/s64ls.rs` | CLI directory listing |
| `src/bin/s64extract.rs` | CLI: extract one file to stdout, or list it as BASIC |
| `src/bin/s64val.rs` | CLI: validate the disk against its BAM, draw its block map, or repair it |
| `src/listing.rs`   | any disk or archive as one flat list of files |
| `src/tokenize.rs`  | BASIC text to a PRG (V2, 3.5, 4.0, 7.0, Simons'), the reverse of `basic.rs` |
| `src/bin/s64basic.rs` | CLI: turn a BASIC program's text into a PRG |
| `src/repair.rs`    | finding and fixing damage to a disk |
| `src/compare.rs`   | file-by-file comparison of two listings |
| `src/bin/s64cmp.rs` | CLI: compare two disks or archives |
| `src/convert.rs`   | one disk or archive written out as another format |
| `src/bin/s64conv.rs` | CLI: convert a disk or archive to another format |
| `src/search.rs`    | text (any C64 case) and hex-pattern search inside files |
| `src/bin/s64cat.rs` | CLI: a collection's catalog, search and duplicates |
| `src/bin/s64find.rs` | CLI: search disks and archives for text or bytes |
| `src/diredit.rs`   | directory editing: reorder, separators, lock, disk name and ID |
| `src/bin/s64write.rs` | CLI: format, add, delete, rename, and edit the directory |
| `src/bin/s64pack.rs` | CLI: create a T64/LNX/LBR/P00 archive |
| `src/arc.rs`       | Commodore ARC + SDA walk, stored + crunch (LZW+RLE) decode |
| `src/lha.rs`       | LHA / SFX archive walk + lh0/lh1 decode |
| `src/lzhuf.rs`     | LZHUF (LHA `-lh1-`) decompressor + CRC-16 |
| `src/bin/s64arc.rs` | CLI: list / extract an ARC or SDA archive |
| `src/bin/s64lha.rs` | CLI: list / extract an LHA or SFX archive |

## License

Dual-licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE),
at your option.

The GUI's built-in C64 font (`gui/assets/sector64-c64.ttf`) is made by
`tools/c64-font/make_font.py` from [Unscii](http://viznut.fi/unscii/) by
Viznut, who put it in the public domain. When the
[C64 Pro Mono](https://style64.org/c64-truetype) font is installed, the GUI
uses it instead; it isn't included.
