#!/usr/bin/env sh
# Point the AUR packages at a release: the version, the SHA-256 sums of what
# they download, and .SRCINFO. Needs makepkg (Arch), and the release has to be
# on GitHub already.
#
#   sh packaging/aur/update.sh 1.0.26
set -eu

version=${1:?usage: update.sh VERSION}
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
src=$(mktemp -d)
trap 'rm -rf "$src"' EXIT INT TERM

for pkg in sector64 sector64-bin; do
    cd "$here/$pkg"
    sed -i -e "s/^pkgver=.*/pkgver=$version/" -e "s/^pkgrel=.*/pkgrel=1/" PKGBUILD
    sum=$(SRCDEST="$src" BUILDDIR="$src" makepkg -g 2>/dev/null | sed -n "s/^sha256sums=('\(.*\)')$/\1/p")
    [ -n "$sum" ] && [ "$sum" != SKIP ] || { echo "error: couldn't download $pkg $version" >&2; exit 1; }
    sed -i "s/^sha256sums=.*/sha256sums=('$sum')/" PKGBUILD
    makepkg --printsrcinfo >.SRCINFO
    echo "$pkg $version: $sum"
done
