#!/usr/bin/env sh
# Cross-compile Sector64 for 64-bit Windows from Linux and package it as a
# portable zip: the GUI, every command-line tool, and the docs.
#
# Needs the Rust target and the MinGW-w64 linker:
#   rustup target add x86_64-pc-windows-gnu
#   sudo pacman -S mingw-w64-gcc        # Debian/Ubuntu: apt install gcc-mingw-w64-x86-64
#
#   sh packaging/build-windows.sh      # -> dist/sector64-<ver>-x86_64-windows.zip
set -eu

cd "$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"

TARGET=x86_64-pc-windows-gnu
CLI="s64ls s64extract s64val s64write s64pack s64arc s64lha s64wr3 s64cvt s64tap s64cmp s64basic s64conv s64find s64cat"

for tool in cargo x86_64-w64-mingw32-gcc zip; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "error: '$tool' not found (see the header of this script)" >&2
        exit 1
    fi
done

VER=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
NAME="sector64-$VER-x86_64-windows"
OUT="dist/$NAME"

echo "Building $NAME (release, $TARGET)…"
# Link the MinGW C runtime statically so the .exe files need no extra DLLs,
# and strip symbols to keep them small.
RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static -C strip=symbols" \
    cargo build --release --target "$TARGET" -p sector64 -p sector64-gui

REL="${CARGO_TARGET_DIR:-target}/$TARGET/release"
# Without Direct3D the window needs a Vulkan driver, which many PCs lack.
if ! grep -aq D3D12CreateDevice "$REL/sector64-gui.exe"; then
    echo "error: sector64-gui.exe was built without Direct3D 12 (see gui/Cargo.toml)" >&2
    exit 1
fi
rm -rf "$OUT" "dist/$NAME.zip"
mkdir -p "$OUT"
cp "$REL/sector64-gui.exe" "$OUT/Sector64.exe"
for t in $CLI; do
    cp "$REL/$t.exe" "$OUT/"
done
cp README.md CLI.md LICENSE-MIT LICENSE-APACHE "$OUT/"
cp gui/MANUAL.md "$OUT/MANUAL.md"
cp packaging/windows/register-file-types.cmd packaging/windows/unregister-file-types.cmd "$OUT/"

cat > "$OUT/README-WINDOWS.txt" <<'EOF'
Sector64 for Windows (portable)

Double-click Sector64.exe to start the disk-image browser. Nothing needs
installing; the folder can live anywhere, such as on a USB stick.

To open disk images and archives by double-clicking them, run
register-file-types.cmd (double-click it) once, from this folder. It sets
up .d64, .d71, .d81, .d80, .d82, .g64, .nib, .nbz, .x64, .d2m, .t64, .tap,
.crt, .p00,
.sid, .lnx, .lbr and .wr3 for your Windows user only; a type you already
open with another program (VICE, say) keeps it, and "Open with" offers
Sector64 for it. Run it again if you move the folder;
unregister-file-types.cmd undoes it.

The s64*.exe files are the command-line tools (see CLI.md). Run them from
Command Prompt or PowerShell inside this folder, or add the folder to PATH.

Fonts: Sector64 has a C64 font built in. If it finds the "C64 Pro Mono"
TrueType font, it uses that instead; its licence doesn't allow including
it. Install it for your user, or drop C64_Pro_Mono-STYLE.ttf into this
folder next to Sector64.exe.
EOF

(cd dist && zip -qr "$NAME.zip" "$NAME")
echo "Done: dist/$NAME.zip"
