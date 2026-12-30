#!/usr/bin/env sh
# Check the Linux tarball or AppImage on a clean system (APP-24): install only
# what a desktop already has (an X server, OpenGL), run the command-line
# tools, start Sector64 with an empty home folder, see that its window opens
# and take a screenshot.
#
#   sh packaging/check-linux.sh dist/sector64-<ver>-x86_64-linux.tar.gz [FOLDER]
#   sh packaging/check-linux.sh dist/sector64-<ver>-x86_64.AppImage [FOLDER]
#
# CI runs it in containers of several distributions, as root. They have no
# FUSE, so the AppImage unpacks itself (APPIMAGE_EXTRACT_AND_RUN=1).
set -eu

pkg=$(realpath "$1")
shots=$(mkdir -p "${2:-screenshots}" && realpath "${2:-screenshots}")
fail() { echo "error: $*" >&2; exit 1; }

if command -v apt-get >/dev/null 2>&1; then
    apt-get update -qq
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
        xvfb x11-utils imagemagick libgl1-mesa-dri libgl1 libegl1 \
        libxkbcommon-x11-0 libxcursor1 libxrandr2 libxi6 libx11-xcb1 >/dev/null
elif command -v dnf >/dev/null 2>&1; then
    dnf install -y -q xorg-x11-server-Xvfb xwininfo ImageMagick mesa-dri-drivers \
        mesa-libGL mesa-libEGL libxkbcommon-x11 libXcursor libXrandr libXi tar gzip >/dev/null
elif command -v pacman >/dev/null 2>&1; then
    pacman -Syu --noconfirm --needed xorg-server-xvfb xorg-xwininfo imagemagick mesa \
        libxkbcommon-x11 libxcursor libxrandr libxi >/dev/null
else
    fail "no apt-get, dnf or pacman"
fi

work=$(mktemp -d)
case "$pkg" in
*.AppImage)
    app="$work/Sector64.AppImage"
    cp "$pkg" "$app"
    chmod +x "$app"
    export APPIMAGE_EXTRACT_AND_RUN=1
    tool() { "$app" "$@"; }
    shot=appimage.png
    ;;
*)
    tar -C "$work" --strip-components=1 -xzf "$pkg"
    app="$work/bin/sector64-gui"
    if ldd "$app" | grep "not found"; then fail "a library is missing"; fi
    tool() { t=$1; shift; "$work/bin/$t" "$@"; }
    shot=tarball.png
    ;;
esac

# Make a disk with one tool and list it with another.
printf '\001\010hello' >"$work/hello.prg"
(cd "$work" && tool s64write format new.d64 "CLEAN SYSTEM" 01 && tool s64write add new.d64 HELLO hello.prg)
tool s64ls "$work/new.d64" | grep -q HELLO || fail "s64ls doesn't list the disk"

mkdir -p "$work/home"
Xvfb :99 -screen 0 1280x960x24 >/dev/null 2>&1 &
xvfb=$!
sleep 2
env -u WAYLAND_DISPLAY HOME="$work/home" DISPLAY=:99 LIBGL_ALWAYS_SOFTWARE=1 \
    "$app" "$work/new.d64" >"$work/app.log" 2>&1 &
pid=$!
ok=
for _ in $(seq 30); do
    kill -0 "$pid" 2>/dev/null || break
    if DISPLAY=:99 xwininfo -root -tree | grep -q '"Sector64"'; then
        ok=1
        break
    fi
    sleep 1
done
sleep 3
DISPLAY=:99 import -window root "$shots/$shot" || true
kill "$pid" "$xvfb" 2>/dev/null || true
[ -n "$ok" ] || { cat "$work/app.log" >&2; fail "Sector64's window didn't open"; }
echo "OK: $(basename "$pkg") works here."
