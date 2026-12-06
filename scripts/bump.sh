#!/usr/bin/env bash
# Say `version` in every place the repo keeps one, prove it, and leave
# it in a commit.
set -euo pipefail
cd "$(dirname "$0")/.."

version=${1:-}
[ -n "$version" ] || { echo "a version is X.Y.Z: just bump 1.2.3" >&2; exit 1; }
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "a version is X.Y.Z, not \`$version\`" >&2; exit 1; }
if ! (git diff --quiet && git diff --cached --quiet); then
    echo "the tree is dirty; commit or put it aside first" >&2
    exit 1
fi

# The first `version` line of each file is its own: a dependency's
# version sits in a longer line.
sed -i "0,/^version = \".*\"\$/s//version = \"$version\"/" Cargo.toml bar/Cargo.toml launch/Cargo.toml
cargo update -w --quiet
bash scripts/version-check.sh

git add Cargo.toml bar/Cargo.toml launch/Cargo.toml Cargo.lock
git commit -q -m "repo: Release v$version"
echo "v$version is committed; \`just tag\` marks it"
