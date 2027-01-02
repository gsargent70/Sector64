================================================================
 SECTOR64 — USER MANUAL
================================================================

Sector64 is a native tool for browsing, extracting from, and
editing Commodore disk images and archives — a workbench for the
C64 world, built on a dependency-free Rust core.

This manual describes every feature of the graphical browser
(`sector64-gui`) and how to use it.

----------------------------------------------------------------
 CONTENTS
----------------------------------------------------------------

  1. Getting started
  2. Supported formats
  3. The window at a glance
  4. Opening a file
  5. Browsing the listing
       - Columns and type badges
       - Sorting
       - Filtering
       - Selecting files
       - Keyboard navigation
  6. The preview pane (HEX / TEXT / BASIC / DIS / GFX / PIC / SID / CRT)
  7. Extracting files
  8. Editing a disk image
       - Creating a new disk
       - Adding files
       - Renaming
       - Deleting (scratching)
       - Saving
       - Undo and redo
       - The unsaved-changes guard
  9. Building an archive
 10. Validating and repairing a disk
 11. The disk map and sector editor
 12. Copying between disks
 13. Two disks side by side
 14. Running in VICE
 15. Real drives
 16. The BASIC editor
 17. Status line and toast messages
 18. Keyboard shortcuts
 19. Settings that persist
 20. Tips and troubleshooting


----------------------------------------------------------------
 1. GETTING STARTED
----------------------------------------------------------------

Launch the browser from a terminal:

    sector64-gui

You can also open a file straight away by passing its path:

    sector64-gui disk.d64
    sector64-gui "MY ARCHIVE.ARC"

With nothing open, the start screen has two buttons: Open… to
pick a disk image or archive (Ctrl+O), and New Disk… to make a
blank one (Ctrl+N), then your recent files. Where drag-and-drop
works, it says you can also drop a file on the window.

The window remembers its size, your chosen output folder and
your recent files between runs, so it comes back the way you
left it.

F11 (or Alt+Enter, or View > Full Screen) fills the whole screen;
the same again goes back to a window, and so does Esc when no
window is open for it to close. Sector64 always starts in a
window. On a Mac, use Option+Return or the menu: macOS keeps F11
for itself.


----------------------------------------------------------------
 2. SUPPORTED FORMATS
----------------------------------------------------------------

Disk images (read):
    .d64  .d71  .d81  .d80  .d82  .x64  .g64  .d2m
    .d1m  .d4m  .dhd   (CMD FD floppies and CMD hard drives)
    .nib  .nbz   (what nibtools reads from a 1541 disk)
    Zip-Code sets  (1!NAME … 4!NAME — open any one of the four
                    parts; all four must be in the same folder)

Disk images (read + write / edit):
    .d64  .d71  .d81
    .d80  .d82   (the CBM 8050 and 8250, PET and CBM-II drives)
    .x64  (an old VICE disk file: a header, then a disk; it's saved
           back with its header, or as the plain disk under another
           name)

Archives (read + extract):
    .arc  .sda   (ARC / self-dissolving ARC)
    .lha  .lzh  .sfx   (LHA and self-extracting LHA)
    .lbr  (Library)
    .t64  (tape image)
    .tap  (raw cassette: the programs in the C64's own tape
           format; most commercial tapes load the rest with a
           turbo loader of their own, which is listed as such)
    .lnx  (Lynx)
    .p00  (PC64 single-file container)
    .wr3  (Wraptor 3)

Music:
    .sid  (PSID / RSID, as in the High Voltage SID Collection;
           opens as a listing of one tune — see SID in section 6)

