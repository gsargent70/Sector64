# Sector64 command-line tools

Sector64 ships a set of small, single-purpose command-line programs that
cover the same formats as the GUI from a shell. Each does one job, reads
its input from a file path, and writes results to standard output so they
compose with normal shell redirection and pipes.

This is the reference for those tools. For the graphical browser, see
[`gui/MANUAL.md`](gui/MANUAL.md).

## Building and running

The tools are binaries of the `sector64` crate. Build them all with:

```sh
cargo build --release
```

The executables are then under `target/release/` (`s64ls`,
`s64extract`, …). Run one directly from there, or `cargo run` it:

```sh
target/release/s64ls disk.d64
cargo run --release --bin s64ls -- disk.d64
```

The examples below use the bare command name as if the tools are on your
`PATH`.

`packaging/install.sh` (see the README) also installs a man page for each
tool (`man s64ls`) and completions for bash, zsh and fish; the Linux
download has them under `share/`. Both are made from this file, so they say
what it says.

## Conventions

- **Help**: every tool takes `-h` or `--help` as its first argument to
  print what it's for and its usage, and `-V` or `--version` to print its
  version.
- **Input** is always a file path given as an argument. Nothing reads
  from stdin.
- **Extracted bytes go to stdout**, raw and unmodified (for a PRG that
  includes the two-byte load address). Redirect to a file to save them.
- **Messages and errors go to stderr**, so they never mix into extracted
  data.
- **Exit status**: `0` on success, `2` for a usage error (wrong
  arguments), and `1` (non-zero) when the operation fails — a missing
  file, an unreadable image, a name that isn't present, or a validation
  failure. (`s64cmp` uses `1` for "they differ" and `2` for any failure.)
- **CBM names** are matched case-insensitively against the name as shown
  in the directory listing.
- **ZIP files**: `s64cmp`, `s64conv` and `s64find` take a `.zip` wherever
  they take a disk or archive. A ZIP holding one disk image or archive is
  that file; any other ZIP is a listing of its members.
- **JSON**: `s64ls`, `s64val`, `s64cmp` and `s64find` take `--json` to
  print their results as one JSON document (indented, UTF-8) instead of
  text, for scripts. The exit status is the same as without it. Keys are
  listed with each tool; a value that isn't known is `null`.
- **Many files at once**: `s64ls`, `s64val`, `s64find`, `s64conv -d` and
  `s64extract -d` take several inputs, and a folder stands for the disk
  images and archives in it (for `s64val`, the disk images only), in
  name order (`-r` takes in its folders too; names starting with a dot
  are left out). A name with `*` or `?` in
  it, as a Windows shell passes it on, stands for the files it matches.
  Each input's output follows a `==> path <==` line; with `--json` it's
  one array, each report with its `path`. The exit status is the worst
  any input gave.

```sh
s64ls --json games.d64 | jq -r '.files[] | select(.type == "prg") | .name'
s64val --json suspect.d64 | jq '.used_but_free | length'
s64val -r ~/c64                      # check every disk in a collection
s64conv -d d81s --to d81 old/*.d64   # convert many
```

---

## Disk images

### `s64ls` — list disks and archives

```
s64ls [--json | --petscii] [--partitions | --partition=N] [-r] <disk, archive, zip or folder>...
```

A CMD image (D1M, D2M, D4M, or a DHD hard drive) can hold several
partitions, each a disk in itself. `--partitions` lists them, and
`--partition=N` lists the files in partition N instead of the first:

```
$ s64ls --partitions work.d2m
D2M image, 2 partitions
  1  1581            3200 blocks  "GASS CPORT"
  2  1581            3200 blocks  "GASS RAW/REU"
$ s64ls --partition=2 work.d2m
```

With `--json`, `--partitions` gives `image` and `partitions` (each with
`number`, `type`, `name` and `blocks`). `s64extract`, `s64conv` and
`s64write` take `--partition=N` too.

With `--petscii`, a disk's directory is written to stdout as the bytes a
C64 prints after `LOAD"$",8` and `LIST`: each line as the drive sends it
(RVS ON before the header's name, the DOS's own padding), after its block
count and a space, ending in RETURN. It's a PETSCII file for a PETSCII
editor; a C64 in VICE lists exactly these bytes.

Prints the directory of a disk image in the classic Commodore layout
(the header line, each file with its block count and type, and the
blocks-free line). An archive (T64, LNX, LBR, P00, ARC/SDA, LHA/SFX,
Wraptor, SID, TAP, a CRT cartridge, or a ZIP) lists its name and kind, then each file's size in
bytes, name and type, with the packed size and method for a compressed
one and the reason for one that can't be read:

```
"milleborne" ARC/SDA archive
8503    "MILLE BORNE/RB"   prg  packed 6068 (lz)
16363   "MILLE MOD1"       prg  packed 9374 (huffman+rle)
2 files.
```

```sh
s64ls games.d64
```

On a CMD disk with subdirectories (type `dir`), each subdirectory's files
follow it, named by their path:

```
2    "TOOLS"            dir
4    "TOOLS/EDIT"       prg
```

With `--json`: `name`, `id`, `dos_type`, `blocks_free` (`null` where the
format keeps no count), and `files`, each with `index` (from 1, directory
order), `name`, `path` (`DIR/NAME` in a subdirectory, otherwise the name),
`depth` (0 in the top directory), `name_hex` (the 16 raw name bytes, so
PETSCII survives exactly), `type`, `blocks`, `closed`, `locked`, `track`
and `sector` (its first block), and `size` in bytes (`null` if it can't be
read). For an
archive: `name`, `format` (e.g. `"Lynx archive"`), and `files`, each with
`index`, `name`, `type` (empty where the format keeps none), `size`,
`packed` (`{size, method}` or `null`) and `error` (or `null`).

### `s64extract` — extract one file to stdout

