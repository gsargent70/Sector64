#!/usr/bin/env sh
# Build the AppImage (APP-24): Sector64 as one file that runs on most x86_64
# Linux systems.
#
#   sh packaging/build-linux.sh      # first: dist/sector64-<ver>-x86_64-linux
#   sh packaging/build-appimage.sh   # then:  dist/sector64-<ver>-x86_64.AppImage
#
# It holds the tarball's programs, so it needs the same system libraries
# (glibc 2.35 or newer, OpenGL, Wayland or X11). appimagetool and the AppImage
# runtime are downloaded at set versions, checked against their SHA-256 sums
# and kept in $TOOLS (default ~/.cache/sector64-build).
set -eu

cd "$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"

TOOL=appimagetool-1.9.1-x86_64.AppImage
TOOL_URL=https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
TOOL_SHA256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
RUNTIME=runtime-20251108-x86_64
RUNTIME_URL=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
RUNTIME_SHA256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

VER=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
TREE="dist/sector64-$VER-x86_64-linux"
OUT="dist/sector64-$VER-x86_64.AppImage"
TOOLS="${TOOLS:-${XDG_CACHE_HOME:-$HOME/.cache}/sector64-build}"

[ -x "$TREE/bin/sector64-gui" ] || {
    echo "error: $TREE not found; run packaging/build-linux.sh first" >&2
    exit 1
}

# fetch URL SHA256 FILE: download it once, and check it every time.
fetch() {
    if ! echo "$2  $TOOLS/$3" | sha256sum -c --status 2>/dev/null; then
        echo "Downloading $3…"
        curl -fsSL -o "$TOOLS/$3.part" "$1"
        echo "$2  $TOOLS/$3.part" | sha256sum -c --status || {
            rm -f "$TOOLS/$3.part"
            echo "error: $1 doesn't match its SHA-256 sum" >&2
            exit 1
        }
        mv "$TOOLS/$3.part" "$TOOLS/$3"
    fi
}
mkdir -p "$TOOLS"
fetch "$TOOL_URL" "$TOOL_SHA256" "$TOOL"
fetch "$RUNTIME_URL" "$RUNTIME_SHA256" "$RUNTIME"
chmod +x "$TOOLS/$TOOL"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT INT TERM
APPDIR="$work/Sector64.AppDir"
mkdir -p "$APPDIR/usr"
cp -r "$TREE/bin" "$TREE/share" "$TREE/doc" "$APPDIR/usr/"
cp packaging/sector64.desktop packaging/sector64.svg "$APPDIR/"
cp packaging/sector64-256.png "$APPDIR/.DirIcon"
# The window, or one of the command-line tools when that's the first word.
cat >"$APPDIR/AppRun" <<'EOS'
#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
case "${1:-}" in
s64*[!a-z0-9]*) ;;
s64*)
    if [ -x "$here/usr/bin/$1" ]; then
        tool=$1
        shift
        exec "$here/usr/bin/$tool" "$@"
    fi
    ;;
esac
exec "$here/usr/bin/sector64-gui" "$@"
EOS
chmod +x "$APPDIR/AppRun"

rm -f "$OUT"
# appimagetool is an AppImage too; unpacking it saves needing FUSE.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 "$TOOLS/$TOOL" --no-appstream \
    --runtime-file "$TOOLS/$RUNTIME" "$APPDIR" "$OUT"
echo "Done: $OUT"
