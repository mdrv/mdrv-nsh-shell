#!/usr/bin/env bash
# A tag the head carries must be the version the files say, and an
# annotated one; an untagged head asks nothing.
set -euo pipefail
cd "$(dirname "$0")/.."

tag=$(git describe --exact-match --tags 2>/dev/null) || exit 0

[ "$(git cat-file -t "$tag")" = "tag" ] || {
    echo "$tag is a lightweight tag; a release is an annotated one" >&2
    exit 1
}

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
[ "$tag" = "v$version" ] || {
    echo "the head is tagged $tag, but the files say $version" >&2
    exit 1
}
