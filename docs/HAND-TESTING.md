# Hand testing

Things the automated tests, the oracles (VICE's `c1541`, `cartconv`,
`petcat`, `x64sc`) and CI can't check, so they need a person:

- real Commodore drives and hardware
- real GEOS
- operating systems and desktops we can't drive from here
- disk images and pictures from real collections (which can't be committed)
- how things look and feel

The checks are grouped by what you need in front of you, so each setup is
done once, and numbered, so a reply can be as short as "1 pass, 2 pass,
3 fail: text cut off". Numbers stay with their check: a new one takes the
next free number, whatever its group, and numbers aren't used again.

Each feature's PR adds its items here, in the group whose setup they need,
ending with the feature's ID, PR and release. Tick an item when it's been
tried, with the date and what happened, and move it to **Done** (by
feature) in the next change. Anything that turns out wrong becomes a bug
in `docs/FEATURES.md`.

## To test

### At this PC: look and feel

You need: nothing but Sector64 and a few disks of your own.

- [ ] **22.** Read the first-run question and the Check for Updates window as
      a new user: is it clear what's sent, and why a copy can't update itself
      when it can't? (APP-26, #122, v1.0.21)
- [ ] **24.** Try the right-click menu on a few blocks, with Edit BAM on and
      off: it should be clear what each click will do. (DISK-14, #117,
      v1.0.20)
- [ ] **25.** Try the keys as you'd expect a hex editor to work (typing hex
      and text, Tab, Insert, Delete, Backspace, PgUp/PgDn, Ctrl+Z inside the
      grid) and note anything that feels wrong. (EDIT-15, #116, v1.0.20)
- [ ] **27.** Compare two versions of one of your programs (say a cracked and
      an original release) and click Bytes on a file that differs: the red
      bytes should be the ones that changed, and the view should be easy to
      read at your usual window size. (VIEW-13, #115, v1.0.20)
- [ ] **29.** Check the title line, Backspace and View > Up a Directory look
      and feel right, and that a long path fits in a narrow window. (FMT-21,
      #108, v1.0.20)
- [ ] **91.** In the BASIC editor, try Renumber, Find, Replace and All on a
      program, at your usual window size: is the row of boxes and buttons
      easy to read, are the messages under it clear, and do Enter, F3 and
      Ctrl+F do what you'd expect? Only you can say how it reads and feels;
      what the buttons do is tested. (EDIT-09, #177, v1.0.25)

- [ ] **96.** Work with four or five of your own disks open in tabs for a
      while, in one pane and in two: is it always clear which disk you're
      looking at, and do the tabs, their crosses and Ctrl+Tab behave as
      you'd expect? What each does is tested; only you can say how it feels
      in use. (APP-25, #185, unreleased)

- [ ] **98.** Use the Light and High contrast themes for a while each
      (Settings > Colours): do they look right to you, in the listing, the
      previews and the tool windows? The contrast is measured by a test;
      whether they're pleasant isn't. (APP-22, #187, unreleased)

- [ ] **99.** On Windows, in a window that isn't maximized, turn the
      preview on and off (View > Preview): the window should widen to show
      both sides whole, stay on the screen, and go back. Try it on a second
      monitor too. Only Linux desktops could be tried here. (APP-08, #189,
      unreleased)

### At this PC: your desktop and shell

You need: Sector64 installed with `packaging/install.sh`.

- [ ] **101.** After the release, install the `.flatpak` with your software
      centre or `flatpak install --user`, and on your own desktop: open a
      disk with File > Open…, save it elsewhere, Run in VICE, and Detect a
      drive in Tools > Real Drive. The tests run inside its sandbox, but
      not with your desktop's own file windows or a real drive. (APP-24,
      #192, unreleased)

- [ ] **33.** On your own desktop after `install.sh`: double-clicking a
      `.d64`, `.t64`, `.crt` and `.sid` opens Sector64. A `.crt` certificate
      still opens as a certificate. A type already set to VICE stays with
      VICE. (Only tested in throwaway folders.) (APP-20, #87, v1.0.17)
- [ ] **34.** After `sh packaging/install.sh`: `man s64val` opens in a new
      shell, and Tab completes options and subcommands (`s64write <Tab>`,
      `s64val --<Tab>`, a file name with spaces) in your own bash. (CLI-09,
      #92, #94, v1.0.18)
      Checked automatically 2026-12-08 in a scratch bash: `man -l`
      renders the pages; `s64write <Tab>`, `s64val --<Tab>` and a name
      with a space complete. Still to try: after install.sh, in your own
      bash.
- [ ] **36.** Drop a folder of your own files on the window (on X11), and try
      File > New > Disk from Folder…: the disk should list them in name order
      with sensible names and types, and load in VICE. (EDIT-20, #111,
      v1.0.20)

- [ ] **97.** With Sector64 open, double-click a disk image in your file
      manager, once with the window in view and once with it on another
      workspace: the file should open as a tab, and you should be able to
      tell where it went. How your desktop shows a window that wants
      attention is its own setting, so only you can say if it's enough.
      (APP-55, #186, unreleased)

### Your collection

You need: disks, archives and pictures from real life, which the tests
can't have.

- [ ] **37.** Preview a few PETSCII art files from your collection that are
      plain screen dumps (1000, 2000 or 2002 bytes): they should look as on
      the C64, in the right character set once you pick it. (VIEW-12, #118,
      v1.0.20)
- [ ] **38.** File > Export Directory ▸ Picture (PNG) on a few disks,
      including one with PETSCII directory art: it should look like the C64
      screen. (VIEW-17, #114, v1.0.20)
- [ ] **40.** Run Disk Health on protected G64s from your collection (ones
      known to use extra tracks, half tracks or duplicate sectors): the report
      should name them, and a clean G64 should have nothing extra. (DISK-12,
      #103, v1.0.19)
- [ ] **41.** Run Tools > Disk Health on a few copy-protected originals from
      your collection (G64 dumps, and D64s with error tables). Do the read
      errors and "signs of copy protection" match what you know about those
      disks? (DISK-10, #90, v1.0.18)
- [ ] **42.** Run it on clean disks: no warnings, and the notes make sense.
      (DISK-10, #90, v1.0.18)
- [ ] **43.** Open a disk of real Koala Painter, Art Studio, Advanced Art
      Studio or Doodle! pictures and press Ctrl+G. Every picture should show,
      and none of the other files. (Only made-up pictures have been tested.)
      (APP-21, #91, v1.0.18)
- [ ] **89.** Open real FLI, AFLI, Drazpaint, Amica Paint, Hires Manager and
      packed Koala (`.gg`) pictures, if you have any, and press Ctrl+G: each
      shows, with the right program's name. Their layouts come from published
      documents, and only made-up files have been tried; the packed Drazpaint
      layout is the least sure. (VIEW-15, #170, v1.0.24)
- [ ] **90.** Pick one of your own machine-code programs, choose DIS, then
      Save as Source for 64tass, and build the file with the command at its
      top. The PRG it makes should match the original (`cmp`), and the labels
      and names should read sensibly. Try the ACME choice too (`acme -f cbm`),
      though both assemblers already pass the automatic test.
      (VIEW-16, #171, v1.0.24)
- [ ] **92.** List one of your own programs that has machine code after its
      BASIC (a game with a `SYS` line), change the BASIC without making it
      longer, Replace on Disk, and run it: it should start as before. Then
      renumber a long BASIC program of your own and run that. The renumbering
      matches a C128's and a Plus/4's own RENUMBER in the automatic test, and
      the kept code is checked byte for byte, but only made-up programs have
      been tried. (EDIT-09, #177, v1.0.25)
- [ ] **44.** Open an X64 from an old collection, change it, save it, and
      check it still opens in the program it came from. (FMT-18, #86, v1.0.17)
- [ ] **45.** Open the CRT files in your collection. The hardware names and
      banks should look right, and an extracted bank should match what you
      expect. (FMT-17, #85, v1.0.17)
- [ ] **81.** Open the NIB and NBZ files in your collection: each lists its
      files, and Tools > Disk Health reports on it. Those checked here were
      made by `nibconv`, not read from a floppy by `nibread`. (FMT-23, #153,
      v1.0.23)

### VICE, or a C64

You need: programs of your own in VICE or on the real machine.

- [ ] **46.** Re-lay a well-used disk from your collection (Tools > Re-lay
      Disk) and save it under a new name. Every program should still load and
      run in VICE, and the Disk Map should show the files together near the
      directory. (DISK-11, #98, v1.0.19)
      Checked automatically 2026-12-08: hd-utilities (24/24 files
      identical per `c1541`, validate unchanged, HD-TOOLS.64 loads) and
      Altered Beast (42/42, AUTOLOAD loads). Still to see: the Disk Map,
      and a disk of your own.
- [ ] **47.** Copy a REL file (a database or address book from a real disk) to
      another disk with F5, then use it from the program that made it, in VICE
      or on a real C64. Its records should read and write as before. (EDIT-08,
      #89, v1.0.18)
      Checked automatically 2026-12-08: a REL file copied with F5 read
      back by position (20 records, no errors) in x64sc. Still to try:
      the program that made it.
- [ ] **48.** Open a real Lynx archive holding a REL file, copy it (F5) onto a
      disk, and use it in the program it belongs to (on a C64 or in VICE): its
      records should read as before. (EDIT-19, #107, v1.0.20)
- [ ] **49.** Put a REL file into an LNX with Sector64, then unpack it with
      the real Lynx (or Ultimate Lynx) on a C64 or in VICE: the REL file
      should come out with its records and record length. (EDIT-17, #102,
      v1.0.19)
- [ ] **50.** Unpack a real Lynx archive holding a REL file with Sector64: its
      records should read right. (EDIT-17, #102, v1.0.19)
- [ ] **51.** Add a `.R00` REL file (from PC64 or another tool) and read its
      records in the program that uses it. (EDIT-16, #100, v1.0.19)

### GEOS

You need: a GEOS boot disk, in VICE or on a C64.

- [ ] **52.** Convert a GEOS disk from your collection to a D81 (and a 1541
      GEOS disk to a D71), then boot the new one in GEOS: the desktop should
      see it as a GEOS disk, with every file's icon, and its border. (FMT-20,
      #101, v1.0.19)
- [ ] **53.** Add a few GEOS applications from your collection as `.cvt` files
      to a GEOS disk, then boot it in GEOS: they should show their icons and
      run. (EDIT-16, #100, v1.0.19)
- [ ] **54.** Re-lay a GEOS disk, then boot it in GEOS: the desktop, its files
      and the border should be as before. (DISK-11, #98, v1.0.19)
- [ ] **55.** With a GEOS boot disk of your own in VICE: copy a GEOS
      application and a geoWrite or geoPaint document onto another GEOS disk
      with Sector64. GEOS should show their icons, the application should run,
      and the document should open whole. (EDIT-08, #89, v1.0.18)
- [ ] **93.** On a copy of a GEOS disk with a geoWrite document of several
      pages: break one page's chain in the sector editor (change a link to a
      track that isn't there), run Tools > Validate / Repair, then open the
      document in GEOS. The other pages should be whole, and GEOS shouldn't
      complain about the disk. By hand because no test here can run GEOS
      itself: the tests only check the file's blocks. (DISK-07, #178,
      v1.0.25)

### CMD disks

- [ ] **94.** If you have (or can make with real CMD tools or an emulator
      of your own) a DHD hard-drive image, a D1M or a D4M: open it. The
      Partition box should list the partitions with their right names and
      kinds, and each should show its files. By hand because no such file
      was to hand and nothing here makes one: the tests use images built
      from the published layout. (FMT-25, #179, v1.0.25)

You need: CMD disk images with subdirectories, and a CMD drive (or VICE
with CMD's ROM).

- [ ] **56.** If you have CMD disk images with subdirectories (from an
      FD-2000/4000 or a CMD HD): `s64ls` should list every subdirectory's
      files as `DIR/NAME`, `s64extract` should get one by its path, and
      `s64val --health` and Validate / Repair should find nothing lost. No
      real one was available to check against: the tests build subdirectories
      from CMD's published layout. (FMT-14, #99, v1.0.19)
- [ ] **57.** With a real CMD drive (or VICE with CMD's ROM), make a
      subdirectory with `@MD:NAME`, save a file into it, and check Sector64
      reads it. (FMT-14, #99, v1.0.19)
- [ ] **58.** On a real CMD disk image with subdirectories (from an
      FD-2000/4000 or a CMD HD), open a subdirectory, add a file there, rename
      and delete one, save, then read the disk on the real drive (or a CMD
      emulation): the files should be in that subdirectory, and the drive's
      validate should change nothing. (FMT-21, #108, v1.0.20)
- [ ] **59.** F5 a subdirectory from a real CMD disk image onto another CMD
      disk, save, and read it on the real drive (or a CMD emulation): the
      subdirectory and everything in it should be there, and the drive's
      validate should change nothing. (FMT-22, #109, v1.0.20)
- [ ] **61.** Re-lay a well-used CMD disk image from your collection (with
      subdirectories if you have one), save it as a new file and use it on the
      real drive or in VICE: every program should load, subdirectories should
      open, and the drive's validate should change nothing. (DISK-13, #110,
      v1.0.20)
- [ ] **62.** Add a file to a CMD disk with Sector64 and check on a real CMD
      drive (or its own directory listing) that it's where the drive would
      have put it, from track 1 sector 64 on. (DISK-13, #110, v1.0.20)

### Tape

You need: a TAPuino, or another player that plays TAP files, or a
datasette and a way to record one.

- [ ] **84.** File > Convert To > TAP on a disk with two or three programs,
      put the TAP on the player, and `LOAD` each on a C64: they load and run.
      VICE loads them; this is for a real tape port. (FMT-27, #162, v1.0.24)

### Flash cartridge

- [ ] **100.** Make an EasyFlash cartridge of a disk's programs (File > Make
      EasyFlash…) and start it from your flash cartridge or the C64
      Ultimate: pick programs with the keys and a joystick in port 2. Hold
      RUN/STOP, then C=, while switching on: each should go straight to
      BASIC. It has only been tried in VICE, which can't be told to hold a
      key. (FMT-30, #190, unreleased)
You need: a C64 with an EasyFlash, Kung Fu Flash, Ultimate or similar.

- [ ] **85.** File > Make Cartridge… on a small BASIC program and on a
      one-file game that begins with a SYS line: each CRT starts its program
      when the C64 is switched on, and again after a reset. VICE starts them;
      this is for a real C64. (FMT-29, #163, v1.0.24)
- [ ] **95.** Tools > Send to Ultimate…: type your C64 Ultimate's address
      and click Test (it should name the machine and its firmware). Select a
      program and click Run: it should start on the C64. Open a D64 and click
      Mount, then `LOAD"$",8` on the C64 should list that disk. If you can,
      try a D81 too, and a wrong address (it should say it couldn't reach
      the Ultimate within a few seconds). By hand because the tests talk to
      a stand-in written from the firmware's published API. The requests
      themselves have run on a real C64 Ultimate (firmware 1.1.0: it named
      itself, ran a program and took a D64 in drive A); the window, a D81
      and loading from the mounted disk haven't. (TOOL-04, #180, v1.0.25)

### SD card devices

You need: an SD2IEC, a Pi1541 or a Kung Fu Flash, and its SD card.

- [ ] **86.** File > Export for a Device… for the one you have, from a folder
      with long names, a G64 and an LNX in it: on the C64 every name shows in
      full and loads, and the images open. No emulator runs these devices'
      own firmware. (TOOL-06, #164, v1.0.24)

### VICE on Windows or a Mac

- [ ] **87.** With VICE there: Tools > Run in VICE on one program, then on
      another with that VICE still open: the second runs in the same window.
      Tested on Linux by a test; there's no VICE for Windows or macOS in the
      automatic builds. (TOOL-05, #165, v1.0.24)

### Real drives

You need: a C64 or C128 with its drives, and the ZoomFloppy. For 10-12,
the three scratch disks Sector64 wrote for TOOL-03: keep them for this.

- [ ] **63.** If you have a 1541 and a ZoomFloppy or XUM1541: write a disk
      Sector64 made, with files written and directory edits (rename, reorder,
      a separator), using OpenCBM's `d64copy`. LOAD"$",8 and load a program on
      a real C64. This is also groundwork for TOOL-03. (TOOL-03 groundwork)
- [ ] **64.** With a fast loader you use on a real 1541 (JiffyDOS, an Action
      Replay or similar), load a big program that Sector64 copied onto a fresh
      disk, and the same program saved by the C64 itself: they should take
      about as long. (With the stock KERNAL any layout loads at about the same
      speed, as measured in VICE; fast loaders are where it shows.) (EDIT-18,
      #97, v1.0.19)
- [ ] **65.** On a real 1541, load a program from a well-used disk before and
      after re-laying it: it should load at least as fast afterwards.
      (DISK-11, #98, v1.0.19)
- [ ] **10.** The 1541's scratch floppy ("UNDO TEST"): `LOAD"HELLO",8` and
      `RUN` prints HELLO FROM SECTOR64. (TOOL-03, #124, v1.0.22)
- [ ] **11.** The 1571's scratch floppy ("SECTOR64 D71", with files on both
      sides): `LOAD"HELLO",8` and `RUN` prints HELLO FROM SECTOR64 ON A 1571.
      (TOOL-03, #124, v1.0.22)
- [ ] **12.** The 1581's scratch disk ("SECTOR64 -B"): `LOAD"HELLO",8` and
      `RUN` prints HELLO FROM SECTOR64 ON A 1581, WRITTEN WITH -B. (TOOL-03,
      #124, v1.0.22)
- [ ] **18.** If you have a SpeedDOS or DolphinDOS drive (or a ROM for one in
      VICE): File > New > Disk Image…, D64/40 in that DOS, add files past 664
      blocks, write it to a floppy (or attach it in VICE), and LOAD"$",8: it
      shows 749 less what you used, and the files on tracks 36-40 load.
      (FMT-26, #141, v1.0.22)
- [ ] **19.** The other way: a floppy formatted to 40 tracks by that DOS, with
      files on it, read with Read from Drive as "D64, 40 tracks": Disk
      Health's Tracks 36-40 names the DOS, and a file added in Sector64 loads
      on the drive. (FMT-26, #141, v1.0.22)
- [ ] **20.** If you have one: G64 on a 1541 with an XP1541 parallel cable.
      (TOOL-03, #124, v1.0.22)
- [ ] **78.** With the 1571 connected: Format Disk in 8… as "1571, both
      sides" on a scratch floppy, then Directory shows 1328 blocks free.
      Needs you because the drives are connected one at a time. (TOOL-10,
      #152, v1.0.23)
- [ ] **79.** The same with the 1581 and a scratch disk, as "1581": 3160
      blocks free. (TOOL-10, #152, v1.0.23)
- [ ] **80.** Put a write-protect tab on a scratch floppy in the 1541 and
      format it, as 35 tracks and then as 40: each fails and says it's
      write-protected. Needs you for the tab. (TOOL-10, #152, v1.0.23)
- [ ] **82.** With the 1571 connected, read a copy-protected floppy as a G64
      with "Keep the NIB too" ticked: both are saved, both open, and Tools >
      Disk Health says the same of each. Needs the 1571, as nibread can't use
      the 1541 without a parallel cable. (TOOL-08, FMT-23, #154, v1.0.23)
- [ ] **83.** With the 1571 connected, open a D64 with bad sectors in its
      error table, File > Convert To > G64, open that G64 and write it to a
      scratch floppy. Read the floppy back as a D64: Disk Health names the
      same bad sectors. Needs the 1571, as nibwrite can't use the 1541
      without a parallel cable. (FMT-24, #157, v1.0.23)

### Windows PC

You need: a real one: Wine and CI do the rest.

- [ ] **66.** Use the Windows zip on a real PC for a session: open, edit and
      save, drag and drop, Run in VICE, the Disk Health and Gallery windows.
      CI only builds it. (every Windows build)
- [ ] **69.** On Windows (a real one, not Wine), unpack the first signed
      release after this one ships, wait for the next, and use Help > Check
      for Updates > Download and Install, then Restart Now: the new version
      should start, and the folder should have no `.sector64-update-*` folders
      left a start later. (APP-26, #122, v1.0.21)

### Mac

You need: a real one: CI only builds it and takes a screenshot.

- [ ] **71.** The Apple Silicon build has never been tried by hand: open a
      disk, extract, edit and save, Run in VICE, file dialogs, drag and drop.
      (APP-09)
- [ ] **72.** The Intel build on a newer macOS than 14 (Sonoma). (APP-09)
      CI starts the app, screenshots it and runs the tools on macOS 15
      (Apple Silicon and Intel) and macOS 26 on every packaging change;
      this is for a person using it there.
- [ ] **73.** The same on a Mac, once with Sector64.app in its unpacked folder
      and once moved to Applications. macOS may ask again whether to open it.
      (APP-26, #122, v1.0.21)

Next free number: 96.

## Done

### Tried on Windows 11, 2026-12-29 (#183)

On a new Windows 11 with nothing installed. Starting Sector64 there found
APP-57 (no window without a Vulkan driver); these used the fixed build.

- [x] **68.** On a real Windows PC: run `register-file-types.cmd`, then
      double-click a `.d64`. "Open with" offers Sector64, and
      `unregister-file-types.cmd` undoes it. (Only tested under Wine.)
      (APP-20, #87, v1.0.17)
      ✓ 2026-12-29: the script registers every type, opening a `.d64` by
      its type starts Sector64 with the disk in it (Explorer's own "Open
      with" list wasn't looked at), and
      `unregister-file-types.cmd` takes it all out again.
- [x] **70.** After the first signed release, download one package and its
      `.minisig` on another machine (or Windows/macOS with minisign installed)
      and check it as the README says: it should verify, with the comment
      naming that version and file. (APP-27, #121, v1.0.21)
      ✓ 2026-12-29 (on Linux): the v1.0.24 Windows zip verifies as the README says,
      and the comment names that version and file.
- [x] **88.** F11 and Alt+Enter each fill the whole screen, taskbar included,
      and go back to the window's old size and place. Quit while full screen:
      the next start is in a window of the old size. Under Wine the window did
      as it was told, but Wine's window handling isn't Windows'. (APP-48, #168,
      v1.0.24; then every Windows build)
      ✓ 2026-12-29: all of it works. Ask again only if the window code
      changes.

### Automated 2026-12-20 (#173)

These moved here when tests took them over. Writing them found three
bugs, fixed in the same PR (APP-49 in `docs/FEATURES.md`).

- [x] **21.** On a computer without C64 Pro Mono (or the Windows zip on a
      fresh machine), the window is in the C64 font, and File > Export
      Directory > Picture (PNG) works. (APP-40, #140, v1.0.22)
      ✓ checked automatically 2026-12-20 (#173): a GUI test runs itself again
      with an empty home folder and no fontconfig fonts
      (`without_c64_pro_mono_the_built_in_font_is_used`); the built-in font
      draws, and the directory picture is the one it draws.
      `packaging/check-wine.sh` runs the same test in a fresh Wine prefix
      (the Windows search).
- [x] **23.** Turn on "Once a day" and start Sector64 on two days: it checks
      on the second, and stays quiet when there's nothing new. (APP-26, #122,
      v1.0.21)
      ✓ checked automatically 2026-12-20 (#173):
      `once_a_day_checks_on_the_next_day_and_is_quiet_with_nothing_new`
      starts the app on two days against a fake server.
- [x] **26.** Edit a large file (100 KB or more on a D81): scrolling and
      typing should stay smooth. (EDIT-15, #116, v1.0.20)
      ✓ checked automatically 2026-12-20 (#173):
      `the_hex_editor_stays_quick_on_a_large_file`: a 100 KB file costs what
      a 10 KB one does, typing included (0.3 ms a frame, optimised).
- [x] **28.** Try it on a large file (a D81 file of 100 KB or more) and check
      the window stays responsive while scrolling. (VIEW-13, #115, v1.0.20)
      ✓ checked automatically 2026-12-20 (#173):
      `compare_bytes_stays_quick_on_a_large_file`. It found the byte view
      took 32 ms a frame on 100 KB (optimised); fixed, now 0.2 ms.
- [x] **30.** Look and feel: the window at a small and a large window size,
      the verdict at the top, and Esc closing it. (DISK-10, #90, v1.0.18)
      ✓ checked automatically 2026-12-20 (#173):
      `disk_health_fits_small_and_large_screens_with_the_verdict_first` (480
      × 360 and 1600 × 1000); Esc in
      `esc_closes_every_window_in_the_registrys_order`. It found the window
      ran off a short screen; fixed.
- [x] **31.** Click a thumbnail: the file is selected and shows full size in
      the PIC preview, in dual-pane view too. (APP-21, #91, v1.0.18)
      ✓ checked automatically 2026-12-20 (#173):
      `clicking_a_thumbnail_selects_it_and_shows_it_in_the_preview` clicks
      the thumbnail where it's drawn, from dual-pane view.
- [x] **32.** Resize the gallery window. Then add, delete or undo a file while
      it's open: the thumbnails follow. (APP-21, #91, v1.0.18)
      ✓ checked automatically 2026-12-20 (#173):
      `the_gallery_resizes_and_follows_the_listing` drags the window's
      corner, then adds, deletes and undoes. It found the window couldn't be
      made narrower (four thumbnails to a row whatever its width) and ran off
      narrow screens; fixed.
- [x] **35.** zsh and fish, if you use them. Neither is installed here, so
      their completions have never been run. (CLI-09, #92, #94, v1.0.18)
      ✓ checked automatically 2026-12-20 (#173): `zsh_completions_complete`
      (zsh on a pseudo-terminal) and `fish_completions_complete`; both shells
      are installed here now.
- [x] **39.** Open the PETSCII export (or `s64ls --petscii`) in a PETSCII
      editor or viewer you use, and print it on a C64 (as a SEQ): it should
      show the listing as LIST does. (VIEW-17, #114, v1.0.20)
      ✓ checked automatically 2026-12-20 (#173):
      `tests/vice_dirlisting_seq.rs` prints the export from a SEQ file on a
      C64 in VICE: the screen is LIST's, directory art included.
- [x] **60.** Convert a real CMD disk with subdirectories to a D81 and load a
      program from it by its path name (`LOAD"TOOLS/EDIT",8`) on a C128 or in
      VICE. (FMT-22, #109, v1.0.20)
      ✓ checked automatically 2026-12-20 (#173): `tests/vice_cmd_to_d81.rs`:
      the 1581's own DOS in VICE loads `TOOLS/EDIT` from the converted D81,
      byte for byte.
- [x] **67.** On Windows, in `cmd.exe` (which doesn't expand `*`), run `s64ls
      games\*.d64` and `s64conv -d out --to d81 games\*.d64`: each file should
      be listed and converted. (CLI-11, #112, v1.0.20)
      ✓ checked automatically 2026-12-20 (#173): `packaging/check-wine.sh`
      runs both commands in Wine's `cmd.exe`, which leaves `*` alone as
      Windows' does.
- [x] **74.** macOS Terminal (bash 3.2 or zsh) with the Mac download's tools.
      (CLI-09, #92, #94, v1.0.18)
      ✓ checked automatically 2026-12-20 (#173): `packaging/check-macos.sh`
      now runs the tools in `/bin/bash` (3.2) and `/bin/zsh` on every CI Mac,
      after README-MACOS's `xattr` command.

### APP-34: the toolbar (#131, v1.0.22)

Checked from here: screenshots with nothing open and with a disk open
and the preview on; a test clicks each icon and hides the row.

- [x] **1.** Open a disk and select a file, then hover over the New, Extract,
      eye (preview) and panes icons, and over Save after a change: each shows
      its name and shortcut. (Open and the greyed Save were checked
      automatically 2026-12-08.) (APP-34, #131, v1.0.22)
      ✓ passed by hand 2026-12-11.
- [x] **2.** Look at the six toolbar icons: they read as Open, Save, New Disk,
      Extract, Preview and Dual Panes. Is any one unclear? (APP-34, #131,
      v1.0.22)
      ✓ passed by hand 2026-12-11.
- [x] View > Toolbar hides it; restart: still hidden. Reset Appearance
      brings it back.
      ✓ checked automatically 2026-12-08: hidden, restart: still hidden;
      Reset Appearance brought it back (headless session, settings file
      checked).

### APP-33: the Settings window (#130, v1.0.22)

Checked from here: screenshots at 100% and 150% text, and tests for
saving, old and bad settings files, Reset Appearance, Ctrl+, and the
text size following Ctrl+Plus.

- [x] At a large text size in a small window, the box scrolls and Close
      stays in view.
      Checked automatically 2026-12-08: at 150% in a 900×600 window the
      box ran off both sides of the screen (APP-36, fixed in #133);
      after the fix it fits at 150% and 200%.
      ✓ a test covers it now:
      `settings_fits_a_small_window_at_a_large_text_size`.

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

### APP-31, APP-32: start screen buttons, the update question (#129, v1.0.22)

Checked from here in screenshots: the start screen with and without
recent files, and "42 files in …" after opening; tests click New Disk…
and check the question waits while a file is open.

- [x] **3.** Start Sector64 with nothing open: **Open…** reads as the main
      button, and the line under SECTOR64 says what the program is for.
      (APP-31, APP-32, #129, v1.0.22)
      ✓ passed by hand 2026-12-11.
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

### APP-29, APP-30: plain open errors, empty disks (#128, v1.0.22)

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

### FMT-26: 40- and 42-track D64s (#141, v1.0.22)

Checked from here: VICE's `c1541` reads back files Sector64 wrote across
tracks 36-40 under both layouts, and on 42-track images; the New Disk
dialog's choices and sizes by tests. `c1541` knows neither extended BAM,
so the layouts come from the published format: only a real SpeedDOS or
DolphinDOS drive can say they're right.

- [x] **4.** File > New > Disk Image…: the three D64/40 choices sit indented
      under "D64/40  40 tracks:", and hovering over each explains it. (FMT-26,
      #141, v1.0.22)
      ✓ passed by hand 2026-12-11.

### APP-40: the built-in C64 font (#140, v1.0.22)

Checked from here: screenshots of the window in both fonts (the same
size and layout; Unscii's 1 has a base) and of Settings; every PETSCII
glyph pixel for pixel; the choice kept and reset by tests.

- [x] **5.** Tick Edit > Settings > Use the built-in C64 font: the window
      redraws in it straight away, and the line under says "Drawn in the
      built-in C64 font." Leave it ticked for the next check. (APP-40, #140,
      v1.0.22)
      ✓ passed by hand 2026-12-11.
- [x] **6.** With the built-in font still on, open a disk with directory art
      (a demo or a game disk): the graphics characters look right. Then untick
      the font: back to C64 Pro Mono. (APP-40, #140, v1.0.22)
      ✓ passed by hand 2026-12-11.

### CLI-11, CLI-13: `s64val -r` over a whole collection (#112, v1.0.20; #136, v1.0.22)

Checked from here: an automatic run over the samples found CLI-13.

- [x] **9.** Run `s64val -r` over your whole collection and see that the
      report is readable and the exit status right (1 if any disk has a
      problem). (CLI-11, #112, v1.0.20)
      FAILED 2026-12-08 (automatic run over the samples): every disk
      checked fine, but each archive in the folder (.ARC, .lnx, .tap,
      .p00 …) printed "unknown D64 image size" and made the exit status
      1, so a collection with archives always fails. Bug CLI-13.
      Fixed in #136: archives are left out of a folder; try it again on
      your collection.
      ✓ passed by hand 2026-12-11.

### APP-45: answering while a file window is open (#148, v1.0.22)

Checked from here: a stand-in file window that answers after 6 seconds,
before (stuck) and after (kept answering); tests for cancelling, Save
first, and quitting with a new disk in each pane.

- [x] **76.** Choose File > Open and leave the file picker open for half a
      minute, then pick a disk: Sector64 dims and says what it's waiting
      for, no "not responding" window appears, and the disk opens. Then
      cancel one: Sector64 is as it was. (APP-45, #148, v1.0.22)
      ✓ passed by hand 2026-12-11.
- [x] **77.** Make a new disk, add a file and quit: choose Save first, and
      save it in the file picker. Sector64 closes, and the disk opens
      again with the file on it. (APP-45, #148, v1.0.22)
      ✓ passed by hand 2026-12-11.

### APP-44: answering while hidden on another workspace (#146, v1.0.22)

Checked from here: the window hidden on a headless Wayland desktop with
the NVIDIA driver, before (stuck) and after (kept drawing).

- [x] **75.** Open a disk in Sector64, switch to another workspace for half a
      minute and come back; do it a few times. No "not responding" window
      appears, and scrolling and menus are as smooth as before. (APP-44,
      #146, v1.0.22)
      ✓ passed by hand 2026-12-11.

### APP-38, APP-39: long notices, the start screen beside the preview (#138, v1.0.22)

Checked by tests from the drawn layout (the text's position on screen),
not by eye.

- [x] **7.** Open a cut-short or damaged file: the notice at the top right
      wraps onto several lines inside the window. (APP-38, APP-39, #138,
      v1.0.22)
      ✓ passed by hand 2026-12-11.
- [x] **8.** With nothing open, turn the preview pane on (Ctrl+P), set Edit >
      Settings > Text size to the largest and make the window narrow, then
      short: Open… and New Disk… sit one above the other, left of the preview
      pane; the SECTOR64 logo goes when there's no room for it and comes back
      when there is, without flickering. (APP-38, APP-39, APP-42, #138,
      v1.0.22)
      ✓ passed by hand 2026-12-11.

### TOOL-03: real drives (#124, v1.0.22)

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

- [x] **16.** Read a floppy with a bad sector (or a copy-protected one) as a
      D64: it finishes, and Tools > Disk Health shows the read errors.
      (TOOL-03, #124, v1.0.22)
      FAILED 2026-12-11 with a 35-track floppy read as 40 tracks: it hung
      on track 37. Bug TOOL-11.
      ✓ passed 2026-12-16, run from here on the real 1541 with TOOL-11's
      fix: that floppy reads in 100 seconds, and with track 30 wiped it
      finishes in 170 and the report names track 30's sectors, no others.
- [x] **13.** Open Tools > Real Drive… and read a disk: it's clear what each
      button does, the output scrolls along as the tool runs, and the progress
      bar moves. (TOOL-03, #124, v1.0.22)
      ✓ passed by hand 2026-12-11.
- [x] **14.** With a scratch floppy in the drive: Write to Drive asks first;
      so do the commands `V0` and `N0:TEST,01` (say no). `I0` goes straight
      through. Start a write and Cancel it: it says it was cancelled.
      (TOOL-03, #124, v1.0.22)
      ✓ passed by hand 2026-12-11.
- [x] **17.** Unplug the ZoomFloppy and click Status: it says it failed, in
      words you can act on. (TOOL-03, #124, v1.0.22)
      ✓ passed by hand 2026-12-11.
- [x] **15.** In Tools > Real Drive…, Write to Drive on a 1581 scratch disk
      with a D81 open: the progress counts only the disk's used blocks.
      (TOOL-03, #124, v1.0.22)
      ✓ passed by hand 2026-12-11.
