#!/usr/bin/env sh
# Remove a per-user Sector64 install (the inverse of install.sh).
# Honours the same PREFIX and XDG_DATA_HOME variables.
set -eu

CLI="s64ls s64extract s64val s64write s64pack s64arc s64lha s64wr3 s64cvt s64tap s64cmp s64basic s64conv s64find s64cat"

PREFIX="${PREFIX:-$HOME/.local}"
BIN="$PREFIX/bin"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
APPS="$DATA/applications"
ICONS="$DATA/icons/hicolor/scalable/apps"
DOC="$DATA/doc/sector64"
MIME="$DATA/mime"
CONFIG="${XDG_CONFIG_HOME:-$HOME/.config}"
MAN="$PREFIX/share/man/man1"
BASHC="${BASH_COMPLETION_USER_DIR:-$DATA/bash-completion}/completions"
ZSHC="$DATA/zsh/site-functions"
FISHC="$CONFIG/fish/completions"

echo "Removing Sector64 from $BIN and $DATA …"
rm -f "$BIN/sector64-gui"
for t in $CLI; do
    rm -f "$BIN/$t" "$MAN/$t.1" "$BASHC/$t" "$ZSHC/_$t" "$FISHC/$t.fish"
done
rm -f "$APPS/sector64.desktop"
rm -f "$ICONS/sector64.svg"
rm -rf "$DOC"
rm -f "$MIME/packages/sector64.xml"
command -v update-mime-database >/dev/null 2>&1 && [ -d "$MIME/packages" ] && \
    update-mime-database "$MIME" >/dev/null 2>&1 || true
# The file types install.sh pointed at Sector64 (only lines naming it alone).
if [ -f "$CONFIG/mimeapps.list" ]; then
    sed -i '/^[^=]*=sector64\.desktop;\{0,1\}$/d' "$CONFIG/mimeapps.list"
fi

command -v update-desktop-database >/dev/null 2>&1 && \
    update-desktop-database "$APPS" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && \
    gtk-update-icon-cache -q -t -f "$DATA/icons/hicolor" >/dev/null 2>&1 || true

echo "Done. (The window-state/output-folder settings in"
echo "~/.local/share/sector64 and your own disk images are left untouched.)"
