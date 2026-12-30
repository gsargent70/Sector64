#!/usr/bin/env sh
# Install the Flatpak for this user and check it (APP-24): its libraries are
# in the runtime, the tools work, it can start a program outside its sandbox
# (Run in VICE, Real Drive), and the window stays up for 10 seconds.
#
#   sh packaging/check-flatpak.sh dist/sector64-<ver>-x86_64.flatpak
#
# For CI: it adds Flathub and downloads the runtime. Needs flatpak and xvfb.
set -eu

APP=io.github.gsargent70.Sector64
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user -y --noninteractive "$1"

flatpak run --command=sh "$APP" -c '
    set -e
    if ldd /app/bin/sector64-gui | grep "not found"; then exit 1; fi
    cd "$XDG_CACHE_HOME"
    s64write format new.d64 "IN A BOX" 01
    s64ls new.d64 | grep -q "IN A BOX"
'
mkdir -p "$HOME/.local/bin"
probe="$HOME/.local/bin/sector64-outside-probe"
trap 'rm -f "$probe"' EXIT
printf '#!/bin/sh\ntest ! -e /.flatpak-info && echo outside\n' >"$probe"
chmod +x "$probe"
said=$(dbus-run-session -- flatpak run --command=flatpak-spawn "$APP" --host "$probe")
[ "$said" = outside ] || { echo "error: can't start a program outside (said '$said')" >&2; exit 1; }

status=0
xvfb-run -a dbus-run-session -- timeout 10 flatpak run "$APP" || status=$?
[ "$status" = 124 ] || { echo "error: it ended by itself ($status)" >&2; exit 1; }
echo "OK: the Flatpak installs and works."
