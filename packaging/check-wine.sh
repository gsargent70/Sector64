#!/usr/bin/env sh
# Check the Windows build under Wine, in a throwaway Wine prefix (never
# ~/.wine), for what a Linux test can't show:
#
#  - cmd.exe leaves `*` in a file name alone, so the tools expand it
#    themselves (CLI-11): `s64ls games\*.d64` lists each disk and
#    `s64conv -d out --to d81 games\*.d64` converts each.
#  - On a fresh Windows, without C64 Pro Mono, the GUI falls back to the
#    built-in C64 font and exports the directory picture (APP-40): the GUI's
#    own test for that, cross-built and run under Wine.
#  - A second copy hands its files to the running one (APP-55): Windows
#    locks files in its own way.
#
# Needs Wine, the x86_64-pc-windows-gnu Rust target and MinGW-w64 (as
# build-windows.sh). Builds with CARGO_BUILD_JOBS if set, else one job per
# 2.5 GB of free memory (1 to 8).
#
#   sh packaging/check-wine.sh
set -eu

cd "$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"

TARGET=x86_64-pc-windows-gnu
for tool in cargo wine x86_64-w64-mingw32-gcc; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "error: '$tool' not found (see the header of this script)" >&2
        exit 1
    fi
done
if [ -z "${CARGO_BUILD_JOBS:-}" ]; then
    jobs=$(( $(awk '/MemAvailable/ {print $2}' /proc/meminfo) / 2621440 ))
    [ "$jobs" -gt 8 ] && jobs=8
    [ "$jobs" -lt 1 ] && jobs=1
    export CARGO_BUILD_JOBS=$jobs
fi

echo "Building the command-line tools for $TARGET…"
cargo build --release --target "$TARGET" -p sector64 --bins
REL="${CARGO_TARGET_DIR:-target}/$TARGET/release"

WORK=$(mktemp -d "${TMPDIR:-/tmp}/s64-wine.XXXXXX")
trap 'rm -rf "$WORK"' EXIT
export WINEPREFIX="$WORK/prefix" WINEDLLOVERRIDES="mscoree,mshtml=" WINEDEBUG=-all
wineboot -i >/dev/null 2>&1 || true

fail() {
    echo "FAILED: $*" >&2
    exit 1
}

# Two disks, made by the Windows tool itself.
mkdir -p "$WORK/run/games"
cp "$REL/s64ls.exe" "$REL/s64conv.exe" "$REL/s64write.exe" "$WORK/run/"
cd "$WORK/run"
wine s64write.exe format 'games\one.d64' "ONE" 01 >/dev/null
wine s64write.exe format 'games\two.d64' "TWO" 02 >/dev/null

echo "cmd.exe: s64ls games\\*.d64"
out=$(wine cmd /c 's64ls games\*.d64' 2>&1 | tr -d '\r')
printf '%s\n' "$out" | grep -q '"ONE' || fail "s64ls didn't list one.d64: $out"
printf '%s\n' "$out" | grep -q '"TWO' || fail "s64ls didn't list two.d64: $out"
[ "$(printf '%s\n' "$out" | grep -c '^==> ')" = 2 ] || fail "not two ==> headers: $out"

echo "cmd.exe: s64conv -d out --to d81 games\\*.d64"
wine cmd /c 's64conv -d out --to d81 games\*.d64' >/dev/null 2>&1 ||
    fail "s64conv exited with an error"
for d in one two; do
    [ "$(wc -c < "out/$d.d81")" = 819200 ] || fail "out/$d.d81 isn't a D81"
done
echo "cmd.exe: s64conv -d card --for sd2iec games\\*.d64"
wine cmd /c 's64conv -d card --for sd2iec games\*.d64' >/dev/null 2>&1 ||
    fail "s64conv --for exited with an error"
[ "$(find card -type f | wc -l)" = 2 ] || fail "not two files exported: $(ls card)"
cd - >/dev/null

echo "Building the GUI's tests for $TARGET…"
exe=$(cargo test --target "$TARGET" -p sector64-gui --no-run --message-format=json 2>/dev/null |
    sed -n 's/.*"executable":"\([^"]*\)".*/\1/p' | tail -n 1)
[ -n "$exe" ] || fail "the GUI's test program wasn't built"
echo "Without C64 Pro Mono (a fresh Wine prefix):"
out=$(wine "$exe" --exact tests::preferences::without_c64_pro_mono_the_built_in_font_is_used \
    --test-threads=1 2>&1 | tr -d '\r')
printf '%s\n' "$out" | grep -q '1 passed' || fail "the font test: $out"
echo "One running copy:"
out=$(wine "$exe" one_copy:: --test-threads=1 2>&1 | tr -d '\r')
printf '%s\n' "$out" | grep -q '5 passed; 0 failed' || fail "the one-copy tests: $out"

echo "All Wine checks passed."
