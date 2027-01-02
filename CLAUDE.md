# Sector64 — notes for Claude

Clean-room, **zero-dependency** Rust toolkit for Commodore disk images and
archives:
- core library (`src/`)
- 15 CLI tools (`src/bin/`, documented in `CLI.md`)
- an egui GUI in `gui/` (separate workspace member)

It runs on Linux, Windows and (experimental) macOS. Releases are on GitHub
(`gsargent70/Sector64`; latest v1.0.26). Licence: MIT OR Apache-2.0.

## Build / run / test

- Rust **1.90.0** is pinned in `mise.toml`. With mise active in the repo,
  plain `cargo` works. Otherwise:
  `C=$(mise where rust@1.90.0); env -u CARGO_HOME -u RUSTUP_HOME PATH="$C:$PATH" CARGO_TARGET_DIR=target cargo <cmd>`
  (keep `$PATH` so `gh` stays reachable).
- `default-members = ["."]`: a bare `cargo build`/`cargo test` builds only
  the core library and CLI tools. The GUI needs `-p sector64-gui`.
- Before every PR, run:
  - `cargo clippy --workspace --all-targets`: must be clean.
  - `cargo check --release -p sector64-gui`: must build. Debug-only code (`debug_hooks`) hides
    release mistakes, and CI only runs for packaging changes and tags.
  - `cargo test --workspace`
  - rustfmt **on the files you touched**. `main` is not yet fully
    rustfmt-clean (e.g. `examples/`; the GUI crate is), so
    `cargo fmt --all --check` fails on lines you didn't write. Don't
    reformat unrelated code in a feature PR.
- **GUI dependencies are pinned for the 1.90 MSRV:** eframe 0.29 (default
  features off) and rfd 0.15. Don't bump them without checking
  `rust-version`. The eframe features are deliberate:
  - `wayland`/`x11`: without `wayland`, egui-winit ignores `with_app_id`
    and the window class is empty.
  - `wgpu`, Windows only (`[target.'cfg(windows)']`): the GUI renders with
    wgpu there (`Renderer::Wgpu` in `main()`), because glow aborts on
    machines without an RGBA8 GL pixel format (seen under Wine). Linux
    keeps glow. eframe leaves wgpu's own features off, so
    `gui/Cargo.toml` names `wgpu` too, for `dx12` (APP-57): without it
    only Vulkan is built in, and a PC without a Vulkan driver gets no
    window. Wine has Vulkan, so it can't show this.
- **vsync is off on Linux (APP-44).** With it, NVIDIA's Wayland driver
  blocks `swap_buffers` on the UI thread while the window is hidden on
  another workspace, and Hyprland says the program isn't responding.
  `FramePacer` (`main.rs`) limits drawing to 120 frames a second instead;
  without it `ui.spinner()` draws flat out.
- **File windows go through `App::ask` (`ask.rs`, APP-45)**, with what to
  do next as a closure: never call rfd's `pick_file()` and the like
  anywhere else (a test checks), since they block the UI thread and the
  desktop says the program isn't responding. Linux runs them on a thread;
  Windows and macOS in place. While one is open, `hold_input` drops input
  and opened files and drive results wait, so the panes can't change under
  the question. "Save first" is `App::save_first`, a step at a time, as
  each save may ask. Tests answer with `app.answer(paths)`.
- **Tabs (APP-25, `tabs.rs`):** `App::pane` and `App::back` are the tabs
  that show; each side's others wait in `App::tabs` and `App::back_tabs`.
  Change sides with `swap_sides`, never by swapping `pane` and `back`
  alone, and go through `panes()` or `unsaved_slots()` for anything about
  every open disk. Whatever puts something new in a pane calls
  `empty_tab()` first (opening does, in `tab_for`), so nothing open is ever
  replaced. A window or dialog about the showing pane's contents is closed
  in `leave_pane`; a question about it is withdrawn in `drop_questions`.
  `Pane::id` tells two new, unnamed disks apart (`sector_source`), and a
  frame's local copies (the filter) go back only if the same pane still
  shows. A file is open once: `tab_with` looks on both sides by the real
  path, and `save_to` asks `open_elsewhere` first, or one tab's Save would
  undo the other's.
- **Quitting (APP-63, `unwritten.rs`):** the Sector and Hex Editors hold
  changes of their own, apart from the pane's. `App::unwritten` is what
  quitting would lose from them; another editor that holds changes back
  goes there too. `Save first` writes them with `with_slot`, so each goes
  to the pane it came from. `source_of` and `hex_source_of` name that pane
  (and its partition and CMD directory); Save As carries them over. A frame holds the Hex Editor apart from
  `self`, so a window that needs it takes it as an argument.
- **One running copy (APP-55, `one_copy.rs`):** `main()` looks for a
  running copy before eframe starts and hands it the files. The settings
  folder holds `running.lock` (locked while one listens) and
  `running.json` (its port and secret). To try it by hand, give both
  copies the same throwaway `HOME`/`XDG_DATA_HOME` and the same invisible
  desktop; a copy with your own settings folder would send files to the
  user's open window.
- **Drag-and-drop on Linux:** winit 0.30 has no drag-and-drop on Wayland, so
  the GUI only receives drops on X11. `SECTOR64_X11=1` makes `main()` start
  the window on X11 (XWayland under Wayland) via `with_x11()`; that's why
  `gui/Cargo.toml` names `winit` directly (Linux only, the same 0.30 eframe
  uses). Drops add files when an editable disk/new archive is open, and open
  the first file otherwise.