```
s64extract [--list[=v2|3.5|4.0|7.0|simons] | --text | --asm[=64tass|acme]] [--partition=N] <image> <name>
s64extract [--partition=N] [-r] -d <outdir> <disk, archive or folder>...
```

`--partition=N` reads partition N of a CMD image (see `s64ls
--partitions`) instead of its first.

With `-d`, it writes every file of each disk or archive given (folders
expanded) to `<outdir>/<the input's name>/`, each named as the window's
Extract names it (unsafe characters made `_`, a GEOS VLIR file as
`NAME.cvt`; a name already taken gets ` (2)`), and says how many each
gave. Two inputs with the same name get a folder each, the second with
` (2)` (`games (2).d64`). Run again, it writes over what it wrote before.

With `--text`, a text file (a SEQ, say) is written as readable text
instead of raw bytes, converted from PETSCII the way `petcat -text` does
(lower and upper case, RETURN as a line break; codes with no text form as
`{$xx}`).

Writes the raw bytes of the named file to stdout. `<name>` is matched
case-insensitively against the displayed directory name; a file in a CMD
subdirectory is named by its path, `DIR/NAME`. A GEOS VLIR
file comes out whole, as a CVT (every record, its INFO block and its
directory entry, as VICE's `c1541 geosread` writes one), so save it as
`.cvt`. Redirect to save:

```sh
s64extract games.d64 "ZORK I" > zork.prg
```

With `--list`, a BASIC program is printed as text instead, the way
`LIST` shows it on a C64. Control codes inside quotes are shown by name
(`{CLR}`, `{RED}`, `{5 DOWN}`), as in printed listings. The dialect is
detected from where the program loads and the keywords it uses: BASIC 7.0
for programs saved on a C128, 3.5 for a C16's or Plus/4's, 4.0 for a PET's
or CBM-II's, Simons' BASIC when its keywords are used, otherwise BASIC V2
(C64, VIC-20, older PETs). Give it with `--list=v2`, `--list=3.5`,
`--list=4.0`, `--list=7.0` or `--list=simons` when the guess is wrong. stderr says
which dialect was used, and whether machine code follows the program. A
file that isn't a BASIC program is an error (exit 1).

```sh
s64extract --list games.d64 menu
```

With `--asm`, a program is written as assembler source for 64tass, or for
ACME with `--asm=acme`, that builds back to the same bytes. The code is
disassembled from where it starts (after a BASIC line's `SYS`, or from its
load address), with a label for each address it uses inside itself
(`L080F`, or `L080F+1` for a byte inside an instruction) and the usual
names for KERNAL routines and I/O registers (`CHROUT`, `EXTCOL`, `SIGVOL`).
The BASIC line before the code is written as bytes, and so is anything the
two assemblers might build differently, with the instruction as a comment:
undocumented opcodes, absolute operands below `$0100` (which an assembler
shortens to zero page), branches that wrap past `$FFFF`, and a last
instruction cut short. Text and data in the program come out as the
instructions their bytes happen to make, as they do in the window's DIS
view, so labels in data and addresses built from `#<` and `#>` aren't
found: the source builds back as it is, but moving code means checking
those by hand. A file that runs past `$FFFF` can't be source (exit 1).

```sh
$ s64extract --asm demo.d64 hello > hello.asm
s64extract: "HELLO" as 64tass source; build it with 64tass -o FILE.prg FILE.asm
$ cat hello.asm
; HELLO
; loads at $0801, 30 bytes, the code starts at $080D, where SYS goes
; build it with: 64tass -o program.prg source.asm

CHROUT          = $FFD2

                * = $0801
                .byte $0B,$08,$0A,$00,$9E,$32,$30,$36,$31,$00,$00,$00
                ldx #$00
L080F           lda L081B,X
                beq L081A
                jsr CHROUT
                inx
                bne L080F
L081A           rts
L081B           pha
                eor #$0D
                brk
$ 64tass -o back.prg hello.asm
```

### `s64val` — validate, repair, re-lay or identify a disk

```
s64val [--map | --json] [-r] <image or folder>...
s64val --health [--json] [-r] <image or folder>...
s64val --repair [--all] [--dry-run] [--json] [-o <out>] [-r] <image or folder>...
s64val --relay [--dry-run] [-o <out>] [-r] <image or folder>...
s64val --dat <dat file or folder> [--json] [-r] <file or folder>...
```

A folder stands for the disk images in it only: archives beside them
are left out, since there's no disk in them to check. Given several
images (or folders), it does the same to each in turn;
`--repair` and `--relay` then write each back in place, so `-o` takes one
image only.

Walks every file's block chain and compares it to the Block Availability
Map, reporting cross-linked blocks and blocks that are in use but marked
free. Exits non-zero if the disk is inconsistent or structurally broken,
so it is usable in scripts:

```sh
s64val suspect.d64 && echo "disk is clean"
```

With `--health`, it prints a health report instead, the GUI's Tools > Disk
Health: read errors from the image's error table (with the file each bad
block is in; a G64's sectors that don't decode count), data on tracks
36-40 (on a G64, anything on tracks 36-42), sectors a G64 track holds
twice and anything on its half tracks, lost blocks, each file's
interleave, the DOS type and block counts, then any signs of copy
protection. What it says of a G64 goes for a NIB or NBZ too. It exits
non-zero only when a check warns: blocks that can't be read, or a broken
structure.

```
$ s64val --health "9 to 5 Typing.g64"
"..." CE
[WARN] Read errors: 2 blocks the drive couldn't read
       track 1, sector 1: error 23, data checksum error (no file)
       track 13, sector 20: error 20, header not found (no file)
[ok  ] Tracks 36-40: 35 tracks, as a 1541 formats them
[note] Lost blocks: 2 blocks marked used that no file has (Validate / Repair can free them)
       track 13, sectors 3, 20
...
Signs of copy protection:
  - read errors on 2 blocks no file uses: a loader can check for an error put there on purpose
  - 2 blocks marked used that no file has: a boot loader or protection can hide data there
```

