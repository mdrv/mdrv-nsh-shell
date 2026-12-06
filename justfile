# mdrv-nsh-shell's every command. prek.toml only calls these recipes, so a commit and a push run the same gate a person does.
set shell := ["bash", "-cu"]

# list every recipe
default:
    @just --list

# format the workspace's own packages, by hand: a hook never rewrites a file
fmt:
    scripts/fmt.sh

# everything a commit must pass first: the format, the scripts' shell, the versions
check:
    scripts/fmt.sh --check
    shellcheck scripts/*.sh
    bash scripts/version-check.sh

# the whole workspace: clippy, then every test, as CI runs them too
test:
    scripts/test.sh

# everything a push and a release must pass first: check, then test
gate: check
    just test

# say the version in every place the repo keeps one, and commit it
bump version:
    bash scripts/bump.sh "{{version}}"

# mark the head with the version the files say, annotated, once
tag *note:
    bash scripts/tag.sh "{{note}}"
