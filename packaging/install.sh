#!/usr/bin/env sh
# Build Sector64 from source and install it for the current user — no root.
#
# Installs the GUI and every command-line tool to ~/.local/bin, a desktop
# launcher and app icon, the Commodore file types (so double-clicking a
# .d64 and the rest opens Sector64), and the documentation. Honours PREFIX and
# XDG_DATA_HOME; everything lands under your home directory by default.
#
#   sh packaging/install.sh            # build + install
#   PREFIX=/tmp/s64 sh packaging/install.sh   # install elsewhere
#
# Uninstall with packaging/uninstall.sh (same env vars).
set -eu

cd "$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"

if ! command -v cargo >/dev/null 2>&1; then
    echo "error: 'cargo' is not installed. Install Rust from https://rustup.rs" >&2
    exit 1
fi

# The command-line tools (the GUI is added separately).
CLI="s64ls s64extract s64val s64write s64pack s64arc s64lha s64wr3 s64cvt s64tap s64cmp s64basic s64conv s64find s64cat"

# Destinations (per-user, XDG-aware).
PREFIX="${PREFIX:-$HOME/.local}"
BIN="$PREFIX/bin"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
APPS="$DATA/applications"
ICONS="$DATA/icons/hicolor/scalable/apps"
DOC="$DATA/doc/sector64"
MIME="$DATA/mime"
MAN="$PREFIX/share/man/man1"
BASHC="${BASH_COMPLETION_USER_DIR:-$DATA/bash-completion}/completions"
ZSHC="$DATA/zsh/site-functions"
FISHC="${XDG_CONFIG_HOME:-$HOME/.config}/fish/completions"

echo "Building (release)…"
cargo build --release -p sector64 -p sector64-gui

echo "Installing to $BIN …"
mkdir -p "$BIN" "$APPS" "$ICONS" "$DOC" "$MIME/packages"

# GUI + CLI binaries.
install -m755 target/release/sector64-gui "$BIN/sector64-gui"
for t in $CLI; do
    install -m755 "target/release/$t" "$BIN/$t"
done

# Desktop launcher (point Exec at the installed binary) and icon.
install -m644 packaging/sector64.desktop "$APPS/sector64.desktop"
sed -i "s|^Exec=.*|Exec=$BIN/sector64-gui %F|" "$APPS/sector64.desktop"
install -m644 packaging/sector64.svg "$ICONS/sector64.svg"

# File types: the Commodore MIME types (the ones an older system lacks), then
# Sector64 as the app for each type that has no app chosen yet. A type you
# already open with something else (VICE, say) is left alone; pick Sector64
# for it with your file manager's "Open with".
install -m644 packaging/sector64-mime.xml "$MIME/packages/sector64.xml"
command -v update-mime-database >/dev/null 2>&1 && \
    update-mime-database "$MIME" >/dev/null 2>&1 || true
TYPES=$(sed -n 's/^MimeType=//p' packaging/sector64.desktop | tr ';' ' ')
if command -v xdg-mime >/dev/null 2>&1; then
    for t in $TYPES; do
        if [ -z "$(xdg-mime query default "$t" 2>/dev/null)" ]; then
            xdg-mime default sector64.desktop "$t" 2>/dev/null || true
        fi
    done
fi

# Man pages and shell completions for the command-line tools. bash finds
# its completions there by itself, and man its pages when $BIN is on PATH;
# zsh needs the folder on its fpath, fish needs nothing.
mkdir -p "$MAN" "$BASHC" "$ZSHC" "$FISHC"
for t in $CLI; do
    install -m644 "packaging/man/$t.1" "$MAN/$t.1"
    install -m644 "packaging/completions/bash/$t" "$BASHC/$t"
    install -m644 "packaging/completions/zsh/_$t" "$ZSHC/_$t"
    install -m644 "packaging/completions/fish/$t.fish" "$FISHC/$t.fish"
done

# Documentation.
install -m644 README.md "$DOC/README.md"
install -m644 CLI.md "$DOC/CLI.md"
install -m644 gui/MANUAL.md "$DOC/MANUAL.md"

# Refresh the desktop/icon caches if the tools are present (non-fatal).
command -v update-desktop-database >/dev/null 2>&1 && \
    update-desktop-database "$APPS" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && \
    gtk-update-icon-cache -q -t -f "$DATA/icons/hicolor" >/dev/null 2>&1 || true

echo
echo "Installed:"
echo "  GUI : $BIN/sector64-gui   (also in your app launcher as \"Sector64\")"
echo "  CLI : $CLI"
echo "  docs: $DOC"
echo "  man pages: $MAN (man s64ls ...)"
echo "  completions: bash, fish; for zsh add $ZSHC to fpath in ~/.zshrc"
echo "  file types: .d64 .d71 .d81 .d80 .d82 .g64 .nib .nbz .x64 .d2m .d1m .d4m .dhd .t64 .tap .crt"
echo "              .p00 .sid open in Sector64 (unless already set to another app)"
echo

case ":$PATH:" in
    *":$BIN:"*) ;;
    *) echo "NOTE: $BIN is not on your PATH. Add it, e.g.:"
       echo "      echo 'export PATH=\"$BIN:\$PATH\"' >> ~/.profile" ;;
esac