With `--map`, it prints a disk map instead: one line per track (long
tracks wrap every 64 sectors, marked `+64`, `+128`…), one character per
sector, then a legend.

```
       0         1         2
  trk  012345678901234567890
    1  AAAB.................
  ...
   18  ==.................

  .  free               =  DOS (header, BAM, directory)
  ?  allocated, unused   !  conflict (in use but free in the BAM, or shared)
  A  "ONE"              prg  3 blocks
  B  "TWO"              seq  1 block

683 blocks: 4 in files, 2 DOS, 677 free, 0 allocated but unused, 0 in conflict
```

Each file's blocks show its letter (`A`–`Z`, `a`–`z`, `0`–`9`, then `*`).
`?` blocks are allocated but no file uses them: lost blocks, or data a
copy-protected disk or boot loader keeps outside the directory. The map
follows broken chains as far as they go and lists the faults at the end.
It exits non-zero only when a block is in conflict or a chain is broken.
It works on every disk image, G64, NIB and D2M included.

With `--json` (not with `--map`): `clean`, `blocks_used`, `blocks_free`,
and `cross_linked` and `used_but_free` as lists of `{track, sector}`.

With `--repair`, it fixes the disk, as the window's Tools > Validate /
Repair does:
- It ends broken chains (a file's or the directory's) at their last
  readable block, and gives cross-linked files their own copies of the
  blocks they share.
- It mends REL files: side sectors that are damaged, lost or don't match
  the data are written again, a chain that breaks or runs into another
  file is linked up again from the side sectors' list, and with both
  broken the file ends at its last whole record.
- In a GEOS VLIR file it ends each broken record at its last readable
  block, or empties it, and leaves the other records alone.
- It removes entries that can't be read, and rebuilds the BAM: blocks in
  use get marked used, lost blocks are freed, and wrong free counts are
  corrected.

Only the safe fixes are applied unless you add `--all`. The others can
lose data, such as removing a file that was never closed, and are listed
as `skipped`. The image is written back to the same file, or to `-o
<out>`. `--dry-run` lists what it would do and writes nothing. A G64
or NIB can't be written back as it was read, so it needs `-o` (a `.d64`).
Freeing lost blocks counts as safe, but copy-protected disks can hide
data in blocks no file uses: on one of those, look at `--dry-run` (or
`--map`) first, or write to a copy with `-o`.

```
$ s64val --repair --dry-run damaged.d64
  would fix  Mark 1 block in use but listed as free
  would fix  Free 1 block that nothing uses
  skipped    "NOTES": remove from the directory (it was never closed)
Skipped fixes can lose data; add --all to apply them too.
Dry run: nothing written.
The disk still has problems.
$ s64val --repair --all -o fixed.d64 damaged.d64
```