Cartridges:
    .crt  (the cartridge images VICE and other emulators use;
           the first row is the whole cartridge, see CRT in
           section 6, then one row per ROM bank, which extracts
           as that bank's bytes)

ZIP files (.zip), as most C64 downloads come:
    A ZIP holding one disk image or archive opens as that file
    (a disk image read-only, so Save can't write a D64 over the
    ZIP; Convert To or Save As make a writable copy). Any other
    ZIP lists its files: double-click (or Enter) a disk image or
    archive in the list to open it, or anything else to extract
    it. Members are checked against their CRC; an encrypted or
    damaged one is listed with the reason.

Archives you can create and save:
    .t64  .lnx  .lbr  .p00

When you open an archive, each member is decompressed on the
fly. For compressed archives (ARC/SDA, LHA) the PACKED column
shows each member's stored size and method next to its full SIZE. A member that uses a decoder Sector64 does not implement is
listed with the reason in place of its bytes, instead of failing
the whole archive.


----------------------------------------------------------------
 3. THE WINDOW AT A GLANCE
----------------------------------------------------------------

Default layout (the preview pane is hidden until you turn it on):

  +----------------------------------------------------------+
  | [=] SECTOR64  File | Edit | View | Tools | Help         |  <- menu bar
  +----------------------------------------------------------+
  | Disk 0 "MY DISK" 1A                          664 free    |  <- header row
  | Filter: [ type to filter by name                       ] |  <- filter box
  | TYPE  NAME              BLK          SIZE                |  <- column heads
  | PRG   HELLO              3 BLK       689 BYTES           |
  | SEQ   README             2 BLK       410 BYTES           |  <- listing
  |  ...                                                     |
  +----------------------------------------------------------+
  | Open:   /path/to/the/file/you/opened.d64                 |  <- opened path
  | Output: /path/to/your/extract/folder                     |  <- output folder
  | 24 files in games.d64                                    |  <- status line
  +----------------------------------------------------------+

With the preview pane turned on (View > Preview, or Ctrl+P), it opens on
the right and the listing makes room for it:

  +----------------------------------------------------------+
  | [=] SECTOR64  File | Edit | View | Tools | Help         |
  | [Open][Save][New] [Extract] [Preview][Panes]             |
  +----------------------------------------------------------+
  | Disk 0 "MY DISK" 1A   664 free |  PREVIEW — HELLO        |  <- header | preview
  | Filter: [ filter by name     ] |           HEX | TEXT    |     head + toggle
  | TYPE  NAME       BLK     SIZE  |  0000: 01 08 ...  ..    |
  | PRG   HELLO       3 BLK  689 B |  0010: 0B 08 ...  ..    |  <- listing | preview
  | SEQ   README      2 BLK  410 B |  ...                    |
  +----------------------------------------------------------+
  | Open:   /path/to/the/file/you/opened.d64                 |
  | Output: /path/to/your/extract/folder                     |
  | 24 files in games.d64                                    |
  +----------------------------------------------------------+

- Toolbar (under the menus): Open, Save, New Disk, Extract
  (the selected files), Preview and Dual Panes, as small icons.
  Hover over one for its name and shortcut. View > Toolbar hides
  it.
- Menu bar (top):
    File     New, Open, Open Recent, New Tab, Close Tab, Save,
             Save As, Convert To, Add Files, Extract Selected, Extract as Text,
             Extract All and Quit.
    Edit     Undo, Redo, Rename, Delete, Select All, Move Up,
             Move Down, Add Separator, Add Boot Menu, Type and
             Address, Name Characters, Lock / Unlock, Disk Name
             and ID, Copy to Other Pane (in dual view), and
             Settings… (Ctrl+,).
    View     Toolbar (shows or hides the icon row), Preview
             (shows or hides the preview pane), Dual
             Panes (two panes side by side, see 13; it takes
             turns with the preview pane), Disk Map and Full
             Screen.
    Tools    Validate / Repair, Disk Health, Identify,
             Re-lay Disk, Undelete, Sector Editor, Hex Editor,
             Compare Panes, Find in Files, BASIC Editor and Run
             in VICE.
    Help     this manual, its keyboard shortcuts on their own,
             About (the version you're running) and Check for
             Updates (see 19).
- Tabs: with two or more disks or archives open, a row of tabs
  above the listing, one for each (see 4). A dot marks one with
  unsaved changes, and the cross closes it.
- Header row: the disk/archive title and, for disks, blocks
  free. Shown as the first line of the listing.
- Filter box: live name filter.
- Listing: the files, in columns, with colour-coded badges. It
  uses the full width until the preview pane is shown.
- Preview pane (right): hidden by default; turn it on with the
  View > Preview item (Ctrl+P). Shows the selected file's bytes as hex or
  text. It sizes itself to fit (see 6).
- Bottom bar: the opened file path, the output folder, and the
  status line.
- Toasts: brief messages pop in at the upper-right.


----------------------------------------------------------------
 4. OPENING A FILE
----------------------------------------------------------------

Five ways:

  - Menu:  File > Open…  (or press Ctrl+O), then pick a file, or
    several (a .zip too; see "ZIP files" in section 2).
  - Recent files:  File > Open Recent, or click a name under
    RECENT FILES on the start screen.
  - Launch argument:  sector64-gui <path> …
  - Drag a disk image or archive onto the window.
  - Double-click it in your file manager (Linux and Windows; see
    "Opening files by double-clicking" below).

TABS

  Each file opens in a tab of its own, so opening one never
  replaces what's open. The row of tabs shows above the listing
  once there are two:

    [ demo.d64 x ][ backup.d81 x ][ • games.d64 x ]

  Click a tab to show it, or press Ctrl+Tab (Ctrl+Shift+Tab goes
  the other way; on a Mac too it's Ctrl, not Cmd). Each keeps its
  own selection, sort, filter, undo history and unsaved changes; a
  dot marks one that has some. Hover over it for the full path.
  The cross, a middle click or Ctrl+W closes it, asking first
  about unsaved changes. File > New Tab (Ctrl+T) shows an empty
  one, with the recent files.

  A file is open once. Opening it again shows its tab, in the
  other pane if that's where it is; with Dual Panes off, a tab of
  the hidden pane moves to this one. If the file has changed
  since, and you haven't changed it here, it's read again. Saving
  over a file that's open in another tab is refused: close it
  there first. A disk image opened from a ZIP's list gets a tab beside
  the list. Up to 40 files open at once; if any can't be opened,
  the status line says which and why.

OPENING FILES BY DOUBLE-CLICKING

  Sector64 opens .d64, .d71, .d81, .d80, .d82, .g64, .nib, .nbz,
  .x64, .d2m, .t64, .tap, .crt (cartridges, not certificates),
  .p00 and .sid files from the file manager:
    - Linux: packaging/install.sh sets this up. For the download,
      INSTALL.txt has the commands. A type you already open with
      another program (VICE, say) keeps it; pick Sector64 for it
      with the file manager's "Open with".
    - Windows: run register-file-types.cmd, in the Sector64
      folder, once (again if you move the folder). It also covers
      .lnx, .lbr and .wr3, is for your Windows user only, and
      leaves types you open with another program as they are;
      "Open with" offers Sector64 for those.
      unregister-file-types.cmd undoes it.
    - Mac: not yet (see section 20).

  If Sector64 is running already, the file opens there, as a tab,
  and the window comes forward. (On Linux under Wayland a program
  can't bring itself forward: the desktop marks its window as
  wanting attention instead, or shows it, as it's set up to.) For
  a window of its own each time, untick Settings > Open files in
  the Sector64 that's running. Starting Sector64 without a file
  always opens another window, and so does
  sector64-gui --new-window <path>.

Open Recent lists the last 10 files you opened or saved, newest
first. Hover over a name to see its full path; when two files
share a name, the folder each is in is shown after it. A file
that has been moved or deleted is dropped from the list when you
pick it. "Clear list", at the bottom of the menu, empties it.

Dragging opens the file only when nothing editable is showing (the
start screen, or a read-only file such as an ARC or G64). With an
editable disk or a new archive showing, dropped files are added to
it instead (see 8). If you drop several files, each opens in a
tab. A dropped folder becomes a new
disk of its files (see "A DISK FROM A FOLDER" in 8), or, onto an
editable disk, adds them.

On Linux, drag-and-drop works only when Sector64 runs on X11; see
"Drag-and-drop on Linux (Wayland)" in section 20.

Files open in the background. A big image or archive, or one on
a slow or network drive, shows an OPENING window over the rest
with how much has been read, then "Decoding…" while it's
unpacked; Cancel stops waiting and leaves the pane as it was. (A
quick open never shows it.) If a file can't be opened, the pane
keeps what it had and the status line says why, in plain words:
a disk image that is the wrong size for its kind (it may be cut
short), a file that has been moved or deleted, a type Sector64
doesn't know. When nothing was open, the reason also shows in
the middle of the window, with an Open Another… button.

A disk or archive with no files shows its header and says so,
with how to add some. When a disk lists no files but blocks on
it are in use, its directory may be damaged: Tools > Disk Health
and Tools > Undelete (both in 10) may find what's there.

When a file opens, the first entry is selected automatically, so
if you turn the preview pane on it has something to show at once.
The folder the file came from is suggested as the output folder
if you have not set one yet.


----------------------------------------------------------------
 5. BROWSING THE LISTING
----------------------------------------------------------------

COLUMNS AND TYPE BADGES

  TYPE   A colour-coded badge for the file type:
             PRG  program        (green)
             SEQ  sequential/text (cyan)
             USR  user            (purple)
             REL  relative        (yellow)
             DEL  deleted/scratched (grey)
             DIR  a CMD subdirectory
             CBM  a 1581 partition (listed, but not
                  opened, changed, copied or deleted)
  NAME   The Commodore file name (up to 16 characters).
  BLK    Size in 254-byte disk blocks (disk images only).
  SIZE   Size in bytes.

Columns are padded to line up, so sizes and units sit in neat
columns however long the names are.

A CMD image (D1M, D2M, D4M, or a DHD hard drive) can hold several
partitions, each a disk in itself: a 1541, 1571 or 1581 disk, or a
CMD native one. It opens at its first partition. When there's more
than one, a Partition box above the files shows which one you're
looking at (its number, name and kind) and switches to another.
Print buffers, CP/M and foreign partitions are listed but can't be
opened. What you change in one partition stays in the image while
you look at another, and Save writes the whole image back. Save As
with a plain disk's name (.d64, .d71, .d81, .dnp) writes a copy of
just the partition shown, as a disk of its own; the image stays
open, with its unsaved changes. Under any other name it saves the
whole image. With unwritten changes in the Sector
Editor, Sector64 won't show another tab or open anything until
you write or revert them (files you double-click wait). Unwritten changes in the Sector Editor or
Hex Editor are dropped when you show another partition. A
hard-drive image over
32 MB opens read-only (the s64write command edits those).

A CMD disk (D2M or DNP) can have subdirectories, listed as DIR
rows. Enter or a double-click on one opens it in the pane, and the
title line ends with where you are (/TOOLS/DEEP). Backspace, or
View > Up a Directory, goes back up. While a subdirectory is open,
what you do to files happens there, as after CMD DOS's CD: adding
files (and dropping them on the window), renaming, deleting,
locking, moving, changing type, undeleting and copying with F5
in either direction. Each change is one Undo step, and Undo goes
back to the directory the change was made in. A boot menu goes
in the top directory only, where the drive loads from.

F5 copies a subdirectory row too. Onto another CMD disk it stays a
subdirectory, with everything in it (in the other pane's open
directory). Onto any other disk, or into a new archive, its files
go named by their paths (TOOLS/EDIT, cut to 16 characters), and
so they do with Convert To. s64conv --names name names them by
their own names instead.

The Disk Map, Validate / Repair, Disk Health and Convert To always
cover the whole disk, every subdirectory included; Find and Compare
Panes work on the files listed, so the open directory's. On the
command line s64ls lists files in subdirectories as DIR/NAME, and
s64extract takes that path. A subdirectory with files in it can't
be deleted, as CMD DOS won't remove one.

SORTING

  Click a column header to sort by it:
      TYPE, NAME, BLK, or SIZE.
  Click the same header again to reverse the order, and a third
  time to return to the disk's own directory order. The active
  column shows a ▲ (ascending) or ▼ (descending) marker.

  Sorting is only a view — it never changes the file on disk.
  Selection, marks, and keyboard navigation all follow what is
  shown.

FILTERING

  Type in the Filter box to show only files whose name contains
  what you typed (case-insensitive). A (matched/total) count and
  an X button appear while a filter is active; click X to clear
  it. The filter clears automatically when you open a new file.

FINDING TEXT OR BYTES INSIDE FILES

  Choose Tools > Find in Files... (or press Ctrl+F) to search
  every file in the listing (the focused pane in dual view).

  - TEXT finds words the way a C64 shows them: letters match in
    either case, whichever character set wrote them, and a space
    matches a shifted space too. Files whose names contain the
    text are listed as well. BASIC keywords are stored as tokens,
    so search for them in hex, or for the text around them.
  - HEX finds bytes, such as A9 00 8D. Spaces are optional, a $
    or 0x before a byte is allowed, and ?? matches any byte:
    A9 ?? 8D 20 D0 finds every LDA #n : STA $D020.

  Press Enter or Find. Each file with matches is listed with how
  many there are and the offsets of the first ones. Click an
  offset to see it:
  - PREVIEW selects the file and highlights the match in the hex
    preview, scrolled into view. (The preview shows a file's
    first 16 KB; the status line says when a match is beyond
    that.)
  - SECTOR EDITOR (disk images only) opens the block holding the
    match in the Sector Editor (section 11), with the cursor on
    its first byte.

  Search again after editing, or after switching panes: the
  results belong to the listing they were found in. Esc or Close
  hides the window.

SELECTING FILES

  - Click a row to select it.
  - Ctrl+click toggles extra rows into a multi-selection.
  - Shift+click selects a range from the active row.
  Multi-selected rows are all highlighted, and Extract Selected
  will write every one of them. Right-clicking a row that is
  already part of a multi-selection keeps the selection intact.

KEYBOARD NAVIGATION

  Up / Down arrows move the selection through the list in the
  order currently displayed (sorted and/or filtered).


----------------------------------------------------------------
 6. THE PREVIEW PANE (HEX / TEXT / BASIC / DIS / GFX / PIC / SID / CRT)
----------------------------------------------------------------

The preview pane is hidden by default. Click Preview in the menu
bar to show it; the item lights up while the pane is open, and
clicking it again hides the pane and returns the listing to the
full window width.

If the window is too narrow for the listing and the preview side
by side, turning the preview on widens it, up to the width of the
screen, and turning it off gives the width back. Dual Panes does
the same. A window you've resized since, a maximized one and one
that a tiling desktop sizes for you stay as they are. On Wayland,
programs aren't told where their window is, so a wide one may run
past the screen's right edge: move it left.

When shown, the pane on the right shows the bytes of the selected
file. Use the toggle in its header to switch views:

  HEX    An offset + hex + ASCII dump:
             0000: 01 08 0B 08 ...   ........
         Good for inspecting binaries and headers.

  TEXT   The bytes rendered as PETSCII text. Carriage returns
         become line breaks, printable characters show through,
         and non-text bytes show as a dot. Good for reading SEQ
         text files, DOCs, and strings embedded in programs.

  BASIC  A BASIC program listed the way LIST shows it on a C64:
             10 PRINT "{CLR}{5 DOWN}HELLO"
             20 GOTO 10
         Keywords are spelled out, line numbers are highlighted,
         and control codes inside quotes are shown by name, as
         in printed magazine listings ({CLR}, {RVS ON}, {RED},
         {5 DOWN} for five in a row). π shows as π. Codes with no
         usual name show as {$xx}.
         Five dialects are understood. The row under the
         buttons picks one:
           AUTO    guess (the default), from where the program
                   loads and the keywords it uses: BASIC 7.0
                   for programs saved on a C128, 3.5 for a
                   C16's or Plus/4's, 4.0 for a PET's, Simons'
                   BASIC when its keywords are used, otherwise
                   V2. A guess other than V2 is noted on the
                   first line, e.g. "(listed as BASIC 7.0)".
           V2      Commodore BASIC V2 (C64, VIC-20 and the
                   older PETs).
           3.5     BASIC 3.5 (C16, Plus/4: RLUM, TRAP...).
           4.0     BASIC 4.0 (PET: DLOAD, CATALOG...), with
                   the CBM-II's extra keywords for a program
                   that loads at $0003.
           7.0     the C128's BASIC 7.0 (DO, LOOP, GRAPHIC...).
           SIMONS  Simons' BASIC for the C64 (HIRES, PROC...).
         Pick one by hand when the guess is wrong, e.g. a
         BASIC 7.0 program saved in C64 mode. Keywords a
         dialect doesn't have show as {$xx} (or {$xxxx} for
         two-byte tokens). Control codes go by their C64 names
         whatever the machine; a Plus/4 or a PET does something
         else with a few of them.
         A program that ends with a SYS line and machine code
         lists the BASIC part, then says how many bytes follow.
         A file that isn't a BASIC program says so; use HEX or
         TEXT for it.

  DIS    The bytes disassembled as 6502 machine code, the way a
         machine-code monitor lists it:
             LC000:
             C000  A9 00     LDA #$00
             C002  8D 20 D0  STA EXTCOL
             C005  D0 F9     BNE LC000
         Each line is the address, the instruction's bytes, and
         the instruction. An address the code uses inside itself
         has a label (LC000, or LC000+1 for a byte inside an
         instruction) shown above its line; a KERNAL routine or
         an I/O register outside it has its usual name (CHROUT,
         EXTCOL for the border colour at $D020, SIGVOL). Where the listing starts is noted on
         the first line:
           - a program with a BASIC line such as SYS 2061
             starts at the address the SYS jumps to, so a
             machine-code program with a BASIC starter lists
             its code, not the BASIC line;
           - any other PRG starts at the address it loads to;
           - a file with no load address (SEQ, USR...) starts
             at $0000.
         Undocumented opcodes (LAX, SAX, DCP, JAM...) are marked
         with * and dimmed. Real programs do use a few, but a
         run of them usually means the bytes there are data,
         such as graphics or text, rather than code.
         The first 8192 instructions are listed.
         Save as Source (above a program's listing) saves the
         whole program as assembler source, for 64tass or for
         ACME, that builds back to the same bytes: the BASIC line
         before the code as bytes, then the code with its labels
         and names. Undocumented opcodes, absolute addresses
         below $0100 (which an assembler would shorten) and the
         like are written as bytes, with the instruction beside
         them as a comment. Text and data in the program come
         out as instructions, as in the listing, so check those
         by hand before moving code around. The file's top lines
         say how to build it.

  GFX    The bytes drawn as graphics, the way the C64's video
         chip would show them. The row under the buttons picks
         what to draw:
           SPRITES  24x21 sprites, 64 bytes each.
           CHARS    8x8 characters, 8 bytes each, 16 to a row
                    like a character set.
           HIRES    one bit per pixel: white on black.
           MULTI    multicolour: each pair of bits is one
                    double-wide pixel, in black, white and the
                    two shared colours (light red, yellow).
         A PRG's graphics are lined up with the memory it loads
         to, as the C64 sees them: sprites start on a 64-byte
         boundary and characters on an 8-byte one, so a few
         bytes may be skipped at the start. Other files start
         at their first byte. The line above the picture says
         how many there are and where they start.
         Hover over a sprite or character to see its number and
         file offset; for a PRG also the address it loads to
         and the sprite pointer (or screen code) that shows it.
         Very large files show as many as the screen can hold
         and say so.

  PIC    A picture saved by a C64 paint program, in its own
         colours, scaled to fit the pane:
           Koala Painter        multicolour, loads at $6000
           Advanced Art Studio  multicolour, loads at $2000
           Art Studio           hires, loads at $2000
           Doodle!              hires, loads at $5C00
           Drazpaint            multicolour, loads at $5800
           Amica Paint          multicolour, loads at $4000
           FLI Graph            multicolour FLI, at $3B00
           FLI Designer         multicolour FLI, at $3C00
                                (version 2: $3FF0)
           Hires Manager        hires FLI, loads at $4000
           AFLI Editor          hires FLI, loads at $4000
         Packed Koala Painter, Doodle!, Drazpaint and Amica
         Paint files are unpacked first. FLI Graph and Hires
         Manager can pack theirs too; those aren't shown, and
         the preview says so.
         An FLI picture has new colours on every line. The
         C64's video chip can't read them in time for the left
         24 pixels, which come out light grey wherever they
         aren't the background colour, here as on a C64.
         The format is worked out from the file's load address
         and size (format: AUTO). If a picture isn't recognised,
         choose its format from the menu above to show it as
         that anyway. The line above the picture names the
         format; formats that save a border colour are framed
         in it. Hover over the picture to see a pixel's
         position, its 8x8 cell, and its colour.
         To see every picture at once, choose View > Picture
         Gallery (Ctrl+G): a thumbnail of each one on the disk
         or in the archive, framed in its border colour, with
         its name and format. Click one to select it and show
         it here. The gallery finds pictures the way AUTO
         does, so a picture it misses can still be shown by
         choosing its format here.
         Text screens: with format AUTO, a file that isn't a
         picture but has the size of a text-screen dump shows
         as the C64 screen it saved, drawn with the C64 font:
           1000 bytes   the 40x25 screen codes
           2000 bytes   the screen codes, then the colours
           2002 bytes   the same, then the border and
                        background colours
         each with or without a two-byte load address before
         it (a 2002-byte file starting with a 0 byte is taken
         as having one). Without colours the text is light
         blue on blue, as a C64 starts. UPPER CASE and lower
         case switch the character set (a dump doesn't say
         which it was made in). Hover to see a cell's screen
         code and colour. Save as PETSCII writes a file that
         draws the screen when printed on a C64: put it on a
         disk as a SEQ and print it, or open it in a PETSCII
         viewer.

  SID    A SID music file's header (PSID or RSID, versions 1
         to 4): the title, author and release; how many songs
         and which plays first; where it loads, its init and
         play addresses; whether each song is timed by the
         screen refresh or a CIA timer; and, from version 2,
         PAL or NTSC, the SID chip it was written for, and any
         second or third SID. A .sid file opens on its own
         (File > Open) as a listing of one tune, and SID files
         inside archives or on disks show here too. DIS lists a
         SID file's player from its init routine. A tune saved
         as a plain PRG has no header, so SID can't describe it.

  CRT    A CRT cartridge image (select the first row of an
         opened .crt): its name; the machine it's for; the
         hardware, the kind of cartridge board, which decides
         how it switches banks (a plain 8K or 16K cartridge,
         Ocean, Magic Desk, EasyFlash, Action Replay and some
         ninety more); for a C64 cartridge, how it's mapped in
         (8K game, 16K game or Ultimax, from its EXROM and GAME
         lines); and every chip in it, with its bank number,
         load address and size. The rows after the first are
         those chips: extract one for that ROM bank's bytes, or
         look at it with HEX or DIS.

The pane sizes itself: wide enough for a whole hex line, or for
40 columns of text, BASIC, disassembly, graphics, pictures, SID or CRT details (a C64 screen's width), whichever
mode is on. Long BASIC lines wrap at any character, as they do on
a C64 screen.
If the window is too narrow for that and the listing, the pane
gives way first, down to about 20 characters; hex lines and
disassembly then scroll sideways instead of wrapping, and the
HEX / TEXT / ... buttons move under the title. If the window is narrower
still, the listing shortens long names, then hides the BLK /
PACKED column, then the SIZE column, so text never overlaps.
Widen the window to bring them back. Files that cannot be decoded (an unsupported archive member) show the
reason here instead of bytes.


----------------------------------------------------------------
 7. EXTRACTING FILES
----------------------------------------------------------------

First set where extracted files should go: click the Output:
button at the bottom and pick a folder. (It is pre-filled with
the folder your file came from, and it is remembered between
runs.)

Then extract:

  - One file:   select it and choose File > Extract Selected,
                press Enter, or double-click the row.
  - Several:    Ctrl/Shift-click to mark them (Ctrl+A marks
                every file listed), then File > Extract
                Selected.
  - Everything: File > Extract All.
  - As text:    File > Extract as Text saves the selected
                file(s) as NAME.txt, converted from PETSCII to
                readable text (for a SEQ of text, say). Codes
                with no text form show as {$xx}.
  - From the right-click menu on a row: Extract.

Each file is written into the output folder under a safe version
of its Commodore name. A file already there is never replaced: if
the name is taken by a different file, the new one gets " (2)"
after it (before an ending such as .d64 or .prg), then " (3)"
and so on. The status line and a toast
report how many files were written (and how many were skipped, if
any could not be decoded).

GEOS VLIR files (most GEOS applications, fonts and documents)
keep their data in separate records. They are listed at their
whole size and extract as NAME.cvt, the CVT ("ConVerT") file
GEOS users move files around in, with every record and the
file's icon and description. Tools such as VICE's c1541
(geoswrite) and GEOS's own Convert put a CVT back on a disk.

EXPORTING THE DIRECTORY

File > Export Directory ▸ saves the open disk's directory as a
C64 lists it after LOAD"$",8 and LIST: the header in reverse,
each file's blocks, name and type, and the blocks free.
  - Picture (PNG)…: a picture of the C64 screen, light blue on
    blue in the C64 font, ending with READY., ready to share.
  - PETSCII File…: the bytes the drive sends and the C64 prints,
    reverse-video codes included, for a PETSCII editor (or to
    put on a disk as a SEQ).
  - Text…: the same as plain text, graphics as {$xx}.
On a CMD disk it's the open subdirectory's listing.


----------------------------------------------------------------
 8. EDITING A DISK IMAGE
----------------------------------------------------------------

For the writable sector formats (.d64, .d71, .d81, .d80, .d82,
.x64) Sector64 is a
full editor. Changes are made in memory; the title shows
"•modified" until you save.

CREATING A NEW DISK

  File > New ▸ > Disk Image… (or press Ctrl+N) opens the New
  Disk dialog:
      Disk name   up to 16 characters
      ID          two characters, shown after the name
      Format      D64 (1541, 664 blocks free), D64/40 (40
                  tracks; see below), D71 (1571, 1328), D81
                  (1581, 3160), D80 (8050, 2052) or D82 (8250,
                  4133)
  Click Create or press Enter; Esc or Cancel closes it. A freshly
  formatted, empty image is created (unsaved). Use Save As… to
  write it to a file.

  A stock 1541 formats 35 tracks, but most drives can step to 40,
  and SpeedDOS and DolphinDOS format 40 and use tracks 36 to 40
  for files. Each keeps those tracks' BAM in a different place, so
  D64/40 comes three ways:
      SpeedDOS    749 blocks free; the BAM for 36-40 where
                  SpeedDOS keeps it
      Dolphin     749 blocks free; where DolphinDOS keeps it
      stock       664 blocks free; 36-40 are outside the BAM,
                  as a stock 1541 (or VICE) formats 40 tracks
  When Sector64 opens a 40- or 42-track D64 it looks at the BAM to
  tell which DOS made it, and files written to it then use tracks
  36 to 40 the same way. A disk whose tracks 36-40 are all full no
  longer shows which DOS made it, and opens as stock: nothing is
  lost, but new files stay on tracks 1-35. No DOS has BAM room for
  tracks 41 and 42 of a 42-track D64: Sector64 opens one and keeps
  what's there, but never writes files to them.

A DISK FROM A FOLDER

  File > New ▸ > Disk from Folder…, or dropping a folder on the
  window with nothing editable showing, makes a new disk of the
  folder's files: in name order, each named and typed as Add
  Files does it (below), the disk named after the folder. It's a
  D64, or a D81 when they don't fit on one. Folders inside it,
  and names starting with a dot, are left out. It's unsaved; Save
  As… keeps it. Dropped on an open disk, a folder adds its files.
  For a disk built the same way every time (names, types, order,
  separators, a boot menu), see s64write build in CLI.md.

ADDING FILES

  With a disk open, either:
    - Drag host files onto the window (on Linux this needs X11;
      see section 20), or
    - File > Add Files ▸ > Add Files… and pick one or more
      files (Ctrl-click or Shift-click to pick several).
  Each file's name says what it becomes:
    - game.prg, notes.seq, x.usr, old.del: that type, named
      GAME, NOTES… (the name without its extension).
    - readme.txt: a SEQ, with the text converted to PETSCII as
      C64 text files keep it (lower and upper case, line breaks
      as RETURN), named README.
    - PC64 files (.P00, .S00, .U00, .D00): the name stored
      inside the file, and the type its extension's letter
      gives. An .R00 becomes a REL file, with the record length
      stored in it and side sectors built for the disk.
    - A GEOS .cvt file (what extracting a GEOS file gives): a
      GEOS file again, with its icon, description and every
      record, named as inside it. It needs a GEOS disk.
    - Anything else: the type picked under "other files as"
      in File > Add Files ▸ (prg, seq or usr), keeping its whole
      name, so a file extracted as GAME V1.2 comes back as
      GAME V1.2.
  Names are uppercased and cut to 16 characters. A bare .rel
  file can't be added, since it doesn't say its record length.
  Everything
  added at once is one
  undo step, and a toast says what was added and anything that
  couldn't be.

RENAMING

  Select a file and press F2, or use Edit > Rename, or the
  right-click Rename. Edit the name in place:
      Enter  commits the new name.
      Esc    (or clicking away) cancels.

EDITING THE DIRECTORY

  These are in the Edit menu, and each is one undo step.
    Move Up / Move Down (Alt+Up / Alt+Down)
        Move the selected file one place in the directory, the
        order a C64 lists it in. The list has to be in directory
        order: if you've sorted it by a column, click that
        column until the sort arrow goes.
    Add Separator
        Add a "----------------" line after the selected file
        (or at the top). It's a DEL entry of 0 blocks that owns
        no blocks on the disk, the usual way to divide a
        directory into sections. Rename it (F2) to change its
        text; delete it like a file.
    Type and Address…
        Change the selected file's type (PRG, SEQ, USR or DEL)
        and its load address, its first two bytes (where a PRG
        loads; $0801 is BASIC's). Type the address as $C000,
        0xC000 or 49152. Works on a new archive too; REL files
        can't change type, since their side sectors would be
        lost.
    Add Boot Menu
        Add MENU, first on the disk (so LOAD"*",8,1 or an
        autostart picks it): a BASIC program that lists the
        disk's programs, numbered (two columns past 20, up to
        40), and loads the one you type the number of. It types
        LOAD"NAME",8,1 for you, then RUN, or SYS to the load
        address for a program that doesn't load where BASIC
        does, and loads from the drive it was loaded from.
        Rename an existing MENU first; Undo takes it back off.
    Name Characters…
        Edit the selected name a character at a time, with every
        printable PETSCII character to click in, graphics
        included, for directory art. Click a cell to move the
        cursor; typing, the arrows, Backspace and Delete work too
        (Delete edits the name, not the disk). Enter or OK writes
        it, Esc or Cancel doesn't. The characters are drawn as
        the C64's upper-case and graphics set shows them. Names
        with graphics show their glyphs in the listing too.
    Lock / Unlock (Ctrl+Shift+L)
        Lock the selected files, so the drive won't scratch
        them; the listing shows them with <. If they're all
        locked already, this unlocks them.
    Disk Name and ID…
        Change the name and two-character ID in the
        directory's header line.
  Move Up and Move Down also reorder a new archive's files.
  Copying a separator to another disk (F5, or Copy Missing in
  Compare) adds it there as a separator.

DELETING (SCRATCHING)

  Select one or more files and press Delete, or use Edit >
  Delete, or the right-click Delete. Edit > Select All (Ctrl+A)
  marks every file the listing shows, so with a filter typed it
  marks just the files that match. For a disk this scratches
  the file and frees its blocks.

SAVING

  File > Save (Ctrl+S) writes back to the file you opened.
  File > Save As… writes to a new file (and lets you choose the
  format/name). For a new archive, Save As… is how you save it
  (see 9). The title drops the "•modified" mark once saved.

UNDO AND REDO

  Edit > Undo (Ctrl+Z) steps back through your edits to a disk or
  a new archive: adds, renames and deletes, up to the last 32.
  Edit > Redo (Ctrl+Y, or Ctrl+Shift+Z) puts them back. Hover over
  either menu item to see which edit it would undo or redo; the
  status line says what was undone.

  Making a new edit after undoing clears the redo history.
  Opening another file or starting a new disk or archive clears
  both. Undo works across a save: undoing past it marks the disk
  "•modified" again, since it no longer matches the file, and
  redoing back to the saved state clears the mark.

  While you are typing in a text field (the filter box or a
  rename), Ctrl+Z undoes the typing instead.

THE UNSAVED-CHANGES GUARD

  Opening a file, or making a new disk or archive, never replaces
  what's open: it gets a tab of its own (see 4). If a disk has
  unsaved edits, or a new archive has files that aren't saved, and
  you close its tab or the window, Sector64 asks first:
      Save first   — saves, then continues. A new archive asks
                     where to save it, as Save As… does.
      Discard      — throws the edits away and continues.
      Cancel       — stays where you are.
  Closing the window is held until you answer, and asks about
  every tab with unsaved changes at once, by name. A new archive's
  title says "(unsaved)" or "(saved)"; undoing back to what was
  saved counts as saved.


----------------------------------------------------------------
 9. BUILDING AN ARCHIVE
----------------------------------------------------------------

  1. File > New ▸ > Empty Archive.
  2. Add files by dragging them in (on Linux this needs X11; see
     section 20), or File > Add Files ▸.
  3. File > Save As… and choose a container format by
     the extension you type:
         .t64   tape image
         .lnx   Lynx
         .lbr   Library
         .p00   PC64 (exactly one file per .p00; .r00 for a
                REL file, which keeps its record length)

The staging list shows the files you have added and their sizes
before you save. A GEOS file goes in as its CVT, which comes back
onto a GEOS disk whole. A REL file keeps its record length in an
.lnx (or a .r00); a .t64 or .lbr can't say it, so Sector64 asks
for one of those instead.

CONVERTING TO ANOTHER FORMAT

  File > Convert To ▸ writes everything in the pane (unsaved
  edits included) to a new file of another format: a D64, G64, D71,
  D81, D80 or D82 disk, a T64, LNX or LBR archive, or a TAP
  tape. Pick the format, then where to save it. The pane itself doesn't change.
    - Disk to disk keeps each entry exactly: names, types,
      locks, separator lines, and the disk's name and ID.
    - An archive made into a disk is named after the archive.
    - A G64 holds the tracks as a 1541 writes them, for an
      emulator or for nibwrite (Write to Drive). A 1541 disk is
      written whole: tracks 36-40 too, and the bad sectors in a
      D64's error table stay bad, so a copy of a protected disk
      can still pass its check. Other disks and archives go onto
      a new 35-track disk first. A disk opened from a G64 or NIB
      can't be made into one: only its sectors were read, and
      its copy protection would be lost.
    - Separators are left out of an archive. A T64 stores
      every file as PRG; use LNX or LBR to keep SEQ and USR. A
      program that reaches the end of memory ($FFFF) can't go
      in a T64.
    - A TAP holds the programs the way a C64 saves them to
      tape, for TAPuino, a real datasette or an emulator. Only
      PRG files go on it. It loads at the C64's own tape speed:
      there's no turbo loader.
    - Disk to disk, REL files come along, with new side
      sectors. So do REL files from an LNX (or an .R00), which
      says how long their records are.
    - A GEOS disk becomes a GEOS disk (D64, D71 or D81), so
      its GEOS files come along whole, with the files on its
      border. GEOS doesn't use an 8050 or 8250, so a D80 or
      D82 leaves them out.
    - Into an archive, GEOS files go as their CVTs, and REL
      files into an LNX, which keeps their record length.
    - The files in a CMD disk's subdirectories come along named
      by their paths (TOOLS/EDIT), the whole disk's wherever
      the pane is.
    - Left out, with the toast naming them and saying why:
      GEOS files on a disk that isn't GEOS, REL files going
      into a T64 or LBR, and anything that doesn't fit.
  The command-line tool s64conv does the same (see CLI.md).

SEARCHING A WHOLE COLLECTION

  Tools > Collection… keeps a catalog of a folder of disk images
  and archives, and the folders in it: the name, type and size of
  every file inside them. Choose the folder once; after that,
  Update reads only the images that are new or changed. Nothing in
  the folder is ever changed.
    Search         Type part of a name: a file's, a disk's or an
                   image's. * and ? stand for any characters and
                   any one (then it's the whole name).
    Same disks     Images that hold the same files, whatever their
                   format.
    Same files     Files there's more than one of, by what's in
                   them and not by name, the biggest waste first.
    Can't be read  Images that are damaged, with why.
  Double-click a line (or choose it and press Open) to open its
  image with that file selected.
  The catalog works with the collection's drive unplugged; only
  Update and Open need it. If the folder is missing or empty,
  Update says so and forgets nothing. Choosing another folder
  replaces the catalog once that folder has been read.
  The command-line tool s64cat does the same for scripts, with as
  many catalogs as you like (see CLI.md). To search inside files,
  use s64find.

EXPORTING FOR SD2IEC, PI1541 OR KUNG FU FLASH

  File > Export for a Device… copies a folder of disk images to an
  SD card (or a folder to copy to one later) for a device that
  plays them on a C64.
    - Images the device takes are copied as they are. Anything
      else Sector64 opens is made into a D64, or a D81 when its
      files don't fit one. A G64 made into a D64 keeps its
      sectors only, so a copy-protected disk may not work.
    - Files in a ZIP are taken out of it.
    - Names are shortened where the device can't show long ones,
      keeping which disk or side it is.
    - For a Pi1541 everything goes in the card's 1541 folder.
    - A file browser, such as FB64 or CBM-Browser, can be copied
      too, so LOAD"*",8 loads it. Sector64 doesn't come with one.
      Kung Fu Flash has its own.
    - Files already there and the same are passed over, so
      exporting again brings the card up to date. Ones that differ
      are left alone unless you tick Replace. Nothing on the card
      is ever deleted.
    - Two files that would get the same name are told apart by
      _2, _3 and so on, in name order. If you add a file that
      sorts before them, the numbers can move along, so look at
      the list before ticking Replace.
  The list says what was left out or changed, and why. Closing the
  window doesn't stop the export; Stop does, and so does
  quitting Sector64, once the file being copied is finished.

MAKING A CARTRIDGE

  File > Make Cartridge… turns the selected program into a CRT, a
  cartridge that starts it when the C64 is switched on: for an
  emulator, a flash cartridge or an EPROM. The status line says
  whether it's an 8K or a 16K one, and how it starts.
    - A BASIC program has to fit in 8K (about 8,000 bytes),
      because a 16K cartridge covers the C64's BASIC. One for
      another machine (a VIC-20, say) is refused.
    - Machine code is started where it loads. A program that
      begins with a SYS line can be up to about 16,000 bytes.
    - It has to load between $0400 and $7FFF, or $C000 and
      $CFFF. The cartridge stays at $8000, so the program has
      less memory than usual.
    - A program that loads more files still needs its disk.
  If the code doesn't start where it loads, s64conv --start says
  where (see CLI.md).

  File > Make EasyFlash… puts many programs in one EasyFlash
  cartridge, up to 1 MB: the marked ones, or all of them when none
  are marked. It starts with a menu:
    - The cursor keys or a joystick in port 2 pick a program;
      left and right turn the page.
    - RETURN or the fire button starts it.
    - A letter goes to the next name that begins with it.
    - RUN/STOP leaves for BASIC. So does holding it, or the
      Commodore key, as you switch the C64 on.
  The cartridge steps aside when a program starts, so the program
  has all its usual memory and can be bigger than in a plain
  cartridge. One that loads more files looks for them on drive 8.
  Programs that load below $0400 or start under the C64's ROMs
  can't go in; the status line names them. The menu lists 255 at
  most. s64conv --easyflash makes one from several disks.
  It's for an emulator or a real EasyFlash, which you write with
  EasyProg, or a cartridge that takes EasyFlash CRTs.


----------------------------------------------------------------
 10. VALIDATING AND REPAIRING A DISK
----------------------------------------------------------------

Choose Tools > Validate / Repair (or press Ctrl+L) to check an
open disk: every file's chain of blocks, the directory, and the
BAM (the disk's list of free blocks). A window shows the result:

    green     the disk checks out
    red (⚠)   problems were found

If anything can be fixed, it's listed with a checkbox for each
fix. Tick the ones you want and click Repair. Nothing is changed
until you do, and the file on your computer isn't changed until
you save. One Undo (Ctrl+Z) takes the whole repair back. The disk
is checked again afterwards, so you can see what's left.

The fixes are:

    Mark blocks in use      blocks a file uses that the BAM has
                            as free, so the next file written
                            could overwrite them
    Free unused blocks      blocks the BAM has as used, but no
                            file uses
    Correct free counts     when a track's count of free blocks
                            doesn't match its list
    Keep the first N        a file whose chain breaks, loops or
    blocks                  runs into the directory: the part
                            that can be read is kept
    Copy shared blocks      a file that runs into another file's
                            blocks gets its own copy of them
    Write side sectors      a REL file whose side sectors (the
    again                   list a drive finds records by) are
                            damaged or lost, or don't match its
                            data: they're made new, and no
                            record changes
    Link blocks back in     a REL file whose chain breaks, ends
                            early or runs into another file,
                            where the side sectors still list
                            the rest: the chain is joined up
                            again from that list
    Keep whole records      a REL file with chain and side
                            sectors both broken: it ends at the
                            last whole record that can be read
    End or empty records    a GEOS file (VLIR) with broken
                            records: each ends at its last
                            readable block, or is emptied when
                            none can be read; the other records,
                            icon and description stay
    Remove an entry         a file that starts off the disk, or
                            was never closed (shown with a *)
    End the directory       when the directory's own chain is
                            broken: the entries before the break
                            are kept

Fixes that could lose something start unticked: removing a file
that was never closed, separating two names for the same file,
and freeing blocks when they may be the rest of a damaged file.
Untick Free unused blocks for copy-protected disks, which can
hide data there. A REL or GEOS file is only offered for removal
when nothing can be made of it: no data, a record length that's
lost everywhere, a GEOS index off the disk, or no room for new
side sectors. C128 boot sectors and GEOS disks with files on the
border never have blocks freed that might still be needed, and
lines of directory art are left alone. On a CMD disk, the files in
subdirectories are checked and repaired like the others.

The same repair runs from the command line, for scripts or many
disks at once: s64val --repair (see CLI.md).

Work on a copy of a disk you can't replace: if a file matters,
extract what you can from it before repairing.

DISK HEALTH

Tools > Disk Health… looks at what a validate doesn't, the
things you want to know about an old disk dump. It works on any
disk you can open, G64, NIB and D2M included (what it says of a
G64 goes for a NIB too):

    Read errors      blocks the drive couldn't read, from the
                     error table some D64s carry after the
                     disk, with the error (20 to 29) and the
                     file each one is in. A G64's sectors that
                     don't decode count, and they're found as
                     VICE finds them.
    Tracks 36-40     on a 40- or 42-track disk: data there, and
                     whether a file or the BAM knows of it.
                     On a G64: anything written on tracks
                     36 to 42, and how many sectors there
                     read, which the disk made from it
                     can't hold
    Sectors held     on a G64: a sector a track holds more
      twice          than once. The first copy is the one
                     read; a loader can read another.
    Half tracks      on a G64: anything between two tracks
    Lost blocks      marked used, but no file has them
    Interleave       how far apart each file's blocks are,
                     next to the drive's own spacing (10 on a
                     1541). Sector64 lays out the files it
                     writes as the drive does; files from
                     version 1.0.18 and before show here.
    DOS type         the header's, next to the drive's own
    Block counts     files longer or shorter than the
                     directory says

At the top it lists signs of copy protection: read errors no
file explains, data hidden on tracks 36-40 or in lost blocks, an
unusual DOS type. They're signs, not proof: damage can look the
same. The command line has the same report: s64val --health.

IDENTIFY

Tools > Identify… shows the open file's checksums (CRC-32, MD5 and
SHA-1), and tells you what it is if it's a dump other people know.
For that it needs a DAT file: a list of known dumps with their
checksums, such as the ones TOSEC publishes. Sector64 doesn't come
with one or fetch one; download it yourself, then click Choose
File…, or Choose Folder… to look in every DAT in a folder. It's
remembered until you click Forget.

A match means the file is the same, byte for byte, as the one
listed. "Not in the DAT" means only that: a disk that has been
saved to once, even a high score, no longer matches. In a ZIP, each
file is looked up. It looks at the file on disk, so changes you
haven't saved don't count. For a whole collection: s64val --dat
(see CLI.md).

Close or Esc hides the window.


RE-LAYING A DISK

Tools > Re-lay Disk writes every file on the disk again, in
directory order, laid out as the drive lays out a new file. Years
of saving and scratching leave a file's blocks scattered over the
disk, and some tools write a file's blocks one after another.
Afterwards each file sits together near the directory, its blocks
the drive's own distance apart (10 sectors on a 1541), as the
drive itself would have written them. On a stock 1541 this
hardly changes how long a file takes to load: the C64's slow
transfer of each block sets that, about 0.6 seconds a block. It
matters more to fast loaders and copiers.

Only the files and the directory move. The disk's name and ID,
blocks no file has (a loader or copy protection may keep data
there), tracks 36-40 and the error table stay as they were. So
does a file hidden on the directory track, where a drive never
puts one: the status line says how many stayed.

A CMD native disk (D2M or DNP) is re-laid whole, wherever the pane
is: its files packed from the start of the disk, as a CMD drive
fills one, and each subdirectory made again with its files written
into it, in its own order. Files keep their dates.

It's one step of Undo, and the disk isn't saved until you save
it. Scratched files can't be undeleted once you've saved it,
since their old blocks may now hold other files.

It won't re-lay a disk that needs repairing first (Validate /
Repair says what's wrong), a 1581 disk with a partition, or one
with a file that reads the header, BAM or
directory as its own data (a loader's trick that re-laying would
break); the status line says which. The command line has the same: s64val --relay.


UNDELETING FILES

Choose Tools > Undelete… to see the files that were scratched
(deleted) but that the directory still remembers. Scratching a
file frees its blocks but leaves its name, first block and size
in the directory, so until another file is written over those
blocks, it can come back.

  - Each scratched file is listed with its size, and either an
    Undelete button or why it's lost (a block that's in use
    again, or belongs to another file now).
  - Scratching erases the file's type, so choose what it comes
    back as above the list: PRG (the usual), SEQ or USR.
  - Undelete marks its blocks used again and gives it back its
    slot; Undo scratches it again. Save to keep it.
  - A GEOS file comes back whole, with its info block and all its
    records, or not at all. Choose USR for it.

The sooner you undelete, the better: any file you add can take
the freed blocks. s64write's deleted and undelete commands do
the same from the command line.


----------------------------------------------------------------
 11. THE DISK MAP AND SECTOR EDITOR
----------------------------------------------------------------

Choose View > Disk Map (or press Ctrl+M) to see every
block of the open disk in one picture: a column per track, a row
per sector, each cell coloured by what is stored there. It works
for every disk image, including read-only ones (G64, D2M,
Zip-Code sets).

    green / teal /     a file's blocks, in its type colour
    purple / yellow    (PRG / SEQ / USR / REL), as in the listing
    white              the file selected in the listing
    lavender           the DOS: header, BAM and directory
    dark               free
    amber              allocated in the BAM, but no file uses it
    red                a conflict: a file's block that the BAM
                       marks free (the next file written could
                       overwrite it), or a block two files share

Hover over a block to see its track and sector, and which file
it belongs to ("block 4 of 12"). The rest of that file's blocks
are outlined, so you can see how it is spread across the disk.
Click a block to select its file in the listing; double-click it
to open it in the Sector Editor.

The line under the title totals each kind. Its free count
includes the directory track, which the header's "blocks free"
figure leaves out, so the two can differ.

If a file's block links are broken (a link off the disk, or a
chain that loops), the map shows as much as it could follow and
lists the problem above the grid. Validate / Repair (section 10)
can end the chain there.

Amber blocks aren't always damage: some copy-protected disks and
boot loaders keep data where the directory doesn't point. GEOS
disks are understood: VLIR records and info blocks belong to
their file. The map is rebuilt after every edit, undo and redo.
Esc or Close hides it.

EDITING THE BAM

The BAM is the disk's record of which blocks are in use. To
change it by hand, tick Edit BAM above the map (an editable disk:
D64, D71, D81, D80, D82 or CMD-native D2M). Then a click on a
block marks it used if it was free, or free if it was used, and
the block's track count is kept in step. Each click is one step
of Undo. Right-clicking a block does the same from a menu (Mark
Used in BAM / Mark Free in BAM), with Open in Sector Editor, with
or without Edit BAM ticked.

Marking an amber block free gives its space back; marking a free
block used keeps new files off it (say, for data a loader reads
from there). The header, BAM and directory blocks always stay
used, and tracks the BAM doesn't cover (36-40 on a D64) can't be
changed. Freeing a block a file still uses turns it red: the
status line warns that a new file could overwrite it. Validate /
Repair puts the BAM back in step with the files.

THE SECTOR EDITOR

Choose Tools > Sector Editor (or press Ctrl+E), or double-click a
block in the disk map, to see one block (256 bytes) in hex, 16
bytes to a line, with the bytes as PETSCII text on the right.

- Track and Sector pick a block (drag or type in them). Prev and
  Next (or PgUp / PgDn) step through the disk block by block.
- Above the grid it says what the block is (the DOS's, a file's
  "block 4 of 12", or free) and where its first two bytes link:
  the next block of the chain, or "last block" and how many of
  its bytes are used. Bytes 0-1 are shown in lavender.
- Follow link goes to the next block of the chain, so you can
  walk a file or the directory block by block; Back returns.
  Selected file jumps to the first block of the file selected in
  the listing.

To change bytes, click one in the grid, then type:
- In the hex part, type hex digits: two to a byte, and the cursor
  moves on.
- In the text part, type text: each character becomes one byte,
  as the C64 shows it in its upper-case set (a and A both put in
  $41), and the cursor moves on. Characters the C64 doesn't have
  are skipped; Backspace moves back a byte.
The cursor's column (hex or text) has the brighter box. The arrow
keys move the cursor; Home and End go to the start and end of a
line. Changed bytes are shown in amber and nothing
is written yet. Write puts them on the disk as one edit, which
Undo takes back; Revert forgets them. Until you do one or the
other, the other blocks can't be opened. If something else has
changed the block meanwhile (adding a file changes the BAM, say),
Write refuses rather than put the old bytes back: Revert, then
make the change again. As with every edit, the
disk file itself only changes when you Save.

Find looks through the whole disk, block by block in disk order,
from just after the cursor, and goes to the next match, with the
cursor on its first byte and the match shown in green; press Find
next (or Enter in the box) again for the one after. TEXT matches
letters in either case, whichever character set wrote them; HEX
takes bytes such as A9 00 8D, with ?? for any byte. A match can
run on into the next block. After the last block it goes on from
the first, and says so. Back returns to where you were.

The editor shows the disk in the focused pane. Read-only disks
(G64, large hard-drive images, Zip-Code sets) can be viewed but not
changed. Esc or Close hides the window.

Take care: the editor changes exactly the bytes you type, with no
checks. Wrong links or BAM bytes can break files; Validate /
Repair (section 10) finds most such damage.

THE HEX EDITOR

The sector editor works on one block at a time. To edit a whole
file's bytes, select it and choose Tools > Hex Editor (Ctrl+H),
or right-click it and choose Hex Editor. It works on any file a
pane lists, on a disk or in an archive.

The window shows the file 16 bytes a row: the offset, the bytes
in hex and the same bytes as C64 text. Click a byte in the hex
to type hex digits, or in the text to type characters; Tab
switches between them. Arrows, PgUp/PgDn, Home/End (the row)
and Ctrl+Home/End (the file) move. Changed bytes are orange.

  - Insert (or the Insert button) puts a zero byte in at the
    cursor; Delete takes out the byte at the cursor, Backspace
    the one before it. The bytes after move along.
  - The cell after the last byte (shown as ··) is where typing
    adds bytes to the end.
  - Undo and Redo (Ctrl+Z and Ctrl+Y while the grid has the
    keyboard) step through the edits made in the window.
  - Go to takes an offset ($1F for hex, or 31). For a PRG, @ and
    a C64 address (@$0810) goes to the byte loaded there, and the
    line under the grid gives the cursor's address. A PRG's first
    two bytes, its load address, are light blue.

Write puts the bytes back into the file: on a disk, in its own
directory entry, keeping its name, type and place in the
directory. When it needs as many blocks as before, it uses the
same blocks; otherwise its blocks are freed and new ones laid
out as the drive would. The main Undo (Ctrl+Z in the list) takes
a Write back, and Save writes the disk file as usual. Revert
forgets the edits made since the file was opened or written.

Closing the window keeps unwritten edits for when you open it
again; another file can't be opened in it until you write or
revert them. Write is greyed out for a read-only pane (copy the
file to a disk or new archive first), and refuses a locked file
(unlock it first), REL files (their records) and GEOS files
(their info block and records).


----------------------------------------------------------------
 12. COPYING BETWEEN DISKS
----------------------------------------------------------------

Files are copied between two disks with two panes side by side
(section 13 has the details):

  1. Choose View > Dual Panes (or press Ctrl+K).
  2. Click the right pane (or press Tab) and open the disk to
     copy to with File > Open (a D64, D71, D81 or CMD-native
     D2M), or make a blank one with File > New.
  3. Click the left pane and open the disk or archive to copy
     from.
  4. Select the files to copy (Ctrl-click or Shift-click for
     several, Ctrl+A for all) and press F5.

The pane you copy from can show any disk or archive, read-only
ones included (G64, D2M, Zip-Code, T64, ARC...), so this is also
how you put files from an archive onto a disk. Open other files
in that pane, each in its own tab, to gather files from several
sources onto one disk. To copy the other way, focus the other
pane and press F5 there.

Copies keep each file's name exactly, its type and its lock
flag. A REL file gets new side sectors on the disk it goes to,
so its records read as before. A GEOS file comes with its info
block (its icon and description) and, for a VLIR file, every
record.

Files that can't be copied are skipped, and the status line
says why:
  - a file of the same name is already on the disk
  - the disk is full
  - a GEOS file going onto a disk that isn't a GEOS disk: only
    GEOS knows the file's records are in use, and validating
    such a disk would free them (into a new archive, a VLIR
    file goes as its CVT)
  - a REL file too big for the disk's side sectors: a 1541,
    1571 or 8050 disk allows 720 blocks of records
  - a REL file in an archive that doesn't say how long its
    records are (an LNX or an .R00 does, so those copy)

Each pane has its own Undo, so Ctrl+Z in the pane a copy went
into takes it back off. Save that pane's disk with Ctrl+S or
File > Save As. Quitting with unsaved changes in either pane
asks first.

(Earlier versions had a separate Copy window for this; Dual
Panes does everything it did, and Ctrl+K now opens it.)


----------------------------------------------------------------
 13. TWO DISKS SIDE BY SIDE
----------------------------------------------------------------

Choose View > Dual Panes (Ctrl+K) to split the window into two
panes, each with its own disk or archive, like a two-panel file
commander. Choose it again to go back to one pane. Sector64
remembers which you used last.

  +----------------------------------------------------------+
  | [=] SECTOR64  File | Edit | View | Tools | Help         |
  | [Open][Save][New] [Extract] [Preview][Panes]             |
  +----------------------------------------------------------+
  |#Disk 0 "GAMES" 1A       #| Disk 0 "BLANK" 01             |
  |#Filter: [             ] #| Filter: [                   ] |
  |#PRG   HELLO     689 B   #| PRG   README    410 B         |
  |#PRG   GAME     8503 B   #|                               |
  +----------------------------------------------------------+
     ^ focused pane (bright frame)   ^ other pane

One pane has the focus, shown by its bright frame and bright
selection. The menus, the keyboard shortcuts, the preview pane,
the disk map, the Open: line and Run in VICE all work on the
focused pane. Click anywhere in the other pane, or press Tab, to
move the focus there. Each pane keeps its own selection, sort,
filter and undo history.

To open a file in a pane, focus it and use File > Open (Ctrl+O)
or Open Recent. An empty pane shows the recent files, so you can
click one there. Files dropped on a pane go to that pane. You
can also start with two files open side by side:

    sector64-gui games.d64 blank.d64

With three files or more, each opens in a tab of one pane. Each
pane has its own tabs, and Ctrl+Tab goes through the focused
one's.

COPYING BETWEEN THE PANES

Select files in the focused pane (Ctrl-click or Shift-click for
several) and press F5, or choose Edit > Copy to Other Pane, or
right-click a file and choose Copy to Other Pane. They are
copied into the other pane's disk or new archive, the same way
as section 12 describes: exact names, types and lock
flags, REL and GEOS files whole, and name clashes skipped. The other pane
needs an editable disk (D64, D71, D81 or CMD-native D2M) or a
new archive. To undo a copy, focus the pane it went into and
press Ctrl+Z.

COMPARING THE PANES

Choose Tools > Compare Panes (Ctrl+D) to see how the two panes'
files compare. It works on any two listings: two disks, or a disk
and an archive. Files are matched by name, and each row says
whether the file is:

    =   the same on both sides (byte for byte, same type)
    *   different: the byte where they first differ, and the
        types if those differ (e.g. PRG / SEQ)
    <   only in the left pane
    >   only in the right pane
    ?   unreadable on one side, so it can't be compared

The summary line counts each kind, or says the two are identical.
Only the differences are listed unless you tick Show same. Click
a row to select that file in both panes, ready to preview it or
copy it across with F5. The window follows your edits as you
make them. Esc or Close hides it. If Preview has hidden a pane,
opening Compare brings it back.

A file whose bytes differ has a Bytes button. It shows the two
files side by side below the list, 16 bytes a row in hex: the
left file, then the right, with each byte that differs on a red
fill (a byte only one file has shows as a red gap on the other
side). Matching rows next to a difference are kept for context;
longer matching stretches are left out as a "… matching bytes"
line. Offsets count from the file's first byte, so a PRG's load
address is bytes 0 and 1. Click Bytes again, or Hide Bytes, to
close it. `s64cmp --bytes` prints the same view.

Copy Missing to Right copies every file that's only on the left
into the right pane, and Copy Missing to Left does the reverse.
The number in brackets is how many files are missing. They copy
like F5 does, so the pane receiving them needs an editable disk
or a new archive, and files that can't be copied are skipped and
named in the status line. Files that differ are left alone. To
undo the copy, focus the pane it went into and press Ctrl+Z.

The preview pane and the second pane take turns. Turning
Preview on hides the pane that isn't focused, and the preview
shows the focused pane's selection. Choosing Dual Panes again
brings the other pane back and hides the preview.

When you quit, Sector64 asks about unsaved changes in either
pane, in all their tabs. Turning Dual Panes off (or Preview on) hides the other
pane but keeps its disks open, unsaved changes included, for when
you turn Dual Panes back on.

It also asks about changes you've typed in the Sector Editor or the
Hex Editor and not written. Save first writes them to their disk
and saves it. If one can't be written (the file is locked, say),
nothing is saved, Sector64 stays open and the status line says why.


----------------------------------------------------------------
 14. RUNNING IN VICE
----------------------------------------------------------------

Choose Tools > Run in VICE (or press Ctrl+R) to try a
program in the VICE emulator, which you install separately
(vice-emu.sourceforge.io, or your Linux distribution's "vice"
package).

  - With a disk open, VICE starts with that disk in drive 8 and
    loads the selected program, or the disk's first program if
    the selection isn't one. The program can load the rest of
    its files from the disk, as on a real C64.
  - From an archive or a single file (T64, ARC, P00, PRG...),
    select a program and VICE runs just that program.
  - A SID tune (a .sid file, or a PSID/RSID file on a disk or in
    an archive) plays in VICE's SID player, vsid, starting with
    the tune's first song; vsid's own controls pick the others.

While that VICE is open, the next program runs in it: the C64 is
reset and the new disk goes in drive 8. A C128 program, or a
VICE you opened yourself, gets or keeps its own window. To open
another VICE each time, tick "A new VICE for each run" in Edit >
Settings.

The Flatpak version of Sector64 runs the VICE installed on your
system, from ~/.local/bin, ~/bin, /usr/local/bin, /usr/bin or
/usr/games. If yours is somewhere else, it asks for the folder. It
can't use a VICE that is itself a Flatpak. OpenCBM and nibtools
(Tools > Real Drive) are found the same way.

VICE gets a copy, written to a temporary folder, so:
  - unsaved edits are included: you can add a file and try it
    before you save, and
  - nothing VICE does, such as a game saving its high scores,
    changes your own file.

A program that loads where the C128 keeps BASIC ($1C01) runs in
VICE's C128 emulator (x128); everything else runs on a C64
(x64sc), and SID tunes in vsid.

Sector64 looks for VICE on your PATH and, on a Mac, where Homebrew
puts it and in a "vice" folder in Applications. If it isn't there
(usual on Windows), it asks for the folder VICE is in, and
remembers it.
VICE types the LOAD command for you; characters in a name that
can't be typed are sent as the ? wildcard, so a disk with two
names that differ only there may load the wrong one.

SENDING TO AN ULTIMATE

  Choose Tools > Send to Ultimate... to use a 1541 Ultimate-II+,
  an Ultimate 64 or a C64 Ultimate on your network, without
  carrying a USB stick to it. The Ultimate needs its network on
  and, in its Network Settings, the web remote control enabled.

  - ADDRESS is the Ultimate's name or IP number; its own menu
    shows the number. NETWORK PASSWORD is only for an Ultimate
    that has one set. The address is remembered; the password is
    kept until you close Sector64 and never saved.
  - TEST asks the Ultimate what it is, to see the address is
    right.
  - RUN loads the selected program into the C64's memory and
    runs it. What the C64 was doing is lost.
  - MOUNT puts the open disk in the Ultimate's drive A or B, as
    it is now, unsaved changes included. The disk that was in
    the drive comes out. Read-only stops programs on the C64
    writing to it; Writable lets them, but the changes are gone
    when the disk comes out: nothing the C64 writes comes back
    to your file. To keep a C64's changes, save the disk from
    the Ultimate's own menu.

  An Ultimate's drives take 1541, 1571 and 1581 disks (a
  partition of a CMD image goes as the disk it is); CMD native,
  8050 and 8250 disks are refused. Nothing is sent over the
  internet: Sector64 talks only to the address you give, and
  without encryption, as the Ultimate offers nothing else, so
  use it on a network you trust.


----------------------------------------------------------------
 15. REAL DRIVES
----------------------------------------------------------------

Choose Tools > Real Drive... to use a real 1541, 1571 or 1581:
write the open disk to a floppy, read a floppy into a disk image,
or send the drive its own commands. The drive connects to the
computer through a ZoomFloppy or another XUM1541 adapter.

Sector64 doesn't talk to the drive itself. It runs the free
OpenCBM tools (cbmctrl, d64copy and imgcopy), and nibtools
(nibread, nibwrite and nibconv) for G64 images, which you install
separately. It looks for them on your PATH and in the usual
places; if they're somewhere else, click Choose Folder... and
pick the folder they're in. The window shows each tool's output
as it runs; untick "Show the tools' output" to see only the
progress bar and how it went. What the drive answers to Detect
Drives, Status, Directory and DOS commands always shows.

  Drive          the drive's number, 8 to 11.
  Detect Drives  lists the drives on the bus (cbmctrl detect).
  Status         reads the drive's status, such as "00, ok,00,00"
                 or a read error.
  Directory      lists the floppy in the drive.
  Reset Bus      resets every drive on the bus.
  DOS command    sends a command to the drive, as OPEN 15,8,15
                 would on a C64, then shows the drive's status.
                 Type it as you would on a C64 (I0, V0,
                 N0:NAME,ID...); it's sent in capitals. Commands
                 that can change the disk (anything but I, UI, UJ
                 and M-R) ask before they're sent.

The status line shows the drive's answer ("00, ok,00,00"). A
Directory or DOS command that gets an error back (20 and up, such
as "74,drive not ready") counts as failed.

FORMAT DISK

  Format Disk makes a new floppy ready to use, or wipes an old one:
  everything on it is lost. Pick what to format it as, give it a
  name and a two-character ID, and click Format.

    1541 (35 tracks)   the drive's own N0: command, about half a
                       minute
    1541, 40 tracks    with OpenCBM's cbmformat, for 40-track D64s
                       (nothing here makes the 42 tracks a few
                       images have)
    1571, both sides   N0: with the drive switched to both sides
    1581               N0:, about two minutes

  The floppy is read back afterwards, and the status line shows
  what the drive says about it.

WRITE TO DRIVE

  Write to Drive writes the open disk over the whole floppy in the
  drive, after asking: everything on that floppy is lost. It
  writes a copy, so unsaved edits are included.

    D64     with d64copy (a 40- or 42-track D64 writes all its
            tracks)
    D71     with d64copy, both sides, on a 1571
    D81     with imgcopy, on a 1581: only the blocks the disk
            uses (see below)
    G64,    with nibwrite, track by track, for copy-protected
    NIB     disks (a 1571, or a 1541 with a parallel cable; see
            below)

  CMD native disks and 8050/8250 disks can't be written.

  If the floppy isn't formatted, or has 35 tracks when the image
  has 40, Sector64 says so and offers to format it; click Format
  and Write, and the image is written as soon as that's done. A G64
  doesn't need a formatted floppy.

  A 1581 is slow to copy through a ZoomFloppy: imgcopy has no
  fast mode for it, and a whole disk (3200 blocks) takes about 25
  minutes to write and 30 to read. So a D81 is always written with
  imgcopy's -b option, which writes only the blocks the disk's BAM
  marks as used, the directory among them. The files on the floppy
  are exactly those of the image; the free blocks keep whatever the
  floppy held before, which nothing reads (though an undelete tool
  could find old files there). A disk using 400 blocks writes in
  under two and a half minutes. Reading always reads the whole disk, so deleted files
  and read errors come along.

READ FROM DRIVE

  Pick what to make in the list, click Read from Drive, and choose
  where to save the image. When the read has worked, Sector64 saves
  the image there and opens it in a tab. If it can't be saved
  there (the stick is full, or was unplugged), what was read is
  kept in a temporary folder, and the message and the output say
  where. Copy it somewhere else soon: the system empties that
  folder, often when it restarts.

    D64            a 1541 disk, 35 tracks
    D64, 40 tracks for disks formatted to 40 tracks
    D71            a 1571 disk, both sides
    D81            a 1581 disk
    G64            nibread reads it track by track as the head
                   sees it, copy protection included, and nibconv
                   makes the G64. "Keep the NIB too" saves what
                   nibread got as well, beside the G64 with the
                   same name: it holds more of a protected disk,
                   and Sector64 opens it

  A disk with read errors is still read; the errors are kept in
  the D64's error table, and Tools > Disk Health shows them.
  Each track the drive can't find at all adds a minute or two.

  Before it reads a D64, Sector64 asks the drive which tracks the
  floppy has. One formatted to 35 tracks is read as 35 even if you
  picked 40, and the output says so. If nothing is found, it says
  there's no formatted disk in the drive. A whole disk takes about
  a minute and a half.

  Cancel stops the tool as Ctrl+C would, so it resets the drive.
  A write that's cancelled leaves the floppy half written. A job
  keeps running if you close the window; the status line says
  when it's done.

nibtools need a fast connection to the drive. A 1571 has one
built in (its fast serial line, which the ZoomFloppy uses). A 1541
needs an XP1541 parallel cable to the ZoomFloppy as well as the
serial cable; without one, nibread and nibwrite stop with "Failed
port transfer test", and Sector64 says a parallel cable is needed.
D64, D71 and D81 need only the serial cable.

A 1571 starts up working as a 1541, with one side. Format Disk as
"1571, both sides" switches it first; a double-sided disk shows
1328 blocks free. (By hand, that's U0>M1, then N0:NAME,ID.)


----------------------------------------------------------------
 16. THE BASIC EDITOR
----------------------------------------------------------------

Choose Tools > BASIC Editor... (or press Ctrl+B) to write a BASIC
program, or to change one that's on a disk. Type or paste it, one
numbered line per line:

    10 PRINT "{CLR}HELLO"
    20 GOTO 10

The line under the text says how big the program is, or which
lines have problems. When it's right, give it a name and click
Add to Disk: it's made into a PRG on the open disk (or in the new
archive) and selected, ready for Ctrl+R to run it in VICE.

    V2 / 3.5 / 4.0 / 7.0 / SIMONS
                       the BASIC it's written in: the C64's and
                       VIC-20's, the Plus/4's and C16's, the
                       PET's, the C128's, or Simons' BASIC
    Open Text...       loads the text from a file. Listings from
                       s64extract --list and petcat work.
    List Selected      loads the program selected in the list
    Renumber           gives the lines new numbers (see below)
    Find / Replace     looks for text in the program (see below)
    Add to Disk        puts the program on the disk. If it has a
                       BASIC program of that name, the button
                       says Replace on Disk and replaces it.
    Save Text...       saves the text to a file

Adding or replacing is one Undo step, and nothing is saved until
you save the disk. Replace won't touch a locked file or anything
that isn't BASIC.
If loading would lose changes to the text, the button asks first.
The text is kept when you close the window or quit.

RENUMBER

Type the first line's new number and the step between lines (10
and 10 to start with) and click Renumber. Every line number the
program jumps to is changed to match: after GOTO, GOSUB, THEN,
RUN, ON ... GOTO and GO TO, and in the BASICs that have them
ELSE, RESUME, TRAP, RESTORE and COLLISION. Numbers in quotes,
REM and DATA are left alone, and so is a LIST or DELETE range.

