# Hand testing

Things the automated tests, the oracles (VICE's `c1541`, `cartconv`,
`petcat`, `x64sc`) and CI can't check, so they need a person:

- real Commodore drives and hardware
- real GEOS
- operating systems and desktops we can't drive from here
- disk images and pictures from real collections (which can't be committed)
- how things look and feel

Each feature's PR adds its items here. Tick an item when it's been tried,
with the date and what happened, and move it to **Done** in the next
change. Anything that turns out wrong becomes a bug in `docs/FEATURES.md`.

## To test

### APP-34: the toolbar (#131, unreleased)

Checked from here: screenshots with nothing open and with a disk open
and the preview on; a test clicks each icon and hides the row.

- [ ] Hover over each icon: its name and shortcut show. Save and Extract
      are greyed until there's a disk / a selected file, and say why.
      Checked automatically 2026-12-08: Open and the greyed Save name
      themselves and say why. Still to see: New, Extract, the eye and
      panes icons, and Save/Extract once enabled.
- [ ] The look: do the six icons read as Open, Save, New Disk, Extract,
      Preview and Dual Panes? Is any one unclear?

### APP-33: the Settings window (#130, unreleased)

Checked from here: screenshots at 100% and 150% text, and tests for
saving, old and bad settings files, Reset Appearance, Ctrl+, and the
text size following Ctrl+Plus.

- [ ] At a large text size in a small window, the box scrolls and Close
      stays in view.
      Checked automatically 2026-12-08: at 150% in a 900×600 window the
      box ran off both sides of the screen (APP-36, fixed in #133);
      after the fix it fits at 150% and 200%.

### APP-31, APP-32: start screen buttons, the update question (#129, unreleased)

Checked from here in screenshots: the start screen with and without
recent files, and "42 files in …" after opening; tests click New Disk…
and check the question waits while a file is open.

- [ ] The look: does Open… read as the main button, and does the line
      under SECTOR64 say what it's for?

### FMT-26: 40- and 42-track D64s (#141, unreleased)

Checked from here: VICE's `c1541` reads back files Sector64 wrote across
tracks 36-40 under both layouts, and on 42-track images; the New Disk
dialog's choices and sizes by tests. `c1541` knows neither extended BAM,
so the layouts come from the published format: only a real SpeedDOS or
DolphinDOS drive can say they're right.

- [ ] If you have a SpeedDOS or DolphinDOS drive (or a ROM for one in
      VICE): File > New > Disk Image…, D64/40 in that DOS, add files
      past 664 blocks, write it to a floppy (or attach it in VICE),
      and LOAD"$",8: it shows 749 less what you used, and the files
      on tracks 36-40 load.
- [ ] The other way: a floppy formatted to 40 tracks by that DOS, with
      files on it, read with Read from Drive as "D64, 40 tracks": Disk
      Health's Tracks 36-40 names the DOS, and a file added in
      Sector64 loads on the drive.
- [ ] New Disk dialog: the three D64/40 choices sit indented under
      "D64/40  40 tracks:", and hovering over each explains it.

### APP-40: the built-in C64 font (#140, unreleased)

Checked from here: screenshots of the window in both fonts (the same
size and layout; Unscii's 1 has a base) and of Settings; every PETSCII
glyph pixel for pixel; the choice kept and reset by tests.

- [ ] Tick Edit > Settings > Use the built-in C64 font: the window
      redraws in it straight away, and the line under says "Drawn in
      the built-in C64 font." Untick it: back to C64 Pro Mono.
- [ ] With the built-in font, look at a disk with directory art (a
      demo or a game disk): the graphics characters look right.
- [ ] On a computer without C64 Pro Mono (or the Windows zip on a
      fresh machine), the window is in the C64 font, and File >
      Export Directory > Picture (PNG) works.

### APP-38, APP-39: long notices, the start screen beside the preview (#138, unreleased)

Checked by tests from the drawn layout (the text's position on screen),
not by eye.

- [ ] Open a cut-short or damaged file: the notice at the top right
      wraps onto several lines inside the window.
- [ ] With nothing open, turn the preview pane on (Ctrl+P), set Edit >
      Settings > Text size to the largest and make the window narrow:
      Open… and New Disk… sit one above the other, left of the preview
      pane, and the start screen scrolls if it doesn't fit.

### TOOL-03: real drives (#124, unreleased)

Already checked from here on the JiffyDOS 1541 through the ZoomFloppy:
Detect, Status, Directory; Read from Drive as a D64 (the image matches the
drive's directory in `c1541`, and validates clean); on a scratch floppy,
`N0:TEST,01` (after `UJ`), Write to Drive with an unsaved program (90 s),
the directory listing it, a read-back identical byte for byte, and Cancel
at 30% (the tool resets the bus; Status answers at once). The G64 read
stopped at "Failed port transfer test": nibtools need an XP1541 parallel
cable, and the message says so. On a 1571 (drive 8, scratch floppy):
`U0>M1` + `N0:TEST,01` formatted both sides (1328 blocks free), a D71
with a file running onto side 2 wrote (188 s) and read back identical,
and a G64 read (24 s, progress moving) written back with nibwrite left
the whole D71 identical: nibtools need no parallel cable on a 1571. On a
JiffyDOS 1581 (drive 8, scratch disk, 2026-12-08): `N0:SECTOR64 D81,81`
(97 s), a whole-disk D81 write (25 min) read back identical (29 min),
then a different D81 written with `-b` (399 blocks, 2 min 21 s): every
used block read back as the new image's, every free block kept the old
disk's bytes.

- [ ] Open Tools > Real Drive… and look it over: is it clear what each
      button does, does the output scroll along as a tool runs, and does
      the progress bar move during a read?
- [ ] The scratch floppy in drive 8 now holds a disk "UNDO TEST" with a
      program HELLO: on a C64, `LOAD"HELLO",8` and `RUN` prints HELLO FROM
      SECTOR64.
- [ ] In the window: Write to Drive and `V0` / `N0:...` ask first, `I0`
      goes straight through, and Cancel during a write says it was
      cancelled.
- [ ] A floppy with a bad sector (or a copy-protected one) read as a D64:
      it finishes, and Tools > Disk Health shows the read errors.
- [ ] The 1571's scratch floppy holds "SECTOR64 D71" with HELLO and BIG
      (788 blocks, on both sides): on a C64 or C128, `LOAD"HELLO",8` and
      `RUN` prints HELLO FROM SECTOR64 ON A 1571.
- [ ] The 1581's scratch disk holds "SECTOR64 -B" with HELLO and NEW
      (394 blocks): on a C64 or C128, `LOAD"HELLO",8` and `RUN` prints
      HELLO FROM SECTOR64 ON A 1581, WRITTEN WITH -B. Then, in the Real
      Drive window, Write to Drive with a D81 open: the progress counts
      only the disk's used blocks.
- [ ] If you have one: G64 on a 1541 with an XP1541 parallel cable.
- [ ] Unplug the ZoomFloppy and click Status: it says it failed, in words
      you can act on.

### APP-26: update checker (#122, v1.0.21)

- [ ] On Windows (a real one, not Wine), unpack the first signed release
      after this one ships, wait for the next, and use Help > Check for
      Updates > Download and Install, then Restart Now: the new version
      should start, and the folder should have no `.sector64-update-*`
      folders left a start later.
- [ ] The same on a Mac, once with Sector64.app in its unpacked folder
      and once moved to Applications. macOS may ask again whether to open
      it.
- [ ] Turn on "Once a day" and start Sector64 on two days: it checks on
      the second, and stays quiet when there's nothing new.
- [ ] Read the first-run question and the Check for Updates window as a
      new user: is it clear what's sent, and why a copy can't update
      itself when it can't?

### APP-27: signed releases (#121, v1.0.21)

- [ ] After the first signed release, download one package and its
      `.minisig` on another machine (or Windows/macOS with minisign
      installed) and check it as the README says: it should verify, with
      the comment naming that version and file.

### VIEW-12: text-screen dumps in the PIC preview (#118, v1.0.20)

- [ ] Preview a few PETSCII art files from your collection that are
      plain screen dumps (1000, 2000 or 2002 bytes): they should look as
      on the C64, in the right character set once you pick it.

### DISK-14: BAM editing in the Disk Map (#117, v1.0.20)

- [ ] Try the right-click menu on a few blocks, with Edit BAM on and off:
      it should be clear what each click will do.

### EDIT-15: hex editor for a whole file (#116, v1.0.20)

- [ ] Try the keys as you'd expect a hex editor to work (typing hex and
      text, Tab, Insert, Delete, Backspace, PgUp/PgDn, Ctrl+Z inside the
      grid) and note anything that feels wrong.
- [ ] Edit a large file (100 KB or more on a D81): scrolling and typing
      should stay smooth.

### VIEW-13: hex diff in Compare (#115, v1.0.20)

- [ ] Compare two versions of one of your programs (say a cracked and an
      original release) and click Bytes on a file that differs: the red
      bytes should be the ones that changed, and the view should be easy
      to read at your usual window size.
- [ ] Try it on a large file (a D81 file of 100 KB or more) and check the
      window stays responsive while scrolling.

### VIEW-17: export the directory (#114, v1.0.20)

- [ ] File > Export Directory ▸ Picture (PNG) on a few disks, including one
      with PETSCII directory art: it should look like the C64 screen.
- [ ] Open the PETSCII export (or `s64ls --petscii`) in a PETSCII editor
      or viewer you use, and print it on a C64 (as a SEQ): it should show
      the listing as LIST does.

### CLI-11: the tools on many files at once (#112, v1.0.20)

- [ ] On Windows, in `cmd.exe` (which doesn't expand `*`), run
      `s64ls games\*.d64` and `s64conv -d out --to d81 games\*.d64`: each
      file should be listed and converted.
- [ ] Run `s64val -r` over your whole collection and see that the report
      is readable and the exit status right (1 if any disk has a problem).
      FAILED 2026-12-08 (automatic run over the samples): every disk
      checked fine, but each archive in the folder (.ARC, .lnx, .tap,
      .p00 …) printed "unknown D64 image size" and made the exit status
      1, so a collection with archives always fails. Bug CLI-13.
      Fixed in #136: archives are left out of a folder; try it again on
      your collection.

### EDIT-20: make a disk from a folder or a manifest (#111, v1.0.20)

- [ ] Drop a folder of your own files on the window (on X11), and try
      File > New > Disk from Folder…: the disk should list them in name
      order with sensible names and types, and load in VICE.

### DISK-13: re-lay CMD native disks (#110, v1.0.20)

- [ ] Re-lay a well-used CMD disk image from your collection (with
      subdirectories if you have one), save it as a new file and use it on
      the real drive or in VICE: every program should load, subdirectories
      should open, and the drive's validate should change nothing.
- [ ] Add a file to a CMD disk with Sector64 and check on a real CMD
      drive (or its own directory listing) that it's where the drive would
      have put it, from track 1 sector 64 on.

### FMT-22: copy and convert CMD subdirectories (#109, v1.0.20)

- [ ] F5 a subdirectory from a real CMD disk image onto another CMD disk,
      save, and read it on the real drive (or a CMD emulation): the
      subdirectory and everything in it should be there, and the drive's
      validate should change nothing.
- [ ] Convert a real CMD disk with subdirectories to a D81 and load a
      program from it by its path name (`LOAD"TOOLS/EDIT",8`) on a C128
      or in VICE.

### FMT-21: open CMD subdirectories in the window (#108, v1.0.20)

- [ ] On a real CMD disk image with subdirectories (from an FD-2000/4000
      or a CMD HD), open a subdirectory, add a file there, rename and
      delete one, save, then read the disk on the real drive (or a CMD
      emulation): the files should be in that subdirectory, and the
      drive's validate should change nothing.
- [ ] Check the title line, Backspace and View > Up a Directory look and
      feel right, and that a long path fits in a narrow window.

### EDIT-19: REL files from an LNX onto a disk (#107, v1.0.20)

- [ ] Open a real Lynx archive holding a REL file, copy it (F5) onto a
      disk, and use it in the program it belongs to (on a C64 or in VICE):
      its records should read as before.

### EDIT-18: new files laid out as the drive lays them out (#97, v1.0.19)

- [ ] With a fast loader you use on a real 1541 (JiffyDOS, an Action
      Replay or similar), load a big program that Sector64 copied onto a
      fresh disk, and the same program saved by the C64 itself: they should
      take about as long. (With the stock KERNAL any layout loads at about
      the same speed, as measured in VICE; fast loaders are where it shows.)

### DISK-12: G64 duplicates, tracks past 35, half tracks (#103, v1.0.19)

- [ ] Run Disk Health on protected G64s from your collection (ones known to
      use extra tracks, half tracks or duplicate sectors): the report
      should name them, and a clean G64 should have nothing extra.

### EDIT-17: REL and GEOS files into archives (#102, v1.0.19)

- [ ] Put a REL file into an LNX with Sector64, then unpack it with the real
      Lynx (or Ultimate Lynx) on a C64 or in VICE: the REL file should come
      out with its records and record length.
- [ ] Unpack a real Lynx archive holding a REL file with Sector64: its
      records should read right.

### FMT-20: GEOS disk to GEOS disk (#101, v1.0.19)

- [ ] Convert a GEOS disk from your collection to a D81 (and a 1541 GEOS
      disk to a D71), then boot the new one in GEOS: the desktop should
      see it as a GEOS disk, with every file's icon, and its border.

### EDIT-16: add .cvt and .R00 files (#100, v1.0.19)

- [ ] Add a few GEOS applications from your collection as `.cvt` files to
      a GEOS disk, then boot it in GEOS: they should show their icons and
      run.
- [ ] Add a `.R00` REL file (from PC64 or another tool) and read its
      records in the program that uses it.

### FMT-14: CMD subdirectories (#99, v1.0.19)

- [ ] If you have CMD disk images with subdirectories (from an FD-2000/4000
      or a CMD HD): `s64ls` should list every subdirectory's files as
      `DIR/NAME`, `s64extract` should get one by its path, and
      `s64val --health` and Validate / Repair should find nothing lost.
      No real one was available to check against: the tests build
      subdirectories from CMD's published layout.
- [ ] With a real CMD drive (or VICE with CMD's ROM), make a subdirectory
      with `@MD:NAME`, save a file into it, and check Sector64 reads it.

### DISK-11: re-lay a disk (#98, v1.0.19)

- [ ] Re-lay a well-used disk from your collection (Tools > Re-lay Disk)
      and save it under a new name. Every program should still load and
      run in VICE, and the Disk Map should show the files together near
      the directory.
      Checked automatically 2026-12-08: hd-utilities (24/24 files
      identical per `c1541`, validate unchanged, HD-TOOLS.64 loads) and
      Altered Beast (42/42, AUTOLOAD loads). Still to see: the Disk Map,
      and a disk of your own.
- [ ] Re-lay a GEOS disk, then boot it in GEOS: the desktop, its files
      and the border should be as before.
- [ ] On a real 1541, load a program from a well-used disk before and
      after re-laying it: it should load at least as fast afterwards.

### EDIT-08: REL and GEOS files copy between disks (#89, v1.0.18)

- [ ] Copy a REL file (a database or address book from a real disk) to
      another disk with F5, then use it from the program that made it, in
      VICE or on a real C64. Its records should read and write as before.
      Checked automatically 2026-12-08: a REL file copied with F5 read
      back by position (20 records, no errors) in x64sc. Still to try:
      the program that made it.
- [ ] With a GEOS boot disk of your own in VICE: copy a GEOS application
      and a geoWrite or geoPaint document onto another GEOS disk with
      Sector64. GEOS should show their icons, the application should run,
      and the document should open whole.

### DISK-10: disk health report (#90, v1.0.18)

- [ ] Run Tools > Disk Health on a few copy-protected originals from your
      collection (G64 dumps, and D64s with error tables). Do the read
      errors and "signs of copy protection" match what you know about
      those disks?
- [ ] Run it on clean disks: no warnings, and the notes make sense.
- [ ] Look and feel: the window at a small and a large window size, the
      verdict at the top, and Esc closing it.

### APP-21: picture gallery (#91, v1.0.18)

- [ ] Open a disk of real Koala Painter, Art Studio, Advanced Art Studio
      or Doodle! pictures and press Ctrl+G. Every picture should show, and
      none of the other files. (Only made-up pictures have been tested.)
- [ ] Click a thumbnail: the file is selected and shows full size in the
      PIC preview, in dual-pane view too.
- [ ] Resize the gallery window. Then add, delete or undo a file while it's
      open: the thumbnails follow.

### CLI-09: man pages and shell completions (#92, #94, v1.0.18)

- [ ] After `sh packaging/install.sh`: `man s64val` opens in a new shell,
      and Tab completes options and subcommands (`s64write <Tab>`,
      `s64val --<Tab>`, a file name with spaces) in your own bash.
      Checked automatically 2026-12-08 in a scratch bash: `man -l`
      renders the pages; `s64write <Tab>`, `s64val --<Tab>` and a name
      with a space complete. Still to try: after install.sh, in your own
      bash.
- [ ] zsh and fish, if you use them. Neither is installed here, so their
      completions have never been run.
- [ ] macOS Terminal (bash 3.2 or zsh) with the Mac download's tools.

### APP-20: open files by double-clicking (#87, v1.0.17)

- [ ] On your own desktop after `install.sh`: double-clicking a `.d64`,
      `.t64`, `.crt` and `.sid` opens Sector64. A `.crt` certificate still
      opens as a certificate. A type already set to VICE stays with VICE.
      (Only tested in throwaway folders.)
- [ ] On a real Windows PC: run `register-file-types.cmd`, then
      double-click a `.d64`. "Open with" offers Sector64, and
      `unregister-file-types.cmd` undoes it. (Only tested under Wine.)

### FMT-18: D80, D82 and X64 disks (#86, v1.0.17)

- [ ] Open an X64 from an old collection, change it, save it, and check it
      still opens in the program it came from.

### FMT-17: CRT cartridges (#85, v1.0.17)

- [ ] Open the CRT files in your collection. The hardware names and banks
      should look right, and an extracted bank should match what you
      expect.

### Real drives

- [ ] If you have a 1541 and a ZoomFloppy or XUM1541: write a disk
      Sector64 made, with files written and directory edits (rename,
      reorder, a separator), using OpenCBM's `d64copy`. LOAD"$",8 and load
      a program on a real C64. This is also groundwork for TOOL-03.

### macOS (APP-09)

- [ ] The Apple Silicon build has never been tried by hand: open a disk,
      extract, edit and save, Run in VICE, file dialogs, drag and drop.
- [ ] The Intel build on a newer macOS than 14 (Sonoma).

### Windows

- [ ] Use the Windows zip on a real PC for a session: open, edit and
      save, drag and drop, Run in VICE, the Disk Health and Gallery
      windows. CI only builds it.

## Done

### APP-34: the toolbar (#131, unreleased)

- [x] View > Toolbar hides it; restart: still hidden. Reset Appearance
      brings it back.
      ✓ checked automatically 2026-12-08: hidden, restart: still hidden;
      Reset Appearance brought it back (headless session, settings file
      checked).

### APP-33: the Settings window (#130, unreleased)

- [x] Edit > Settings… and Ctrl+, open it; Esc and Close shut it.
      ✓ checked automatically 2026-12-08: Ctrl+, and the menu open it;
      Esc and Close shut it.
- [x] Each **Choose…** opens a folder picker and fills its row; **Open**
      shows the output folder in your file manager; **Clear** empties
      VICE or OpenCBM.
      ✓ checked automatically 2026-12-08: Choose… filled Output and VICE
      from the folder picker; Open handed the folder to the file manager
      (a recording stand-in); Clear emptied VICE.
- [x] Pick **Larger** text: the whole window grows at once. Ctrl+- and
      Ctrl++ change it too, and the Settings box follows. Quit and start
      again: the size, the preview pane and its mode come back.
      ✓ checked automatically 2026-12-08: Larger grew the window at
      once; Ctrl+- / Ctrl++ gave 120% / 130% and Settings followed;
      size, preview pane and DIS mode came back after a restart.
- [x] **Reset Appearance** puts back normal text, one pane, no preview,
      and your Output folder is unchanged.
      ✓ checked automatically 2026-12-08: normal text, toolbar, one
      pane, no preview; Output unchanged.

### APP-31, APP-32: start screen buttons, the update question (#129, unreleased)

- [x] **Open…** on the start screen opens the file dialog; **New Disk…**
      the New Disk dialog. Hovering each names its shortcut.
      ✓ checked automatically 2026-12-08: Open… opened the file dialog
      (filtered to Commodore disks & archives), New Disk… the New Disk
      box; hovering names the shortcut.
- [x] On a first run with a file double-clicked, no update question
      covers it; the next start (nothing open) asks.
      ✓ checked automatically 2026-12-08: no update question over a file
      opened at first start; the next start asked.
- [x] With `SECTOR64_X11=1` the start screen offers dropping a file;
      without it (Wayland) it doesn't.
      ✓ checked automatically 2026-12-08: X11 (Xwayland in a private
      session) shows "or drop a disk image"; Wayland doesn't.

### APP-29, APP-30: plain open errors, empty disks (#128, unreleased)

Checked from here in screenshots: a cut-short D64, a missing file and a
`.xyz` file each show the reason in the middle of an empty window; a
blank D64 shows its header and "No files on this disk yet"; a D64 of
random bytes says blocks are in use and points to Disk Health and
Undelete.

- [x] With nothing open, open a damaged file with File > Open…: the
      reason shows in the middle, and **Open Another…** opens the dialog.
      ✓ checked automatically 2026-12-08: a cut-short D64 and a junk
      file: the reason in the middle and Open Another…. (A long notice
      runs off the left edge: APP-38.)
- [x] With a disk open, open a damaged file: the disk stays, and the
      status line and toast say why.
      ✓ checked automatically 2026-12-08: the disk stayed; status line
      and notice said why.
- [x] Pick a recent file you've moved or deleted: it says so plainly.
      ✓ checked automatically 2026-12-08: "gone.d64 no longer exists
      (removed from recent files)".
- [x] File > New > Disk Image…: the new disk shows its header and how
      to add files (no "drop them" on Wayland unless `SECTOR64_X11=1`).
      ✓ checked automatically 2026-12-08: a D81: header `0 "BLANK" 01 3D
      3160 free`, and "Add some with File > Add Files."

### VIEW-12: text-screen dumps in the PIC preview (#118, v1.0.20)

- [x] Save one as PETSCII, put it on a disk as a SEQ, and print it in
      VICE or on a real C64 (e.g. `OPEN1,8,2,"NAME,S":` and a GET# loop
      printing each byte): the screen should match the preview.
      ✓ checked automatically 2026-12-08: a PETSCII SEQ read with GET#
      in x64sc put back all 999 cells and their colours.

### DISK-14: BAM editing in the Disk Map (#117, v1.0.20)

- [x] Tick Edit BAM on a disk of your own, mark a few amber blocks free
      and a free block used, Save, and check the blocks-free count in VICE
      (`LOAD"$",8`) matches the map's.
      ✓ checked automatically 2026-12-08: 52 blocks free before, 54
      after on hd-utilities.d64; `LOAD"$",8` in x64sc agreed.

### EDIT-15: hex editor for a whole file (#116, v1.0.20)

- [x] Open a program in Tools > Hex Editor, change a few bytes (a text
      message, say), Write, Save, and run it in VICE: the change should
      show, and the disk should validate clean.
      ✓ checked automatically 2026-12-08: a changed message printed in
      x64sc; `c1541 -validate` changed nothing.

### EDIT-20: make a disk from a folder or a manifest (#111, v1.0.20)

- [x] Use `s64write build` with a manifest in a real build (cc65, KickAss
      or similar) and run the disk in VICE, boot menu included.
      ✓ checked automatically 2026-12-08: a cc65 program on a disk made
      by `s64write build` with a manifest ran from the boot menu in
      x64sc.

### EDIT-18: new files laid out as the drive lays them out (#97, v1.0.19)

- [x] Copy a program onto a real 1581 disk image and load it on a C128 with
      a 1581 (or in VICE), if you have one.
      ✓ checked automatically 2026-12-08: MILLE BORNE-RB loaded byte for
      byte on a C64 with a 1581 in VICE (a C128 runs C64 programs in its
      C64 mode).

### EDIT-08: REL and GEOS files copy between disks (#89, v1.0.18)

- [x] Convert a disk with REL files to a D81 (File > Convert To), then use
      the REL files from the D81 in VICE with a 1581.
      ✓ checked automatically 2026-12-08: 20 records read by position
      with no errors from the converted D81 on a 1581 in VICE.

### FMT-18: D80, D82 and X64 disks (#86, v1.0.17)

- [x] Make a D80 and a D82 in Sector64 with a few files, and load them in
      VICE's `xpet` (8050) and `xcbm2` (8250) with a real PET or CBM-II
      program. (`c1541` agrees with them; a real PET DOS hasn't been
      tried.)
      ✓ checked automatically 2026-12-08: HELLO ran on xpet 8032 with an
      8050 and on xcbm2 with an 8250.