- The GUI pins its C64 style to **both** egui themes and forces dark mode
  (`apply_theme`). Otherwise a light-themed OS reverts it to egui's
  stock light style.
- **Colours (APP-22, `theme.rs`):** ask for a colour by its use
  (`c64::bg()`, `c64::accent()`), never a literal, so it follows the theme.
  What's drawn from a disk uses `c64_color` instead, in the palette in use
  (APP-56, `palette.rs`), so anything that caches those pixels keeps
  `palette::current()` in its key. The theme in use is a
  thread-local. `c64::accent()` fills carry `bg()` text; `select()` and
  `accent_dim()` fills carry `text()` or `bright()`.
- **Window width (APP-08, `grow.rs`):** `fit_window`, at the end of each
  frame, sees the preview or second pane go on or off, however it was done,
  and resizes the window. `SECTOR64_DEBUG=grow=6` toggles the preview on
  and off by itself for a live check (don't add `mode=`, which turns it on).
- **Saving (APP-60):** write a file the user chose with `savefile::save`,
  never `std::fs::write`, which cuts the old one short when the disk is
  full. (`device.rs` and `catalog.rs` have their own `.part` files.)
- **Changing a disk (DISK-25):** a core edit of more than one step runs in
  `Disk::atomic`, which puts back every byte on an error; bytes change
  only through `block_mut`, `bam_set` and `recount_track`, which tell it.
  In the GUI, several core edits in one step go through `edit_disk`, which
  does the same. A 1581 partition (`is_1581_partition`) isn't a file:
  its blocks are a run, not a chain.
- GUI layout: `gui/src/main.rs` holds the state types (`App`, `Pane`,
  `Act`…) and `main()`; `actions.rs` is `App::apply` and the operations,
  `frame.rs` is `App::frame_ui` (one frame), `windows.rs` the floating
  windows and dialogs (one method each, called by `frame_ui`), and
  `listing`, `preview`, `tools`, `basic_ui`, `dialogs`, `files`, `vice`,
  `drive`, `drive_ui`, `widgets`, `update`, `update_ui`, `settings_ui`
  (Edit > Settings…, the text size, Reset Appearance) and `toolbar`
  hold the rest.
  Modules `use crate::*`; shared items are `pub(crate)`. Tests are in
  `tests/`, one module per area (`asking`, `basic_editor`, `layout`,
  `previews`, `opening`, `editing`, `tool_windows`, `updating`,
  `real_drive`, `preferences`, `several_tabs`);
  helpers more than one area uses are in `tests/mod.rs`. Test modules mustn't share a name
  with a crate module (`update`, `drive`, `preview`…): the test module
  would shadow it in every sibling's `use super::*`. Floating windows are
  listed once in `windows.rs`: `Win::ESC_ORDER` (front first) and
  `App::is_open`/`close_window`, which Esc uses; a new window goes there,
  with its flag in `App::windows` unless it keeps its own state (Health,
  Real Drive, Updates); any listing change goes through `Pane::refresh`,
  which drops the previews, disk map, marks and rename.
- **Update checker (APP-26):** `gui/src/update.rs` is the logic (cadence,
  version compare, GitHub/itch answers, how this copy was installed,
  minisign check, unpacking the .tar.gz/.zip with the core's inflate and
  ZIP reader, installing with rollback); `update_ui.rs` is the windows and
  background threads. With Send to Ultimate (below) it's the only networking, in the GUI crate only
  (ureq with rustls and its own roots, serde_json, minisign-verify; the
  `minisign` dev-dependency signs test releases). `SECTOR64_UPDATE_URL`
  and `SECTOR64_ITCH_URL` point it at a fake server for hand checks; the
  signature is still checked against the built-in key, so a live check
  needs a build with a throwaway key in `packaging/minisign.pub` (never
  commit one). Tests pass `None` storage, so they never ask or check;
  `update::tests` has the fake server, a hand-made tar/gzip/zip writer
  and package helpers.
- **Send to Ultimate (TOOL-04):** `gui/src/ultimate.rs` is the requests
  (the Ultimate firmware's REST API: `GET /v1/info`, `POST
  /v1/runners:run_prg`, `POST /v1/drives/a:mount?type=&mode=`, body =
  the file, `X-Password` when set, errors as a JSON `errors` list even
  in a 200); `ultimate_ui.rs` is the window and its one background
  thread. The password is never saved (a test checks). Tests use
  `ultimate::tests::ultimate`, a stand-in device; ask the user before
  sending anything to their real one, and never write its address in
  the repo. The `#[ignore]`d `on_a_real_ultimate_…` test takes the
  address from `$S64_ULTIMATE` (it runs a one-line program and puts a
  test disk in drive A; passed on a C64 Ultimate, firmware 1.1.0,
  2026-12-27).
- **Real drives (TOOL-03):** `gui/src/drive.rs` is the logic (finding
  OpenCBM's and nibtools' programs, each job's command lines, the console
  that redraws a line on `\r`, progress and failure from the output);
  `drive_ui.rs` is the Real Drive window and the background jobs. It only
  runs those GPL programs as separate processes: never copy or link
  their code. Quirks it relies on:
  - `d64copy` and `imgcopy` exit with 0 when the copy fails; only
    `N blocks copied.` says it worked. nibtools exit with 0 on most
    errors too. `cbmctrl`'s exit code is right (1 for a missing drive).
  - `nibread` only writes NIB; a G64 read is `nibread` then `nibconv`.
    It asks before overwriting a file (so each job gets a fresh temp
    folder), and nibtools need an XP1541 parallel cable on a 1541
    ("Failed port transfer test" without one); a 1571 uses SRQ.
  - nibtools print with stdio and never flush, so through a pipe their
    output came all at once at the end; every tool runs under
    `stdbuf -o0 -e0` when it's on the PATH (Linux). A test compiles a
    buffered C stand-in to check it (skipped without `cc`).
  - With systemd 262, every OpenCBM tool prints `libudev.so.1: undefined
    symbol: keyctl` on stderr though it works; the console hides it.
  - `imgcopy` (0.4.99.104) needs `-d 1581`: without it a drive it
    can't identify counts as an 8050 and it refuses a D81 ("invalid
    imagetype for this drive type", exit 0). Reading also needs
    `--no-warp`: warp mode has no 1581 code and segfaults at once (a
    crashed tool is reported as a crash, not "stopped"). On the user's
    JiffyDOS 1581 a whole-disk write took 25 min and a read about 30
    (all 3200 blocks; there is no faster mode for a 1581 in imgcopy),
    so D81 writes use `-b`, only the blocks the image's BAM uses (the
    user's choice, 2026-12-08; 399 blocks took 2 min 21 s; free blocks
    keep the floppy's old bytes). Say so in the manual and release
    notes. After a write, `I0` makes the drive re-read the new BAM.
  - stdout and stderr are read at once: stdout goes to the console as it
    comes (progress is `\r` then text, no line end until the next), and
    stderr only as whole lines put above the line being written
    (`Console::insert_line`; OpenCBM writes `[Fatal] `, the text and
    `\n` separately). Feeding both raw garbled lines ("9c9, driver
    error") and made a test flaky.
  - `d64copy` reads in warp mode by default, where the drive waits forever
    for a track it can't find, and stopping it then can wedge the
    ZoomFloppy (TOOL-11). D64 reads always pass `--no-warp`. `find_tracks`
    asks the 1541's job queue first (track at `$0006`, seek job `$B0` at
    `$0000`, answer 2 or 3 = not there), through `cbmctrl upload` and
    `download`. Not a read job (`$80`): the ROM never finishes one on a
    track past 35 that's there.
  - A tool killed part way, or two at once, can leave the ZoomFloppy
    answering `99, driver error` or `LIBUSB_ERROR_PIPE`, or hanging in the
    next write. Run one drive command at a time, stop it with SIGINT, and
    give it minutes (a whole write takes 90 s). A USB reset of the adapter
    (`USBDEVFS_RESET` on 16d0:0504), then `cbmctrl status 8`, clears it;
    power-cycling only the drive doesn't always.
  - Ctrl+C (SIGINT, sent with `kill -INT`) makes the tools reset the
    bus, so Cancel and quitting send that first.
  - `cbmctrl dir` and `status` exit with 0 whatever the drive says; a
    directory or command step fails on a drive status of 20 and up
    (not 73), read from the end of its output. A 1541 that has just
    failed to read a blank floppy answers `N0:` with `00, ok` but
    leaves track 18 unwritten (then `74,drive not ready`); `UJ` first
    fixes it.
  - After `UJ` a 1541 doesn't answer for about a second, and a `cbmctrl
    status` sent in that time waits for good: `Step::settle` (2 s).
  - `d64copy` prints `[Warning] write error: 2a/00: 2` (hex track/sector)
    for a block it gives up on, carries on for minutes, and still ends with
    "blocks copied": `failure` looks for it.
  - `cbmformat -s` answers `70,NO CHANNEL` after a good format; read the
    status in a step of its own. `cbmctrl status` after `N0:` waits until
    the format is done (22 s on the 1541).
  Tests run fake tools (shell scripts printing d64copy's real output
  format) from a chosen folder; they're Unix-only. `fake_drive_tools`
  puts a failing stand-in for every tool a test doesn't give, since
  `find_tool` would otherwise fall back to the real ones on the PATH and
  the drive behind them. `#[ignore]`d tests named `on_a_real_1541_…` run
  on the hardware, when asked for by name; the one that writes needs
  `S64_WIPE_FLOPPY=yes`. The user's hardware:
  a ZoomFloppy, a JiffyDOS 1541 (no parallel cable), a 1571 and a
  JiffyDOS 1581, one at a time as drive 8. A 1571 starts in 1541 mode: `U0>M1` before a
  double-sided format.
  Detect, Status, Directory and reads are safe to run on it; **never
  write to the drive or send a DOS command that changes the disk
  without the user's OK for that disk** (they gave it for a scratch
  floppy on 2026-12-07, and a scratch 1581 disk on 2026-12-08; check
  the directory first, since floppies
  change). OpenCBM is installed from a
  locally fixed AUR package (the AUR one doesn't build with GCC 16).
- **Screenshots without clicks:** debug builds read `SECTOR64_DEBUG`
  (`gui/src/debug_hooks.rs`, e.g. `dual;mode=dis;select=7;show=map`) and
  put the window in that state once the file on the command line has
  loaded. It isn't compiled into release builds
  (`strings target/release/sector64-gui | grep -c SECTOR64_DEBUG` is 0).
  For timings, build optimised with it kept:
  `CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true` in its own target folder.
- The user manual is `gui/MANUAL.md`, embedded with `include_str!` and shown
  by the Help menu. Update it with GUI changes.
- **CLI output:** use `outln!` (from `src/bin/common/mod.rs`, pulled in with
  `#[macro_use] mod common;`), never `println!`. Use
  `common::write_stdout` for raw bytes. They exit quietly when stdout's
  reader goes away (`| head`); `println!` panics instead.
- If the repo or `target/` has been restored from a backup, binaries and
  build scripts can lose their execute bit. That gives `Permission denied
  (os error 13)`, and cargo doesn't rebuild because it thinks they're fresh.
  `chmod u+x` the ELF files under `target/` (check full dates with
  `ls -l`; `--time-style=+%T` hides them).

## Testing

### Before adding a keyboard shortcut or GUI test

- Search the existing keys for conflicts before assigning one: the key
  handling in `gui/src/frame.rs` (most of it), `listing.rs`, `tools.rs` and
  `drive_ui.rs`, and the manual's "Keyboard shortcuts" section
  (`gui/MANUAL.md`), which Help shows. Add the new key to the manual in the
  same change.
- GUI tests must not depend on installed fonts, on temporary folder names,
  or on reading buttons from a picture (OCR). Check the app's state, or
  find controls by their label or widget ID. CI's machines have few fonts,
  no Wayland session (so `drops_work()` is true; set `DROPS` in a test to
  choose) and no OpenCBM or nibtools, so a test that needs a drive tool
  gives a stand-in for every one the job looks for.
- A PR that changes none of the release workflow's listed paths gets no CI
  run. Start one before merging: `gh workflow run release.yml --ref <branch>`.

## Tests that need outside inputs (they skip, not fail, when missing)

- `tests/c1541_*.rs` cross-check against VICE's **`c1541`**, an independent
  implementation, both reading and writing. They need `c1541` on `PATH`; it
  is installed (`/usr/bin/c1541`).
- `*_samples.rs` (and a GUI Zip-Code test) read real-world files from
  `$SECTOR64_SAMPLES`, defaulting to `~/Downloads/Sector64 Test Files`.
- `tests/petcat_basic.rs` checks the BASIC detokenizer (`src/basic.rs`)
  against programs tokenized by VICE's **`petcat`** (installed with VICE):
  `-w2` BASIC V2, `-w3` 3.5, `-w40` 4.0, `-w70` C128 BASIC 7.0, `-wsimon`
  Simons' BASIC, every keyword of each, and 3.5 and 4.0 against the keyword
  tables in VICE's copies of the machines' ROMs. Which BASIC a program is in
  goes by its load address and tokens: after REM, in DATA and in quotes a
  shifted letter looks like a token (P is `$D0`), so those don't count. Note: in petcat source π is `~`; `{pi}` is literal text.
  The same file checks the tokenizer (`src/tokenize.rs`) byte for byte.
  petcat gets `?` and abbreviations wrong, so those were checked against the
  C64 and C128 ROMs in VICE (call CRUNCH through `$0304`).
  Simons' slots `$6422 $642A $642B $642D $642F $643C-$643F $6454 $645E` are
  unassigned even in petcat; they list as `{$64xx}`.
- `tests/vsid_sid.rs` checks the SID header parser (`src/sid.rs`) against
  VICE's **`vsid`**: it builds PSID/RSID headers field by field, runs
  `vsid -console -sounddev dummy -limitcycles … -logtostdout`, and compares
  the logged title, author and "Playing tune N out of M (default=D)".
- `tests/zip_python.rs` checks the DEFLATE decoder (`src/inflate.rs`) and
  ZIP reader (`src/zip.rs`) against **Python's `zlib`/`zipfile`**: every
  zlib strategy (default, filtered, Huffman-only, RLE, fixed) at levels 0,
  1, 6 and 9, and stored and deflated ZIPs. Skipped without `python3`.
- `tests/vice_bootmenu.rs` runs a boot menu on a C64 in VICE's **`x64sc`**
  (`tests/vice/mod.rs`: no window or sound, warp, remote monitor on a free
  port; use it for any new test on a C64):
  it waits for WHICH in screen RAM, pokes a number and RETURN into the
  keyboard buffer ($0277/$C6), and waits for the picked program's output.
  The monitor's first reply line follows the previous prompt on the same
  line, it prints an extra prompt when it opens, and it takes one command
  from each packet. `Vice::start` reads past that opening prompt (a slow
  first command lost the next one, one run in six under load) and gives
  each test process its own block of monitor ports (with random free ports
  two tests could share a C64). Skipped without `x64sc`.
- `tests/vice_renumber.rs` checks `src/renumber.rs` against the machines'
  own `RENUMBER`: a C128 (`x128`) and a Plus/4 (`xplus4`) load a program
  from a disk, renumber it, and memory is compared byte for byte. The
  harness (`Vice::start_machine` with `vice::C128` or `vice::PLUS4`) knows
  each machine's screen and keyboard buffer; `type_long` types more than a
  buffer's worth. Two ROM quirks are left out of the test programs, with
  the reason beside each: after a `COLLISION` with no line the C128 leaves
  the next line number it meets unchanged, and the Plus/4 writes a longer
  number over the space after it and the digit before ("7 ," becomes
  "1 25,").
- VICE's monitor drops a command that arrives while it's answering the one
  before, more often on a busy machine. `Vice::cmd` ends each reply with a
  `print` of a number of its own and sends that again until it's answered
  (the number is hex to VICE: `print $4e21` answers 20001), `memory` asks
  again when rows are missing, and `poke` reads back what it wrote. Every
  command sent through `cmd` has to be safe to send twice.
  `vice_dirlisting` and `vice_screendump` still have their own older
  monitor code (APP-52) and can time out under load.
- `tests/asm_rebuild.rs` builds `src/asm.rs`'s source with 64tass and
  ACME (each skipped when missing; both are installed here) and
  compares the PRG byte for byte: every opcode, random files, VICE's ROMs.
- `tests/vice_pictures.rs` compares `src/picture.rs` with the VIC-II's
  pixels: a C64 in `x64sc` shows random data with a raster routine, and the
  monitor's `screenshot "FILE" 0` writes a BMP whose four-bit pixels are C64
  colour numbers. What it can't settle is masked with the reason (the first
  FLI lines, the last three, and colour RAM under the FLI bug). Writing
  `$D021` mid-screen leaves grey dots, as on a C64C. The packed layouts come
  from documents; no real packed file has been tried.
- `tests/vice_tap.rs` loads the TAPs we write (`src/tapwrite.rs`) from tape
  on a C64 in `x64sc` and compares memory. `tapectrl 1` presses PLAY.
- Running the test suites as background jobs of a script (`cmd &`) makes
  `cancel_interrupts_the_tool…` fail: the shell starts them with Ctrl+C
  ignored. Use `env --default-signal=INT cargo test … &`.
- `tests/device_export.rs` runs `s64conv --for` on one of everything. No
  emulator runs an SD2IEC's, Pi1541's or Kung Fu Flash's firmware, so what
  each takes comes from its docs (listed in `src/device.rs`).
- `a_second_run_uses_the_vice_thats_open` (GUI) runs the real `x64sc`
  through a stand-in script that hides it. VICE's monitor port takes orders
  from anyone who can reach it, so `ViceLine` closes it as soon as it's
  connected (`resourceset "MonitorServer" "0"`; the line stays). Never leave
  it open. `autostart` in the monitor answers one line and no prompt.
  Don't give VICE 3.10 `-logfile` in a test: it crashes as it starts in two
  runs of three.
- `tests/cli_docs.rs` also loads the zsh and fish completions in those
  shells (each skipped when missing; both are installed here). zsh
  completes only on a terminal, so the test drives an interactive zsh on a
  pseudo-terminal with its `zpty` module and prints each match.
- `tests/vice_dirlisting_seq.rs` prints the PETSCII directory export from
  a SEQ file (drive 9) on a C64 and compares the screen with `LOAD"$",8`
  and `LIST` of the same disk. LIST prints an empty line first.
- `tests/vice_cmd_to_d81.rs` converts a CMD disk with a subdirectory to a
  D81 and has the 1581's own DOS load `TOOLS/EDIT` through the KERNAL's
  LOAD (a routine at `$C000`: the keyboard buffer only takes 10 keys).
- `packaging/check-wine.sh` runs the Windows build in a throwaway Wine
  prefix: `*` in `cmd.exe` (the tools expand it themselves) and the GUI's
  no-C64-Pro-Mono test, cross-built. Run it by hand after changing
  either; CI doesn't. GUI tests that need "a machine without X" run
  themselves again as a child with the environment changed (see
  `without_c64_pro_mono_the_built_in_font_is_used`), never by setting the
  environment in the test process (tests run in parallel threads).
- `App::init_updates_at` takes the time and the server addresses, so a
  test can start the app on another day against its own server.
- Speed tests (`…_stays_quick_on_a_large_file`) compare the quickest of
  ten frames on a 100 KB file with one on a 10 KB file, never a fixed
  number of milliseconds, so a busy machine doesn't fail them.
- `tests/cli_cat.rs` runs `s64cat` over a small collection. A new tool goes
  in: `CLI` in five `packaging/*.sh`, `TOOLS` in `tests/cli_docs.rs`, a
  section and table row in CLI.md, README.md, and the count in
  `packaging/check-macos.sh`, `packaging/itch/PAGE.md` and docs/FEATURES.md.
- `tests/vice_cartridge.rs` starts the cartridges we make
  (`src/cartridge.rs`) in `x64sc -cartcrt` and checks the program in
  memory, and reads them with `cartconv -f`. A 16K cartridge hides BASIC's
  ROM and a generic one can't switch itself off, so BASIC programs are 8K
  only.
- `tests/vice_easyflash.rs` works the EasyFlash menu (`src/easyflash.rs`,
  `src/easyflash/menu.asm`) in `x64sc` by keyboard buffer and by VICE's
  simulated joystick (device 37, moved through the binary monitor), and
  compares memory after big programs start. After changing `menu.asm`, run
  `cd src/easyflash && 64tass -b -o menu.bin menu.asm` and commit both; the
  test assembles it again and compares. The menu's text goes in capitals.
  VICE saves an EasyFlash back into the CRT on quitting without
  `+easyflashcrtwrite`. Holding RUN/STOP or C= at switch-on isn't tested:
  no monitor command holds a key.
- `tests/c1541_rel.rs` copies REL files `c1541` writes onto every disk
  kind and checks `c1541` reads them back record for record (`-read
  "name,l"`; a record length of 1 confuses its `-write "name,l,N"`)
- `tests/repair_rel_geos.rs` mends REL and GEOS files broken on purpose
  (DISK-07, `src/repair/mend.rs`): `c1541` has to read each mended REL
  file as it was and its validate has to change nothing.
  `tests/vice_rel_repair.rs` has a 1541's ROM (`x64sc`, true drive) find
  records by number in two mended files. A drive finds records through
  the side sectors alone, so it reads a file with a broken chain as if
  nothing were wrong; only the file with wiped side sectors shows a
  repair that didn't work. Where chain and side sectors part, the side
  sectors win only if the block they name links to the next one they
  name. The block map gives a shared block to the first file that claims
  it, so "whose is it" goes by `MapBlock::shared` and the files' chains,
  never by `owner` alone (a mend once freed the next file's blocks).
- `tests/c1541_alloc.rs` writes and scratches the same random files
  with `c1541` and with Sector64 on every disk kind and compares the
  images byte for byte (EDIT-18: `src/alloc.rs` lays blocks out as the
  drive does). Only the slack after a file's last byte is masked: `c1541`
  leaves old bytes there, Sector64 writes zeros. Crossing to the other
  side of the directory, the count restarts at sector 0.
- CMD partitions (`src/partition.rs`, FMT-25): a partition's `Disk` keeps
  the whole image in `data` with `base` at the partition, so `as_bytes()`
  is the image and `image_bytes()` the partition alone. Save a partition
  with `as_bytes()`, or the rest of the image is lost. `c1541` can't make
  D1M, D2M, D4M or DHD files and VICE has no CMD ROMs here, so the oracle
  is `c1541` reading each partition written out as a plain disk
  (`tests/d2m_samples.rs`, the sample with two 1581 partitions); DHD, D1M
  and D4M are only tested with `partition::build`'s images. The CLI's
  `--partition=N` is kept in a static in `src/bin/common/mod.rs`
  (`chosen_partition`, `load_chosen`).
- CMD native subdirectories (`src/cmddir.rs`, FMT-14) have no oracle:
  `c1541` can't make CMD images and VICE has no CMD ROM here. Fixtures are
  built from the published layout (`cmddir::tests::nested`, and
  `tests/cmd_subdirs.rs` with public API only); a subdirectory flattened
  onto a D81 is checked on the 1581's ROM (`tests/vice_cmd_to_d81.rs`).
  Files in subdirectories come after the top directory's in
  `BlockMap::files` and repair's `all_slots`, named by path;
  `Disk::directory` stays the top directory, which the GUI's row indexes
  rely on.
- `tests/c1541_geos.rs` checks GEOS VLIR files read whole
  (`Disk::read_whole`, `src/vlir.rs`) against `c1541 geoswrite` +
  `geosread`, byte for byte, using the samples' CVTs. c1541 turns typed
  names into PETSCII, so GEOS's lower-case names can't be typed: use `*` or
  capitals. Its `geosread` drops the data of a VLIR file whose first
  records are missing (fonts); ours is right there, so that case isn't
  compared.
  It also copies them between GEOS disks and compares `geosread` of both.
  `c1541 -validate` keeps a VLIR file's records only on a disk whose
  header says GEOS, and frees them elsewhere, which is why GEOS files
  copy only onto GEOS disks.
- `tests/c1541_g64.rs` reads every block of the sample G64s with
  `c1541 -bread` (one call per block: c1541 stops at the first failure)
  and checks our error table says read exactly where it can, with the same
  bytes. The Epyx sample's track 13 holds sector 3 twice; the first copy
  counts.
- `tests/g64_write.rs` checks the G64s we write (`g64::from_disk`) with
  `nibconv`, `c1541`, and the 1541's ROM in VICE (port 6571), which is
  asked for each bad sector. The ROM checks the first header it meets on a
  track (27, 29), so those need the whole track bad, and it never checks
  for valid GCR, so it never says 24.
- `tests/nibconv_nib.rs` checks NIB and NBZ (`src/nib.rs`) against
  nibtools' **`nibconv`**: it writes both, though its help only lists D64
  and G64 as outputs, and exits with 0 whether or not it worked.
- `tests/dat_python.rs` checks `s64val --dat` and `src/dat.rs`'s MD5 and
  SHA-1 (there's no dependency for them) against Python's `hashlib`, with
  DATs Python writes.
- `tests/cli_docs.rs` makes the man pages (`packaging/man`) and shell
  completions (`packaging/completions`) from CLI.md and fails when the
  committed ones differ. **After any CLI.md edit, run
  `SECTOR64_BLESS=1 cargo test --test cli_docs`** and commit what it
  writes. It also checks each tool's `--help` names every option and
  subcommand in its CLI.md synopsis.
- `tests/c1541_d80.rs` checks D80/D82 (CBM 8050/8250) against `c1541`:
  a blank disk byte for byte, files both ways, and `c1541 -validate`
  leaving our BAM as it is. `c1541` no longer reads X64 files, so the X64
  test builds the 64-byte header by hand and checks the disk inside.
- `tests/cartconv_crt.rs` checks the CRT reader (`src/crt.rs`) against
  VICE's **`cartconv`**: it builds CRTs of eighteen cartridge types from
  random binaries, compares the header and every CHIP packet with
  `cartconv -f`, and the chips' bytes with `cartconv`'s CRT-to-binary
  output. `cartconv` exits 1 even for `--version`, so only check it runs.
- `tests/petcat_text.rs` checks the text conversion (`petscii::
  text_to_petscii` / `petscii_to_text`) against `petcat -text`, over the
  characters both mean the same way (`$5C` is `£` here, `\` in petcat).
- `arc_samples.rs`'s squeeze plaintext check needs `ARC_PLAINTEXT` pointing at
  the plaintext directory. **Not** the samples dir; that trips the
  `checked > 0` assert.
- `tests/fuzz_robustness.rs` is the always-on, no-panic fuzzer. `fuzz/` holds
  the optional cargo-fuzz targets (see `fuzz/README.md`).

## Windows build and testing

- `sh packaging/build-windows.sh` cross-compiles the GUI and all CLI tools
  for `x86_64-pc-windows-gnu` and writes
  `dist/sector64-<ver>-x86_64-windows.zip`. It needs the rustup target and
  MinGW-w64 (`mingw-w64-gcc`, installed). It links the C runtime statically
  and strips symbols.
- `gui/build.rs` embeds `gui/assets/sector64.ico` (generated from
  `packaging/sector64.svg`) into the `.exe` via windres or rc.exe. It does
  nothing on other targets.
- Wine is installed. Test in a **throwaway prefix**, never `~/.wine`:
  `WINEPREFIX=<scratch>/prefix WINEDLLOVERRIDES="mscoree,mshtml=" WINEDEBUG=-all wine …`.
  Compare each Windows tool's stdout, exit code and written files against
  the Linux build on the samples. The only expected difference is the `\` vs
  `/` path separator in `s64wr3 extract` messages.

## macOS build

- `packaging/build-macos.sh` runs on GitHub's
  `macos-15` runner and writes `dist/sector64-<ver>-universal-macos.zip`
  (`Sector64.app`, `bin/`, `doc/`, `README-MACOS.txt`): lipo'd arm64 + x86_64,
  macOS 11+, ad-hoc signed only (no Developer ID, no notarization).
- `packaging/check-macos.sh` is the automatic test: CI runs it on Apple
  Silicon and Intel runners. It checks the package, runs the CLI tools, starts
  the app, takes a screenshot (kept as a workflow artifact; look at it) and
  quits it. The Intel version (v1.0.11) has been tried by hand on macOS 14
  (Sonoma), Run in VICE included; Apple Silicon has not. Say so, and that it's
  experimental and unsigned, wherever the Mac version is announced.
- `gui/src/mac.rs` holds what winit leaves out: ⌘Q asking about unsaved
  changes, VICE's folders, and not working in `/` when started from Finder.
  Shortcut labels go through `key_name`, Open dialogs through `open_dialog`
  (macOS merges all filters and ignores `*`).
- `gui/assets/sector64.icns` is made by `packaging/make-icns.py`.

## Releases

- `packaging/build-linux.sh` builds `dist/sector64-<ver>-x86_64-linux.tar.gz`
  (`bin/`, `share/` launcher + icon, `doc/`, `INSTALL.txt`).
- `.github/workflows/release.yml` builds every package. On a pushed `v*` tag
  it checks that the tag matches the crate version, builds Linux on Ubuntu
  22.04 (glibc 2.35; tarball, AppImage and Flatpak), Windows with MinGW and macOS, and attaches them plus
  `SHA256SUMS` to the release (creating it with generated notes). PRs that
  touch packaging or build files run the build without publishing.
- **Signed releases (APP-27):** the publish job runs
  `packaging/sign-release.sh`, which gives every package and `SHA256SUMS` a
  minisign `.minisig` with the trusted comment `sector64 <tag> <file>`, then
  checks each against `packaging/minisign.pub`. The key lives in the
  repository secrets `MINISIGN_SECRET_KEY` (the key file's text) and
  `MINISIGN_PASSWORD`; the user made it and keeps the only other copy.
  Never change `minisign.pub` without the user: the update checker (APP-26)
  has it built in, and a new key means older versions refuse updates. PR
  builds try the script with a throwaway key (job `sign-check`). Both run
  on `ubuntu-24.04`: 22.04 has no `minisign` package.
- **Releases go out every Friday** (from v1.0.21, the user's choice), with whatever is merged by then.
- To cut a release:
  1. In a PR, bump `version` in **both** `Cargo.toml` and `gui/Cargo.toml`,
     and in `docs/CRATE.md`'s *Versions*.
  2. After merging, tag the merge commit `vX.Y.Z` and push the tag.
  3. Once the workflow finishes, replace the generated notes with
     hand-written ones (`gh release edit --notes-file`).
  4. Download the assets and check them against `SHA256SUMS`, and
     `SHA256SUMS` against its signature
     (`minisign -V -p packaging/minisign.pub -m SHA256SUMS`).
     Then open the Windows and macOS packages from the release on a plain
     Windows and a Mac, with a disk, and look at the window, before itch.io
     gets them. Do the same with CI's packages before calling a PR or stack
     that touches the GUI ready to merge. Wine and CI's Windows have
     libraries a new PC lacks, and once hid an app that didn't start.
  5. Publish to itch.io: `sh packaging/itch-publish.sh` (page
     `gsargent/sector64`, channels `linux`/`windows`/`mac`). It downloads the
     release, checks `SHA256SUMS` and its signature, adds an `.itch.toml` so the itch app
     launches the GUI, and pushes with butler (`--if-changed`). It needs
     butler on `PATH` or in `$BUTLER`, logged in (`butler login`, run by the
     user). Try `--dry-run` first.
  6. If the release adds something worth a line on the itch.io page, edit
     the description in `packaging/itch/PAGE.md` first, then paste it into
     the page. `PAGE.md` also lists the theme colours and how the banner,
     cover (`make_art.py`) and screenshots (`make-screenshots.sh`, made-up
     disks from `make_demo.py`) are made.

- **AppImage, Flatpak and AUR (APP-24):** `build-appimage.sh` and
  `build-flatpak.sh` pack the folder `build-linux.sh` makes; CI starts the
  tarball and AppImage in four distributions' containers
  (`check-linux.sh`) and installs the Flatpak (`check-flatpak.sh`). Neither
  goes to itch.io.
  - The Flatpak is made with flatpak's own commands (`build-finish`,
    `build-bundle`), not flatpak-builder. Built here it wants this
    machine's newer glibc, so it only runs on a new runtime
    (`flatpak run --runtime=org.gnome.Platform --runtime-version=51 …`);
    the 25.08 runtime needs CI's build.
  - **`outside.rs` is the only way to find or start one of the user's
    programs** (VICE, OpenCBM, nibtools, `stdbuf`): in the Flatpak it goes
    through `flatpak-spawn --host`, which passes on Ctrl+C and gives a crash
    as exit code 128 + the signal. Files such a program reads go in
    `outside::temp_folder`, as the sandbox has a `/tmp` of its own. Every
    run there has the same process number, so never name anything by it
    alone. A kill ends only `flatpak-spawn`: ask with SIGTERM first
    (`drive_ui::end`).
  - To run the GUI tests inside the sandbox, install the bundle with a
    throwaway `FLATPAK_USER_DIR`, then `flatpak run --command=<the test
    binary> --env=TMPDIR=<a folder outside /tmp> …` on the invisible
    desktop. All pass there; it caught a bug the ordinary run can't.
  - The updater takes `$APPIMAGE` as its own file only when it runs from
    inside `$APPDIR`: a program started by another AppImage inherits both.
  - `packaging/aur/`: two PKGBUILDs, for when the user has an AUR account.
    After a release, `sh packaging/aur/update.sh X.Y.Z` and commit. The
    source one needs `!lto` (ring).

- **crates.io (CLI-12):** the core crate is `sector64`; the GUI has
  `publish = false`. `docs/CRATE.md` is its front page there and on docs.rs
  (`lib.rs` includes it, so its code runs as doc tests). `include` in
  `Cargo.toml` lists what goes in; `sh packaging/check-crate.sh` checks it
  and publishes nothing. `cargo publish` can't be undone and needs the
  user's account: they run it, after the release, from the tag.

## Rules

- **Core crate stays dependency-free** with `#![forbid(unsafe_code)]`; only
  `gui/` may have dependencies.
- **Clean room:** decoders are written from format knowledge and observed
  behaviour, never from copied source. Don't commit copyrighted sample
  archives or disk images; tests read them from `$SECTOR64_SAMPLES`. The only
  DirMaster mention is the README provenance line, kept deliberately.
- Fonts and ROMs (e.g. C64 Pro Mono for the GUI) are loaded at runtime,
  never bundled; on Windows C64 Pro Mono is also found next to
  `Sector64.exe`. The one exception is the built-in C64 font (APP-40),
  `gui/assets/sector64-c64.ttf`, generated from Viznut's public-domain
  Unscii-8 by `tools/c64-font/make_font.py` (fontTools in a throwaway
  venv; never unscii-16-full, which is GPL). It has C64 Pro Mono's
  metrics and PETSCII code points (U+E000/U+E100 + PETSCII, U+EE00/
  U+EF00 + screen code), so it stands in for it everywhere. An installed
  C64 Pro Mono wins unless Settings > Use the built-in C64 font is on
  (the user's choice). `App::font_builtin` says which is in use;
  pictures (`c64_font_bytes`) follow it.
- The interface font is a setting (APP-47; C64 is the default, the user's
  choice), so pick the text style by what the text is: `.monospace()` for
  what's on the disk (always the C64 font), the plain styles for interface
  text, `fixed_text()` for interface text in columns (the manual, menu
  shortcuts, tool output). Don't count on interface letters being one
  width. `SECTOR64_DEBUG=regular` starts with the Regular font.
- Reverse-engineering work: use the `retro-binary-cleanroom` skill. For 6502
  code in encrypted overlays, emulate it to decode rather than reading it
  statically.
- Checking that generated images work on a "real" C64: use the
  `c64-emulator-testing` skill (VICE + `c1541`, scripted, with no desktop
  keystrokes).
- GUI testing: use the `desktop-gui-testing` skill. No synthetic keystrokes;
  screenshots only when the window is in front. The GUI's window class is
  `sector64-gui` (`sector64.exe` under Wine). The user's terminal title can
  contain "Sector64", so match on class, not just title.

## Packaging

`packaging/install.sh` is a no-root per-user install into `~/.local`. It
builds from source and installs the GUI, all CLI tools, the icon, the
`.desktop` file and docs. `packaging/uninstall.sh` reverses it. Both should
be executable (mode 755). `sector64.desktop` has
`StartupWMClass=sector64-gui` so the window matches its launcher entry.

## Workflow

- **Feature list:** `docs/FEATURES.md` is the single list of what's built
  and what's next (the `feature-list` skill describes the format). Add new
  ideas and follow-ups to it as they come up, and update a feature's row in
  the same PR that builds it; on release, turn `Done (unreleased, #PR)`
  into `Done vX.Y.Z`.
- **Hand-testing list:** `docs/HAND-TESTING.md` is the user's list of what
  the tests, oracles and CI can't check: real drives and GEOS, other
  operating systems and desktops, real collections, look and feel. The PR
  that ships a feature adds its items there, in the group for the setup
  they need (not under the feature), each with the next free number and
  ending `(ID, #PR, unreleased)`. The user answers by number, so never
  renumber. On release, "unreleased" becomes the version, and what's left
  of the "For vX.Y.Z" groups moves to the matching groups below. At the end of each task, show
  the open items, with the `docs/FEATURES.md` ones.
- One branch and one PR per change. The user approves with "merge"; merge
  locally (`git merge --ff-only`, then push main) and delete the branch.
  Never `gh pr merge`: GitHub's merges put the user's private email in the
  commits.
- Commit messages end with the Co-Authored-By line from the system prompt.
  PR bodies end with the Claude Code line.
- `Cargo.lock` is gitignored in this repo; leave it untracked.