A jump to a line the program hasn't got is left as it is, and the
line under the buttons says which. Renumber is refused when the
last line would pass 63999, BASIC's highest.

The program comes back listed as the BASIC preview lists it, with
any comment lines (starting with ;) moved to the top. Undo, next
to the message, puts the text back as it was.

FIND AND REPLACE

Type in the Find box and press Enter or click Next: the next
match after the cursor is selected in the text, going round to
the top after the last. With the cursor in the text, Ctrl+F goes
to the Find box and F3 finds the next match.

    Next          select the next match
    Replace       put the Replace box's text in place of the
                  selected match, and go on to the next
    All           replace every match at once (Undo takes it back)
    Match case    off, a finds A as well

MACHINE CODE AFTER THE BASIC

Many programs are a line or two of BASIC, such as 10 SYS2064,
with machine code after it in the same file. List Selected lists
the BASIC and keeps the rest, and the line under the text says so:

    then the 4731 bytes of code or data that followed it,
    still at $080D

Add to Disk (or Replace on Disk) puts those bytes after the new
BASIC at the address they had, so a SYS into them still works.
The BASIC can get shorter (the gap is filled) but not longer:
then the line says by how many bytes it's too long, and the
program can't be added until it fits. Leave It Out drops the kept
bytes and makes the BASIC program alone. Loading other text into
the editor drops them too.

