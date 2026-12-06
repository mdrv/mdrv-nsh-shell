#!/usr/bin/env bash
# Every version the repo says must be the same one: the workspace's,
# each app's, and the lock's.
set -euo pipefail
cd "$(dirname "$0")/.."

read_version() {
    sed -n 's/^version = "\(.*\)"$/\1/p' "$1" | head -1
}

version=$(read_version Cargo.toml)
[ -n "$version" ] || { echo "Cargo.toml says no version" >&2; exit 1; }

for file in bar/Cargo.toml launch/Cargo.toml; do
    other=$(read_version "$file")
    [ "$other" = "$version" ] || { echo "$file says $other, not $version" >&2; exit 1; }
done

for package in mdrv-bar mdrv-launch; do
    locked=$(grep -A1 "^name = \"$package\"$" Cargo.lock | sed -n 's/^version = "\(.*\)"$/\1/p')
    [ "$locked" = "$version" ] || { echo "the lock says $package is $locked, not $version" >&2; exit 1; }
done
