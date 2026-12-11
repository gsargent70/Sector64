#!/bin/sh
# Takes the itch.io page's screenshots of the demo disks, with no clicks:
#
#   OFFSCREEN=/path/to/offscreen.sh sh packaging/itch/make-screenshots.sh [OUT_DIR]
#
# A debug build of the GUI (target/debug/sector64-gui, with the
# SECTOR64_DEBUG hooks) runs on an invisible desktop made by OFFSCREEN (the
# desktop-gui-testing skill's offscreen.sh: headless sway, grim). Each run
# gets a private mount namespace (unshare) with a made-up home at
# /home/c64, so the path bars show nothing of this machine. The disks come
# from make_demo.py. Needs unshare, sway, grim, python3 and the CLI tools
# (target/debug or on PATH).
set -eu
cd "$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)"
OUT="${1:-packaging/itch/screenshots}"
: "${OFFSCREEN:?set OFFSCREEN to offscreen.sh}"
SIZE="${SIZE:-1200x720}"
mkdir -p "$OUT"
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
bins=target/debug
[ -x "$bins/s64write" ] || bins=$(dirname "$(command -v s64write)")
python3 packaging/itch/make_demo.py "$work/demo" "$bins" >/dev/null
mkdir -p "$work/bin"
cp target/debug/sector64-gui "$work/bin/"

cat > "$work/inner.sh" <<'EOF'
#!/bin/sh
# Inside the namespace: a made-up home with the demo disks in ~/C64.
set -e
W="$1"; shift
mount -t tmpfs tmpfs /home
mkdir -p /home/c64/C64 /home/c64/.config
cp "$W"/demo/demo.d64 "$W"/demo/backup.d81 /home/c64/C64/
export HOME=/home/c64 XDG_CONFIG_HOME=/home/c64/.config XDG_DATA_HOME=/home/c64/.local/share
cd /home/c64/C64
exec "$W/bin/sector64-gui" "$@"
EOF

# shot NAME "SECTOR64_DEBUG actions" FILE [FILE]
shot() {
    name=$1 hooks=$2
    shift 2
    SECTOR64_DEBUG="$hooks" "$OFFSCREEN" --size "$SIZE" --env-file "$work/env" \
        unshare -rm sh "$work/inner.sh" "$work" "$@" >"$work/$name.log" 2>&1 &
    pid=$!
    sleep "${WAIT:-8}"
    (. "$work/env" && grim "$OUT/$name.png")
    kill "$pid"
    wait "$pid" 2>/dev/null || true
    rm -f "$work/env"
    echo "$OUT/$name.png"
}

C=/home/c64/C64
shot 01-picture "preview;mode=pic;select=2" "$C/demo.d64"
shot 02-two-disks "dual;select=2" "$C/demo.d64" "$C/backup.d81"
shot 03-basic "preview;mode=basic;select=1" "$C/demo.d64"
shot 04-sprites "preview;mode=gfx;select=4" "$C/demo.d64"
shot 05-disk-map "show=map;select=2" "$C/demo.d64"
shot 06-real-drive "show=drive" "$C/demo.d64"
shot 07-disassembly "preview;mode=dis;select=5" "$C/demo.d64"