Keywords don't need spaces around them, and abbreviations work:
? is PRINT, and a shifted letter cuts a keyword short (see below).

Keys that can't be typed are written in braces:

    {CLR} {HOME} {DOWN}    control codes and colours, by the
    {RVS ON} {RED} {F1}    names the BASIC preview shows
    {5 DOWN}               five of them (or {DOWN*5})
    {SHIFT-A} {CBM-A}      a key with Shift, the Commodore key
    {CTRL-C}               or Ctrl
    {$93} {147}            any character by number
    π (or ~)               pi

Shifted letters depend on how the program is typed. If its
keywords are in capitals, as the BASIC preview lists them, small
letters are shifted ones (Po is short for POKE). If its keywords
are in small letters, as petcat lists them, it's the other way
round (pO). Inside quotes, shifted letters show as graphics on
the C64 unless the program switches to lower case.

On a VIC-20, load the program into the editor from a disk, or put
the petcat heading ;name ==1001== on the first line: both keep
the machine's load address.

Esc leaves the text, and a second Esc closes the window.


----------------------------------------------------------------
 17. STATUS LINE AND TOAST MESSAGES
----------------------------------------------------------------

The status line at the bottom always shows the result of your
last action. The same outcomes also pop up as toast cards at the
upper-right, tagged by kind:

    OK    (green)  — success: loaded, saved, extracted, renamed.
    ERR   (red)    — something failed; read the message.
    i     (accent) — a hint, e.g. "Select a file first".

