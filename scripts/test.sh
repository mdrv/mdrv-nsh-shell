#!/usr/bin/env bash
# Clippy, then every test, with the testing faces on. The bar's tests ride
# the modules' fixtures and clippy needs them too: without them a test
# module's import is a false error. Clippy's warnings do not fail the run:
# the bar carries dozens older than this file.
set -euo pipefail
cd "$(dirname "$0")/.."

features=mdrv-bar/testing,mdrv-launch/testing,nsh-mpris/testing,nsh-osk/testing,nsh-upower/testing,nsh-tray/testing,nsh-audio/testing

cargo clippy --workspace --all-targets --features "$features"
cargo test --workspace --features "$features"
