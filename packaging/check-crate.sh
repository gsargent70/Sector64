#!/bin/sh
# Check what crates.io and docs.rs would get (CLI-12), without publishing:
# the documentation builds with no broken links, and the package has what it
# needs, builds by itself and names no home folder.
#
#   sh packaging/check-crate.sh
#
# Publishing is the maintainer's: `cargo publish` can't be undone.
set -eu
cd "$(dirname "$0")/.."
jobs=${CARGO_BUILD_JOBS:-4}
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --lib --jobs "$jobs"
cargo test --doc --jobs "$jobs"
# --allow-dirty: a PR's files needn't be committed to be checked.
cargo package --quiet --allow-dirty --jobs "$jobs"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
crate=${CARGO_TARGET_DIR:-target}/package/sector64-$version.crate
list=$(tar -tzf "$crate")
for want in src/lib.rs src/easyflash/menu.bin docs/CRATE.md CLI.md LICENSE-MIT \
    LICENSE-APACHE examples/list.rs src/bin/s64ls.rs; do
    echo "$list" | grep -qx "sector64-$version/$want" || { echo "missing: $want"; exit 1; }
done
if echo "$list" | grep -E '/(gui|tests|packaging|fuzz|dist)/|CLAUDE|HAND-TESTING'; then
    echo "these don't belong in the crate"
    exit 1
fi
# (/home/me is the made-up home in CLI.md's examples.)
if tar -xzOf "$crate" | grep -aE '/home/[a-z]+|@gmail' | grep -av '/home/me/'; then
    echo "a home folder or an address is in the crate"
    exit 1
fi
size=$(wc -c <"$crate")
echo "sector64-$version.crate: $(echo "$list" | wc -l) files, $((size / 1024)) KB. All crate checks passed."