Toasts fade out after a few seconds; click one to dismiss it
early. The most recent few are shown at once.


----------------------------------------------------------------
 18. KEYBOARD SHORTCUTS
----------------------------------------------------------------

On a Mac, use Cmd for Ctrl (see "On a Mac" in section 20).

    Ctrl+N      New disk image (opens the New Disk dialog)
    Ctrl+O      Open files, each in a tab
    Ctrl+T      New tab
    Ctrl+W      Close this tab (asks about unsaved changes first)
    Ctrl+Tab / Ctrl+Shift+Tab
                The next tab / the one before (also Ctrl+PgDn
                and Ctrl+PgUp; Ctrl, not Cmd, on a Mac)
    Ctrl+S      Save the open disk
    Ctrl+Q      Quit (asks about unsaved changes first)
    Ctrl+Z      Undo the last edit
    Ctrl+Y      Redo (also Ctrl+Shift+Z)
    Ctrl+A      Select every file listed
    Ctrl+P      Show or hide the preview pane
    Ctrl+L      Validate or repair the open disk
    Ctrl+Shift+L  Lock or unlock the selected file(s)
    Ctrl+G      Show or hide the picture gallery
    Ctrl+M      Show or hide the disk map
    Ctrl+E      Show or hide the sector editor
    Ctrl+H      Open the selected file in the hex editor
    Ctrl+F      Find text or bytes inside the listed files
    Ctrl+K      Turn Dual Panes on or off
    Ctrl+B      Show or hide the BASIC editor
    Ctrl+F      In the BASIC editor's text: go to its Find box
    F3          In the BASIC editor's text: find the next match
    Ctrl+D      Compare the two panes' files
    Ctrl+,      Settings (folders, update checks, the look)
    Ctrl++ / Ctrl+-
                Larger / smaller text (Ctrl+0: back to normal)
    Ctrl+R      Run the disk or selected program in VICE
    Tab         Dual view: move the focus to the other pane
    F5          Dual view: copy the selected file(s) to the
                other pane
    Enter       Extract the selected file (or open the selected
                CMD subdirectory)
    Backspace   Up out of a CMD subdirectory
    Delete      Delete / scratch the selected file(s)
    F2          Rename the selected file (in place)
    Up / Down   Move the selection
    Alt+Up / Alt+Down
                Move the selected file up or down the directory
    F1          Show or hide this manual
    F11 / Alt+Enter
                Full screen, or back to a window
    Esc         Cancel an in-place rename; close the window
                in front (one window per press); with none
                open, leave full screen