It exits `0` when the disk ends up clean and `1` when problems are left
(or, on a dry run, when there's anything to fix). With `--json`: `fixes`
(each with `fix`, `safe` and `applied`), `notes`, `applied` (how many),
`written` (the file, or `null`) and `clean`.

With `--relay`, it writes every file again, in directory order, laid out
as the drive lays out a new file, as the window's Tools > Re-lay Disk
does. Files scattered by years of saving and scratching end up together
near the directory, and files another tool wrote one block after another
get the drive's own spacing, as the drive would have written them (a
stock 1541 loads them about as fast either way; fast loaders notice). Only the
files and the directory move: the header, blocks no file has (a loader
or copy protection may use them), tracks 36-40 and the error table stay
as they were, and so do files on the directory track, where a drive
never puts one (they're listed as `stays`). Scratched files can't be
undeleted afterwards. On a CMD native disk the files are packed from the
start of the partition, as a CMD drive fills one, every subdirectory is
made again with its files written into it, and files keep their dates.

- A disk that needs repairing first (damaged files, BAM errors) is
  refused, as are 1581 partitions and a file that
  reads the header, BAM or directory as its own data (a loader's trick
  re-laying would break).
- The image is written back, or to `-o <out>`; a G64 or NIB needs `-o`.
  `--dry-run` lists the files that would move and writes nothing.
- It exits `0` when the disk was re-laid (or had nothing to move) and `1`
  when it was refused.

```
$ s64val --relay --dry-run worn.d64
4 files would move:
  "LATE"
  "F1"
  "F3"
  "F4"
Dry run: nothing written.
```

With `--dat`, it looks each file up by its checksums in a DAT file: a list
of known dumps, as TOSEC and No-Intro publish them (Logiqx XML or
ClrMamePro text), which you supply; nothing is fetched. Given a folder, it
looks in every `.dat` and `.xml` file in it and the folders in it. Any kind
of file can be looked up, not only disks, and a folder stands for every
file in it. A ZIP is looked up by each file in it, unless the DAT lists
the ZIP itself. It prints the name each file is known by and the DAT that
lists it, or the file's CRC-32, MD5 and SHA-1. It exits `0` when every file
is in the DAT, `1` when some aren't, and `2` when the DAT can't be used.

```
$ s64val --dat c64-games.dat mystery.d64 other.d64
mystery.d64
  Known Game (1985).d64 (Commodore C64 - Games)
other.d64
  not in the DAT
  crc32 b360f3cc
  md5   0d03cb212bbf41ac1aee5ad60222972f
  sha1  8bcbbbb80b0be1fb7f0f40f1dcf702e4fb892a71
```

With `--json`: an array with, for each file, `path`, `member` (its name in
the ZIP, else `null`), `size`, `crc32`, `md5`, `sha1` and `known`, a list of
`{name, set, dat, bad_dump}`; a file in a ZIP that can't be read has `error`
in place of the size and checksums.

### `s64basic` — turn BASIC text into a program

```
s64basic [--dialect=v2|3.5|4.0|7.0|simons] [--load=HEX] [--renumber=START,STEP] [--keep-code <prg file>] <text> <out.prg>
```

Tokenizes a BASIC program, one numbered line per line, into a runnable
PRG: the reverse of `s64extract --list`. The dialect is BASIC V2 unless
given. The program loads at $0801 ($1001 for BASIC 3.5, $0401 for 4.0,
$1C01 for 7.0) unless `--load` or a petcat heading (`;name ==1001==`) says
otherwise: for an unexpanded VIC-20, `--load=1001`. BASIC 4.0 with
`--load=0003` has the CBM-II's extra keywords. Blank lines and
lines starting with `;` are skipped.

```sh
s64extract --list games.d64 menu > menu.txt
# edit menu.txt …
s64basic menu.txt menu.prg
s64write add games.d64 menu2 menu.prg
```

`--renumber=100,5` gives the lines new numbers, from 100 in steps of 5
(`--renumber=100` is in steps of 10), and changes every line
number the program jumps to: after `GOTO`, `GOSUB`, `THEN`, `RUN`, `ON …
GOTO` and `GO TO`, and in the BASICs that have them `ELSE`, `RESUME`,
`TRAP`, `RESTORE` and `COLLISION`. A jump to a line that isn't there is
left as it is, with a warning. It's refused when a line number would pass
63999.

`--keep-code <prg>` is for a program with machine code or data after its
BASIC, which `s64extract --list` leaves out: it puts what follows the BASIC
in `<prg>` after the new program, at the address it had there, so a `SYS`
into it still works. The new BASIC can be shorter than the old one (the gap
is filled with zeros) but not longer.

```sh
s64extract --list games.d64 loader > loader.txt
s64extract games.d64 loader -o loader.prg
# edit loader.txt …
s64basic --keep-code loader.prg loader.txt loader2.prg
```

Control codes are written in braces: `{CLR}`, `{5 DOWN}`, `{rvon}`,
`{SHIFT-A}`, `{CBM-A}`, `{$93}`, `{147}`. `?` and abbreviations work as
they do on the machine. Letters can be written as `s64extract --list`
does (capitals are unshifted) or as `petcat` does (small letters are);
the case the keywords are in decides.

Every problem is reported with its line and nothing is written (exit 1).
Line numbers out of order are only warned about. Machine code after a
program isn't in its listing, so it's lost on the way round.

### `s64cmp` — compare two disks or archives

```
s64cmp [--all] [--bytes] [--json] <left> <right>
```

Compares the files in two disk images or archives, in any combination (a
disk with the archive it came from, say). Files are matched by name.
Each one that differs, or is on only one side, gets a line with its size
on the left and on the right, then a summary line follows. `--all` lists
the matching files too.

```
* "EDITED"                  4        6  differs from byte 2
* "RETYPED"                 2        2  type PRG / SEQ
< "GONE"                    1        -  only on the left
> "NEW"                     -        2  only on the right
2 differ, 1 only on the left, 1 only on the right, 1 the same
```

The mark is `=` same, `*` different, `<` only on the left, `>` only on
the right, or `?` unreadable on one side. LHA and Wraptor archives don't
record file types, so only the bytes are compared. Any part of a Zip-Code
set (`1!NAME` to `4!NAME`) stands for the whole set. Disk names, IDs and
lock flags aren't compared.

`--bytes` shows, under each file whose bytes differ, how many differ and
the two files side by side in hex, 16 bytes a row: the left file's bytes,
`|`, the right's, with `^^` under each byte that differs. One matching
row is kept around each difference; longer matching stretches are left
out as a `…` line. Offsets count from the file's first byte (a PRG's load
address is bytes 0 and 1).

```
* "EDITED"                258      260  differs from byte 82
  4 byte(s) differ:
            … 64 matching bytes from 000000
    000040  3E 3F 00 01 02 03 04 05  06 07 08 09 0A 0B 0C 0D | 3E 3F 00 01 02 03 04 05  06 07 08 09 0A 0B 0C 0D
    000050  0E 0F 10 11 12 13 14 15  16 17 18 19 1A 1B 1C 1D | 0E 0F EA EA 12 13 14 15  16 17 18 19 1A 1B 1C 1D
                  ^^ ^^                                      |       ^^ ^^
    000060  1E 1F 20 21 22 23 24 25  26 27 28 29 2A 2B 2C 2D | 1E 1F 20 21 22 23 24 25  26 27 28 29 2A 2B 2C 2D
            … 128 matching bytes from 000070
    0000F0  2E 2F 30 31 32 33 34 35  36 37 38 39 3A 3B 3C 3D | 2E 2F 30 31 32 33 34 35  36 37 38 39 3A 3B 3C 3D
    000100  3E 3F                                            | 3E 3F 00 00
                  ^^ ^^                                      |       ^^ ^^
1 differ
```

