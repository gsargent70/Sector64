#!/usr/bin/env sh
# Build the Flatpak (APP-24): a file to install, not a Flathub listing.
#
#   sh packaging/build-linux.sh      # first: dist/sector64-<ver>-x86_64-linux
#   sh packaging/build-flatpak.sh    # then:  dist/sector64-<ver>-x86_64.flatpak
#
# It holds the tarball's programs, so there's nothing to compile and flatpak's
# own commands are enough: no flatpak-builder, and no runtime to download
# until somebody installs it.
set -eu

cd "$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"

APP=io.github.gsargent70.Sector64
RUNTIME=25.08
VER=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
TREE="dist/sector64-$VER-x86_64-linux"
OUT="dist/sector64-$VER-x86_64.flatpak"

[ -x "$TREE/bin/sector64-gui" ] || {
    echo "error: $TREE not found; run packaging/build-linux.sh first" >&2
    exit 1
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT INT TERM
build="$work/build"
# What `flatpak build-init` writes, but that wants the SDK installed.
mkdir -p "$build/files" "$build/var"
cat >"$build/metadata" <<EOS
[Application]
name=$APP
runtime=org.freedesktop.Platform/x86_64/$RUNTIME
sdk=org.freedesktop.Sdk/x86_64/$RUNTIME
EOS
app="$build/files"
share="$app/share"

mkdir -p "$app/bin"
install -m755 "$TREE"/bin/* "$app/bin/"
# What a Flatpak shows the desktop has to be named after the app.
mkdir -p "$share/applications"
sed "s/^Icon=.*/Icon=$APP/" "$TREE/share/applications/sector64.desktop" \
    >"$share/applications/$APP.desktop"
install -Dm644 packaging/sector64.svg "$share/icons/hicolor/scalable/apps/$APP.svg"
install -Dm644 "$TREE/share/mime/packages/sector64.xml" "$share/mime/packages/$APP.xml"
mkdir -p "$share/doc/sector64"
install -m644 "$TREE"/doc/* "$share/doc/sector64/"

# The description software centres show, and the list of it and its icon
# they read from the package.
sed "s/@VERSION@/$VER/; s/@DATE@/$(date -u +%Y-%m-%d)/" \
    "packaging/flatpak/$APP.metainfo.xml" >"$work/metainfo.xml"
install -Dm644 "$work/metainfo.xml" "$share/metainfo/$APP.metainfo.xml"
info="$share/app-info"
mkdir -p "$info/xmls" "$info/icons/flatpak/128x128"
{
    echo '<?xml version="1.0" encoding="UTF-8"?>'
    echo "<components version=\"0.14\" origin=\"$APP\">"
    sed -e '1d' -e "s|</component>|  <icon type=\"cached\" width=\"128\" height=\"128\">$APP.png</icon>\n</component>|" \
        "$work/metainfo.xml"
    echo '</components>'
} | gzip -9n >"$info/xmls/$APP.xml.gz"
install -m644 packaging/sector64-128.png "$info/icons/flatpak/128x128/$APP.png"

# What it may do, and why:
#   network      the update check, Send to Ultimate, and the line to VICE
#   host         disk images are anywhere, and Save, .bak files, Zip-Code
#                parts and folder searches need the files beside them
#   org.freedesktop.Flatpak
#                Run in VICE and Real Drive start the user's own VICE,
#                OpenCBM and nibtools, outside the sandbox
#   x11 as well as wayland: SECTOR64_X11=1, for drag-and-drop
flatpak build-finish "$build" --command=sector64-gui \
    --share=network --share=ipc \
    --socket=wayland --socket=x11 --device=dri \
    --filesystem=host --talk-name=org.freedesktop.Flatpak

flatpak build-export --arch=x86_64 "$work/repo" "$build" stable
rm -f "$OUT"
flatpak build-bundle --arch=x86_64 \
    --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
    "$work/repo" "$OUT" "$APP" stable
echo "Done: $OUT"
