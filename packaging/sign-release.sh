#!/usr/bin/env sh
# Sign every file of a release with minisign (APP-27), then check each
# signature against the public key in the repo.
#
#   sh packaging/sign-release.sh <dist-folder> <tag> <secret-key-file> [public-key-file]
#
# Each file F gets F.minisig beside it. Its trusted comment (the signed text
# minisign shows on checking) is "sector64 <tag> <file name>", so a signature
# can't be passed off for another file or another version: the app's update
# checker (APP-26) refuses a download whose comment isn't exactly that.
#
# The secret key's password is read from $MINISIGN_PASSWORD (piped to
# minisign); leave it unset for a key without one. The public key defaults to
# packaging/minisign.pub, so a secret key that doesn't match the published
# public key fails here, before anything is uploaded.
#
# Needs: minisign (https://jedisct1.github.io/minisign/).
set -eu

if [ $# -lt 3 ] || [ $# -gt 4 ]; then
    sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//' >&2
    exit 2
fi
dir=$1
tag=$2
key=$3
pub=${4:-$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)/minisign.pub}

if ! command -v minisign >/dev/null 2>&1; then
    echo "error: minisign not found" >&2
    exit 1
fi
for f in "$key" "$pub"; do
    [ -r "$f" ] || { echo "error: can't read $f" >&2; exit 1; }
done

count=0
for f in "$dir"/*; do
    [ -f "$f" ] || continue
    case "$f" in *.minisig) continue ;; esac
    name=$(basename -- "$f")
    comment="sector64 $tag $name"
    printf '%s\n' "${MINISIGN_PASSWORD:-}" |
        minisign -S -s "$key" -m "$f" -t "$comment" >/dev/null
    # The check: the right key, and the comment reads back exactly.
    got=$(minisign -V -p "$pub" -m "$f" 2>/dev/null | sed -n 's/^Trusted comment: //p') || got=
    if [ "$got" != "$comment" ]; then
        echo "error: $name: the signature doesn't check against $pub" >&2
        exit 1
    fi
    echo "signed $name"
    count=$((count + 1))
done
[ "$count" -gt 0 ] || { echo "error: nothing to sign in $dir" >&2; exit 1; }