The exit status is like `cmp` and `diff`: `0` when the files are all the
same, `1` when they aren't, `2` when the two couldn't be compared (wrong
arguments, a missing file, or a format it doesn't know).

```sh
s64cmp original.d64 copy.d64 && echo "good copy"
```

With `--json`, every file is listed (the same ones too): `identical`,
`counts` (`same`, `differ`, `unreadable`, `only_left`, `only_right`),
`summary` (the text line), and `files`, each with `name`, `status`
(`same`, `differs`, `unreadable`, `only_left` or `only_right`), `left` and
`right` (`{type, size}`, or `null` when it's on one side only),
`type_differs`, `first_difference` (a byte offset, or `null`),
`bytes_differing` (how many byte positions differ, counting the bytes one
file has past the other's end, or `null`) and `description`.

### `s64find` — search disks and archives for text or bytes

```
s64find [--hex] [-l] [--max N] [--json] [-r] <pattern> <disk, archive or folder>...
```

Looks inside every file of each disk image or archive given. Text
matches the way a C64 shows it: letters in either case, whichever
character set wrote them, so `hello` finds `HELLO` in a BASIC listing
and in shifted PETSCII alike. A file whose name contains the text is
listed too (marked `name`). With `--hex` the pattern is bytes, such as
`A9 00 8D`, with `??` for any byte; names aren't searched then.

Each file with a match gets a line: its offsets (the first 8, or `--max
N`, with a count of the rest), and on a disk the track, sector and byte
of the first. `-l` prints only the files' names.

```
$ s64find hello games.d64 extras.lnx
games.d64: "GREETINGS"        prg  3 matches at $000A $012C $01F4; first in track 1, sector 0, byte 12
games.d64: "HELLO WORLD"      seq  name
extras.lnx: "INSIDE"           prg  1 match at $0004
$ s64find --hex "A9 ?? 8D" games.d64
games.d64: "GREETINGS"        prg  1 match at $0208; first in track 1, sector 2, byte 14
```

The exit status is like `grep`'s: `0` when something matched, `1` when
nothing did, `2` on an error (a bad pattern, or an input it couldn't
read).

With `--json`: `pattern`, `hex`, and `files`, each with `input`, `name`,
`type`, `in_name`, `matches` (the total), `offsets` (the first `--max`) and
`first_block` (`{track, sector, byte}` on a disk, else `null`). `-l` makes
no difference to it.

### `s64cat` — keep a catalog of a collection

```
s64cat update [--forget FOLDER] <catalog> [<folder>...]
s64cat find   [--json] <catalog> <name>
s64cat dups   [--files] [--json] <catalog>
s64cat list   [--json] <catalog>
```

Catalogs a whole collection in one text file: every disk image, archive and
program in a folder and the folders in it, and every file inside them. The
catalog can be searched at once, with the collection's drive unplugged.

- `update` makes the catalog, or brings it up to date. The folders are named
  the first time (or to add more); after that the catalog is enough. Only
  images that are new or changed are read, by their size and date.
  - Images that can't be read are named, with why, and stay in the catalog
    without files. A file that couldn't be read at all is tried again the
    next time.
  - When a folder has gone, or is empty where it had images, its drive is
    probably not connected: that's an error, and nothing is forgotten. For a
    folder that's gone for good, use `--forget`. A folder or link *inside* it
    that can't be read keeps what was known too, but one that's merely empty
    doesn't: catalog a drive that comes and goes as a folder of its own.
- `find` looks for a name among the files, the disks' names and the images'
  own names: part of it, in either case, or with `*` and `?` the whole of it
  (quote it, or the shell takes them). To search inside files, use
  `s64find`.
- `dups` lists the images that hold the same files, whatever their format: a
  D64, a G64 and a ZIP of one disk are alike. `--files` lists the files
  there's more than one of, by their bytes and whatever their names, with
  the most space taken by copies first. An image with damage in it is never
  called the same as another.
- `list` lists every image: what it is, its disk's name, how many files.
- `--json` gives each file's SHA-1 too.

Nothing in the collection is ever changed. Exit status: `find` and `dups`
end with 0 when they found something and 1 when not, as `grep` does;
`update` with 1 when something couldn't be read; all with 2 on an error.

```
$ s64cat update c64.cat ~/c64
c64.cat: 1204 images, 18377 files (1204 read, 0 gone)
$ s64cat find c64.cat "boulder*"
/home/me/c64/games/b12.d64: "BOULDER DASH" prg 16128
$ s64cat dups c64.cat
2 images with the same 9 files:
  /home/me/c64/games/b12.d64
  /home/me/c64/new/boulder.zip
```

### `s64conv` — convert a disk or archive to another format

```
s64conv [--force] [--partition=N] [--names path|name] <input> <output.d64|.g64|.d71|.d81|.d80|.d82|.t64|.lnx|.lbr|.tap>
s64conv [--force] [--partition=N] [--names path|name] [-r] -d <outdir> --to <format> <input or folder>...
s64conv [--force] [--program NAME] [--start ADDRESS] <input> <output.crt>
s64conv [--force] [--program NAME]... --easyflash <input or folder>... <output.crt>
s64conv [--force] [-r] [--browser PRG] -d <outdir> --for <device> <input or folder>...
```

The second form converts many at once: each input (folders expanded) to
`<outdir>/<its name>.<format>`, one `wrote` line each. An output already
there is left alone unless given `--force`, and two inputs with the same
name don't overwrite each other.

`--partition=N` converts partition N of a CMD image (D1M, D2M, D4M or
DHD) instead of its first: `s64conv --partition=3 drive.dhd games.d81`
pulls a partition out as a disk of its own.

Writes every file of a disk image (D64, D71, D81, D80, D82, X64, G64, NIB, NBZ, D2M, or a
Zip-Code set) or archive (any Sector64 reads) to a new disk or archive, whose
format the output's extension picks. A `.prg` file works too, as a disk of
one program would.

- Disk to disk keeps each entry exactly: its name, type and lock flag,
  separator lines, and the disk's name and ID.
- An archive made into a disk is named after the archive, with ID `01`.
  Members of LHA and Wraptor archives, which record no type, become PRG
  files.
- Separators are left out of an archive, and a T64 records every file as
  PRG (VICE reads them that way); `s64conv` says so on stderr. LNX and
  LBR keep the types. A program that reaches the end of memory (`$FFFF`)
  can't go in a T64 and is left out, with a note.
- Disk to disk, a REL file comes along with side sectors built for the new
  disk. So does a REL file from an LNX or `.R00`, which records its record
  length; from an archive that doesn't, it's left out with the reason.
- A 1541 disk made into a G64 is written whole, block for block, as a 1541
  would write it: tracks 36-40 too, and the sectors its error table says
  are bad are bad in the same way (a 1541 says 23 for a 24, which it never
  gives itself). Use it for an emulator, or with `nibwrite` for a real
  floppy. Any other disk, or an archive, goes onto a new 35-track disk
  first. A disk read from a G64, NIB or NBZ can't be made into a G64: only
  its sectors are read, so its copy protection would be lost.
- A TAP holds the programs as a C64 saves them to tape, for TAPuino, a real
  datasette or an emulator: `LOAD` finds them by name, in the disk's order.
  Only programs go on it; SEQ, USR, REL and GEOS files are left out with the
  reason. It loads at the C64's own tape speed, about 15 KB in five
  minutes: there's no turbo loader.
- A GEOS disk becomes a GEOS disk (a D64, D71 or D81), so its GEOS files
  come along whole, and so do the files on its border. GEOS doesn't use an
  8050 or 8250, so going to a D80 or D82 its GEOS files are listed with the
  reason and left out, as is anything that doesn't fit on the new disk.
- None of the outputs has subdirectories, so the files in a CMD disk's
  subdirectories come along named by their paths, `TOOLS/EDIT` (cut to 16
  characters), or with `--names name` by their own names, `EDIT`. A name
  that's already there is left out with the reason.
- Into an archive, a GEOS file goes as its CVT (its icon, description and
  every record; `s64conv` notes it), which goes back onto a GEOS disk
  whole. A REL file goes into an LNX, which keeps its record length (its
  side sectors in front of its records, as Lynx keeps them); a T64 or LBR
  can't, so there it's left out with the reason.

The third form makes a cartridge of one program: a generic 8K or 16K CRT
that starts it when the C64 is switched on, for an emulator, a flash
cartridge or an EPROM.

- The input is a `.prg`, or a disk or archive with one program in it;
  `--program` picks one by name from several.
- A BASIC program is started with `RUN`, and has to fit in 8K (about 8,000
  bytes), because a 16K cartridge covers the C64's BASIC. Machine code is
  called where it loads, or at `--start` (`49152`, `$C000` or `0xC000`). A
  program that begins with a `SYS` line can be up to about 16,000 bytes.
- A BASIC program that loads anywhere but `$0801` (one for a VIC-20, PET or
  C128, say) is refused, unless `--start` gives machine code in it to call.
- The program is copied to where it normally loads, so it has to load
  between `$0400` and `$7FFF`, or `$C000` and `$CFFF`. It gets less memory
  than usual: the cartridge stays at `$8000`.
- A program that loads more files from disk still needs its disk.
- A program that is a cartridge's own code (loaded at `$8000`, with its
  `CBM80` mark) is put in a CRT as it is.

```
$ s64conv --program HELLO games.d64 hello.crt
wrote hello.crt: "HELLO" in an 8K cartridge, started with RUN
```

The fourth form, `--easyflash`, puts many programs in one EasyFlash
cartridge, up to 1 MB, with a menu to start them from.

- The inputs are disks, archives, `.prg` files and folders of them (`-r`:
  folders within folders too). All their programs go in, in order; with
  `--program`, once for each, only those named.
- At the menu, the cursor keys or a joystick in port 2 pick a program
  (left and right turn the page), RETURN or fire starts it, and a letter
  goes to the next name that begins with it. RUN/STOP leaves for BASIC, and
  so does holding it, or C=, as the C64 is switched on.
- The menu copies a program to where it loads and takes the cartridge out
  of memory, so it has all the memory it would have from a disk, and it can
  be bigger than in a plain cartridge. A program that loads more files
  looks for them on drive 8.
- It starts BASIC with `RUN` and machine code where it loads. Programs that
  load below `$0400` or start under the C64's ROMs, and a cartridge's own
  code, are left out, with the reason on stderr.
- The menu lists 255 programs at most. The cartridge's title is the
  output's name.

```
$ s64conv --easyflash games.d64 tool.prg games.crt
wrote games.crt: 13 programs in an EasyFlash cartridge, 3 of its 64 banks
```

The fifth form copies a collection to a folder or SD card for a device
that plays it on a C64. `<device>` is `sd2iec`, `pi1541` or `kungfuflash`.

- Images the device takes are copied as they are. Anything else is made into
  a D64, or a D81 when its files don't fit one:

  | Device | Copied as it is |
  |---|---|
  | `sd2iec` | D64 (35 tracks), D71, D81, PRG, P00 and the like |
  | `pi1541` | D64, D81, G64, NIB, NBZ, PRG |
  | `kungfuflash` | CRT, D64, D71, D81, T64, PRG, P00 |

- A file in a ZIP is taken out of it; several go in a folder of the ZIP's
  name. A ZIP inside a ZIP is left out. Zip-Code sets are joined.
- A G64 or NIB made into a D64 keeps its sectors only, so a copy-protected
  disk may not work.
- Names are made plain ASCII and kept apart. An SD2IEC shows a name longer
  than 16 characters as its short one (`MANIAC~1.D64`), so names are cut to
  that, keeping which disk or side it is: `Maniac Mansion (1987)(Disk 1 Side
  A).d64` becomes `Maniac Ma-1A.d64`. For a Pi1541 the first 16 characters
  are made to differ, because that's all a C64 sends.
- With `-r`, folders within folders are copied as they are. For a Pi1541
  everything goes in the card's `1541` folder.
- `--browser` copies a file browser of yours (FB64, CBM-Browser) first, so
  `LOAD"*",8` loads it. Sector64 doesn't come with one, and a Kung Fu Flash
  has its own.
- Files there already and the same are passed over, so the same command
  brings a card up to date. A different file of the same name is left alone
  unless given `--force`, and the files being exported are never written
  over. Nothing is ever deleted.
- Two files that would get the same name are told apart by `_2`, `_3` and so
  on, in the order of their names. A new file that sorts before them can
  move the numbers along, so look at the list before using `--force`.

```
$ s64conv -r -d /media/SD --for sd2iec ~/c64
/home/me/c64/elite.g64 -> /media/SD/elite.d64 (from a G64: its sectors only, so a copy-protected disk may not work)
for SD2IEC: 1 written, 214 there already, 0 left out
```

It won't replace an existing output file unless given `--force`.

```
$ s64conv games.d64 games.d81
wrote games.d81: 14 files
$ s64conv games.d64 games.t64
s64conv: "----------------" a separator line, left out
s64conv: "README" stored as PRG, not SEQ: a T64 holds only PRG files
wrote games.t64: 13 files
```

The exit status is `0` when every file went across, `1` when some were
left out (they're listed on stderr), and `2` when nothing was written.

### `s64write` — create and edit disk images

```
s64write format    <image> <disk name> <id> [d64|d64-40|speeddos|dolphindos|d71|d81|d80|d82]
s64write add       <image> <cbm name> <host file> [prg|seq|usr|text]
s64write delete    <image> <entry>
s64write rename    <image> <entry> <new name>
s64write name      <image> <disk name> <id>
s64write lock      <image> <entry>
s64write unlock    <image> <entry>
s64write move      <image> <entry> <position|last>
s64write separator <image> [<after entry>]
s64write menu      <image> [<name>]
s64write type      <image> <entry> <prg|seq|usr|del>
s64write address   <image> <entry> <$hex|decimal>
s64write deleted   <image>
s64write undelete  <image> <scratched> [prg|seq|usr]
s64write import    <image> <archive.t64|.lnx|.lbr|.p00|.r00|.cvt>
s64write unzip     <out.d64> <zipcode base>
s64write build     <image> <folder|manifest> [--force]
```

It doesn't edit a G64, NIB or NBZ: only their sectors are read, so writing
them back would lose the raw tracks. Make a D64 of it first with `s64conv`.

Creates and edits a D64, D71, D81, D80 or D82 image in place (CMD-native
D2M images and X64 files can be edited too; an X64 keeps its header). Edits are written back to the same file.

`--partition=N` before the command edits partition N of a CMD image (D1M,
D2M, D4M or DHD) instead of its first, and leaves the others as they are:
`s64write --partition=2 add drive.dhd MENU menu.prg`.

- `format` writes a fresh, empty image (a D64 unless you say `d71`,
  `d81`, `d80` or `d82`). It won't replace an existing file. A 40-track
  D64 is `speeddos` or `dolphindos`, with tracks 36-40 in the BAM where
  that DOS keeps them (749 blocks free), or `d64-40`, the extra tracks
  outside the BAM as a stock 1541 formats them (664 free).
- `add` stores a host file's raw bytes as a new directory entry (type
  defaults to `prg`; for a PRG the bytes include the two-byte load
  address). With `text`, a host text file is converted to PETSCII and
  stored as a SEQ.
- `delete` scratches an entry and frees its blocks; `rename` changes a
  name.
- `name` changes the disk's name and two-character ID.
- `lock` and `unlock` set the lock flag (`<` in a listing, so the drive
  won't scratch the file).
- `move` puts an entry at a position in the directory (`1` is first, or
  `last`), shifting the others along.
- `separator` adds a `----------------` line, a DEL entry of 0 blocks
  that owns no blocks: after `<after entry>`, or at the end. Rename it
  to change its text.
- `menu` adds a boot menu (called `MENU` unless named), first on the
  disk: a BASIC program that lists the disk's programs (up to 40) and
  loads the one picked by number, with `RUN`, or `SYS` to its load address
  for one that doesn't load where BASIC does.
- `type` changes an entry's file type (not to or from REL), and
  `address` its load address, the file's first two bytes (`$0801`,
  `0x0801` or `2049`).
- `deleted` lists the scratched files the directory still remembers,
  numbered, with whether each can come back. `undelete` brings one back
  (`#N` from that list, or a name) as `prg` unless told otherwise, since
  scratching erases the type; it refuses a file whose blocks are in use
  again.
- `import` adds every file of a T64, LNX, LBR or P00 archive; `unzip`
  joins a Zip-Code set (`1!base` to `4!base`) into a D64.
  - A PC64 `.R00` becomes a REL file, with the record length from its
    header and side sectors built for the disk.
  - A `.cvt` becomes a GEOS file, with its info block and every VLIR
    record, named inside the CVT. It goes onto a GEOS disk only.
  - From an LNX, a REL file comes back as a REL file, with its record
    length; onto a GEOS disk, a member that's a CVT comes back as the GEOS
    file it was.

- `build` makes a new disk in one step, its kind from the image's name
  (`.d64`, `.d71`, `.d81`, `.d80` or `.d82`), for build scripts. It won't
  replace an existing image unless given `--force`, and it writes nothing
  if any file can't go on.
  - From a **folder**: its files in name order (not the folders inside it,
    nor names starting with a dot), named and typed by their file names
    as the window's Add Files does them (`game.prg` is the PRG `GAME`,
    `notes.txt` a SEQ in PETSCII, `.P00`/`.R00`/`.cvt` as `import` takes
    them). The disk is named after the folder, with ID `01`.
  - From a **manifest**, a text file saying what goes on the disk, one
    item a line (`#` starts a comment; a word with spaces goes in double
    quotes; paths are relative to the manifest):

    ```text
    disk "MY GAME" 01            # the name and ID; add geos for a GEOS disk
    file game.prg                # named and typed by its file name
    file "intro screen.bin" as INTRO prg locked
    separator                    # a ---------------- line
    file readme.txt as "READ ME" text
    menu                         # a boot menu, put first on the disk
    ```

    `file` takes `as NAME`, a type (`prg`, `seq`, `usr`, `del`, or `text`
    for host text made a PETSCII SEQ) and `locked`, in any order. Without
    a `disk` line the disk is named after the image. A mistake stops the
    build with the manifest's line number.

An `<entry>` is a file's name (the first with that name, in any case),
or `#N` for the Nth entry in directory order. Separators all share one
name, so `#N` is how to pick one.

```sh
s64write format    disk.d64 "MY DISK" 2A
s64write add       disk.d64 HELLO hello.prg prg
s64write add       disk.d64 README readme.txt seq
s64write rename    disk.d64 HELLO GREETING
s64write move      disk.d64 README 1
s64write separator disk.d64 README
s64write lock      disk.d64 GREETING
s64write name      disk.d64 "GAMES 1" G1
s64write delete    disk.d64 '#2'
s64write build     game.d64 disk.txt
```

---

## Archives

### `s64pack` — create an archive from host files

```
s64pack <out.t64|.lnx|.lbr|.p00> <file>...
```

Packs one or more host files into a Commodore container. The output
format is chosen by the extension you give the output file. Each input
becomes a member whose CBM name is the upper-cased file stem (≤16
characters) and whose type is PRG. A `.p00` holds exactly one file. A
`.t64` can't hold a program that reaches the end of memory (`$FFFF`),
since it records where each one ends in 16 bits: `s64pack` says so and
writes nothing.

```sh
s64pack demos.t64 part1.prg part2.prg part3.prg
s64pack single.p00 game.prg
```

### `s64arc` — list or extract ARC / SDA archives

```
s64arc list    <archive.arc|.sda>
s64arc extract <archive.arc|.sda> <name>
```

Reads a Commodore **ARC** archive, or an **SDA** self-dissolving archive
(detected by its BASIC loader; its embedded ARC is read automatically).
`list` shows the members, their sizes, block counts, and compression
method. `extract` decompresses one member and writes it to stdout —
store, pack, squeeze, crunch, and squash members all decode. A member
using a method that is not implemented reports that method instead.

```sh
s64arc list    utils.arc
s64arc extract utils.arc "COPY ALL" > copyall.prg
```

### `s64lha` — list or extract LHA archives

```
s64lha list    <archive.lzh|.sfx>
s64lha extract <archive.lzh|.sfx> <name>
```

Reads a Commodore **LHA** archive (`.lzh`), or a self-extracting `.sfx`
(the first archive header past its loader stub is located automatically).
`list` shows the members; `extract` decompresses one to stdout
(`-lh0-` stored and `-lh1-` members decode). A damaged member, one that
fails its CRC check, is still written, with a warning and exit code 1;
the other tools and the GUI list it as damaged.

```sh
s64lha list    pack.lzh
s64lha extract pack.lzh INTRO > intro.prg
```

### `s64wr3` — list or extract Wraptor-3 archives

```
s64wr3 list    <archive.wr3>
s64wr3 extract <archive.wr3> [out-dir]
```

Reads a **Wraptor 3** (`.wr3`) archive. `list` shows member names and
decompressed sizes. Because every member shares one sliding window, the
whole archive is decoded together: `extract` writes each member into
`out-dir` (default: the current directory) under a safe file name.

```sh
s64wr3 list demo.wr3
s64wr3 extract demo.wr3 ./out
```

---

## Other containers

### `s64cvt` — describe or extract a GEOS CVT file

```
s64cvt <file.cvt>            describe the GEOS file
s64cvt <file.cvt> <outdir>   also write each record to disk
```

Reads a GEOS **CVT** (ConVerT) container. With just the file, it prints
the GEOS file's name, types, structure and — for a VLIR file — its record
index. With an output directory (created if it doesn't exist), it also
writes the INFO block and each record's data as separate files
(`<name>.rNN`).

```sh
s64cvt notepad.cvt
s64cvt notepad.cvt ./geos-out
```

### `s64tap` — summarise a TAP tape image

```
s64tap <file.tap>
```

Prints the header and pulse-stream statistics of a Commodore **TAP**
datasette image, then each file on it in the C64's own (KERNAL) tape
format: its name, BASIC or machine code, its addresses and size.

```
file:      "AZIMUTH" BASIC, $0801-$0C12, 1041 bytes
```

The other tools read a TAP's KERNAL-format files too: `s64ls game.tap`
lists them, and `s64conv game.tap game.d64` puts them on a disk. Most
commercial tapes load only a small first program that way and the rest
with a faster "turbo" loader of their own; that part isn't in a format
that can be read as files, and is listed as such.

```sh
s64tap game.tap
```

---

## Quick reference

| Command      | Purpose                                   | Writes to    |
|--------------|-------------------------------------------|--------------|
| `s64ls`      | List a disk or archive (or `--json`)      | stdout       |
| `s64extract` | Extract one file (or list it as BASIC)    | stdout       |
| `s64val`     | Validate a disk, or draw its block map    | stdout + exit|
| `s64cmp`     | Compare two disks or archives             | stdout + exit|
| `s64conv`    | Convert a disk or archive to another format | the output |
| `s64find`    | Search disks and archives for text or bytes | stdout + exit|
| `s64cat`     | Catalog a collection, search it, find duplicates | the catalog |
| `s64write`   | Create / edit a disk, its directory too   | the image    |
| `s64basic`   | Turn a BASIC program's text into a PRG    | the PRG      |
| `s64pack`    | Create a t64/lnx/lbr/p00 archive          | the archive  |
| `s64arc`     | List / extract ARC or SDA                 | stdout       |
| `s64lha`     | List / extract LHA (.lzh/.sfx)            | stdout       |
| `s64wr3`     | List / extract Wraptor 3                  | files/stdout |
| `s64cvt`     | Describe / extract a GEOS CVT             | stdout/files |
| `s64tap`     | Summarise a TAP tape image                | stdout       |