Single-key shortcuts are ignored while you are typing in a text
field (the filter box or a rename).


----------------------------------------------------------------
 19. SETTINGS THAT PERSIST
----------------------------------------------------------------

Edit > Settings… (Ctrl+,) gathers these in one window, under
four headings:

    APPEARANCE  Text size (Small 85% to Huge 200%; Ctrl++ and
                Ctrl+- change it too). Colours: C64 blue, Light
                (dark ink on a pale page) or High contrast (white
                and yellow on black). Pictures: the colours that
                pictures, C64 screens, the gallery and the
                directory PNG are drawn in, whatever the theme.
                VICE Palette… takes them from one of VICE's
                palette files (.vpl, in VICE's C64 folder), and
                Built-in goes back. The file isn't needed again
                once it's chosen. The interface font: C64,
                or Regular for an ordinary font in the menus,
                buttons, windows and messages; the directory,
                the previews and the editors stay in the C64
                font either way. Whether the preview pane shows
                and which mode it starts in, one or two panes,
                the toolbar, and whether to use the built-in C64
                font even when C64 Pro Mono is installed (the
                line under it says which one is in use; see
                "The PETSCII font" in 20).
    WINDOWS     Whether a file opened from your file manager goes
                to the Sector64 that's running (see 4) or gets a
                window of its own.
    FOLDERS     Output (where extracted files go; Open shows it
                in your file manager), VICE and OpenCBM (leave
                these empty to find them on the PATH). Whether
                each run opens another VICE.
    UPDATES     How often to check by itself, and Check Now.

Reset Appearance puts back C64 blue, normal text, the toolbar, one pane,
no preview (HEX when it's turned on), the C64 interface font, and
C64 Pro Mono when it's installed. It leaves the folders, the window
choice, the update schedule, your recent files and the BASIC program alone. Each
setting is also still where it was before: the Output row, the
View menu, Help > Check for Updates…, the Real Drive window.

Between runs Sector64 remembers:
    - the window size (and position, where the window manager
      allows it), and
    - the text size, the colours, whether the toolbar and the preview pane
      were showing, the preview's mode and the font choices, and
    - the Output folder you last chose, and
    - your recent files (see 4), and
    - the VICE folder, if you had to choose it (see 14), and
    - the drive number and OpenCBM folder of the Real Drive
      window (see 15), and
    - the address, drive and mode of the Send to Ultimate
      window, but never its password (see 14), and
    - whether the window was split into two panes (see 13), and
    - the program in the BASIC editor (see 16), and
    - how often to check for updates, when it last did, and a
      version you chose to skip (see below).

Note: under a tiling Wayland compositor the window manager
controls window geometry, so the saved size may be overridden by
your layout. The output folder is always restored.

CHECKING FOR UPDATES

  Help > Check for Updates… asks for the newest version and says
  whether there is one, with its release notes. "Check by itself"
  sets how often Sector64 asks on its own, when it starts: Never,
  Each time it starts, Once a day, Once a week or Once a month.
  The first time Sector64 runs it asks whether to check weekly,
  on the start screen (if it starts with a file open, it asks on
  the start screen next time); until you say yes it never checks
  by itself.

  It asks GitHub for the newest version number (or itch.io, if
  the itch app installed it). Nothing about you or your files is
  sent. A check that runs by itself stays quiet unless there's a
  new version, and Skip This Version keeps it quiet about that
  one.

  What you can do with a new version depends on how Sector64 was
  installed:

  - Unpacked from a release package (the Linux .tar.gz, the
    Windows zip or the Mac zip) into a folder you can write to:
    Download and Install downloads the package for your system,
    checks its signature (see the README: every release is signed
    with minisign), and replaces the files in that folder. Files
    of your own in the folder are left alone. If anything goes
    wrong, every file is put back as it was (or, if one can't be,
    the window says where it's kept). Restart Now closes
    Sector64 (asking about unsaved changes first) and starts the
    new version. A Mac app moved out of its folder, into
    Applications say, is updated where it is.
  - The Linux AppImage: the same, and the one file is replaced,
    whatever you've named it.
  - The Flatpak: Open Download Page, download the new .flatpak and
    install it over this one.
  - Installed by the itch app: update it there (Open itch.io Page
    opens the page).
  - Anything else (built from source with install.sh, or a folder
    it can't write to): Open Download Page, and update it the way
    you installed it. The window says why it can't update itself.

  A download whose signature doesn't check is never installed:
  the window says so and nothing changes.


----------------------------------------------------------------
 20. TIPS AND TROUBLESHOOTING
----------------------------------------------------------------

THE PETSCII FONT

  Sector64 draws everything in a C64 font. If you'd rather read
  the menus, buttons, windows and messages in an ordinary one,
  pick Edit > Settings > Interface font > Regular; what's on the
  disk (the directory, the previews and the editors) stays in the
  C64 font. This manual changes too.

  Sector64 has a C64 font built in:
  made from Viznut's public-domain Unscii font, with every
  character of both C64 character sets, graphics included, so
  directory art, the Name Characters picker, directory pictures
  and text-screen previews all work without installing anything.

  If the "C64 Pro Mono" font (by Style) is installed, Sector64
  uses it instead: it traces the C64's own characters exactly,
  where the built-in font's letters are close but not identical.
  Its licence doesn't let Sector64 include it, so install it
  yourself and restart (on Windows you can also put
  C64_Pro_Mono-STYLE.ttf next to Sector64.exe). To keep the
  built-in font with C64 Pro Mono installed, tick Edit >
  Settings > Use the built-in C64 font. Pictures (the directory
  PNG, text screens) are drawn in whichever C64 font is in use.
  A few symbols neither font has (such as the warning sign) come
  from egui's own font.

NOTHING HAPPENS WHEN I EXTRACT

  Make sure you have set an Output folder (the Output: button at
  the bottom). The status line / a toast will tell you where the
  files went.

DRAG-AND-DROP ON LINUX (WAYLAND)

  On a Wayland desktop (GNOME, KDE Plasma, Hyprland, Sway…)
  Sector64 runs as a native Wayland window, and files dropped on
  it never arrive: the windowing library it uses does not yet
  support drag-and-drop on Wayland. Use File > Open… and
  File > Add Files ▸ instead, or start Sector64 through X11:

      SECTOR64_X11=1 sector64-gui

  On Wayland this runs the window through XWayland, where
  drag-and-drop works. The catch: with display scaling above
  100% an XWayland window may look slightly blurry. Set the
  variable to 0 (or leave it unset) for the native Wayland
  window. Windows, macOS and X11 desktops always support it.

ON A MAC

  The Mac version is experimental. The Intel version has been
  tried by hand on macOS 14 (Sonoma); the Apple Silicon one has
  only been built, tested and started on GitHub's build machines.
  Please report what doesn't work.

  - Wherever this manual says Ctrl, use Cmd.
  - The "delete" key deletes the selected file. F2 and F5 need fn
    held down on most Mac keyboards. Cmd+Up goes up out of a CMD
    subdirectory.
  - Open dialogs show every file instead of listing the known
    types first.
  - The app isn't signed, so macOS blocks it until you allow it:
    see README-MACOS.txt in the download.
  - Double-clicking a disk image in Finder doesn't open it in
    Sector64 yet. Use File > Open… or drag it onto the window.

A FILE SHOWS "NOT EXTRACTABLE"

  That member uses a compression method Sector64 does not yet
  decode. It is listed for reference, but its bytes cannot be
  written out.

================================================================
 Sector64 — a clean-room, zero-dependency Commodore disk and
 archive toolkit. This manual covers the graphical browser; the
 command-line tools (s64ls, s64extract, s64arc, and friends)
 cover the same formats from a shell.
================================================================
