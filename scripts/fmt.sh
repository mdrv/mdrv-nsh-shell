#!/usr/bin/env bash
# Format the workspace's own packages, and only them: `--all` would reach
# the nsh fork's crates through the path dependencies, and they follow
# nsh's own nightly format. With `--check`, say what differs and fail.
set -euo pipefail
cd "$(dirname "$0")/.."

packages=()
while read -r name; do
  packages+=(-p "$name")
done < <(cargo metadata --no-deps --format-version 1 |
  python3 -c "import json, sys
for package in json.load(sys.stdin)['packages']:
    print(package['name'])")

cargo fmt "${packages[@]}" "$@"
