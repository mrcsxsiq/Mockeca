#!/bin/sh
# Writes what the linters found to build/lint/, for reviewdog to comment on a pull request.
# `make lint` is what passes or fails; this only reports. To get the formatting changes it formats
# the tree and restores it, so it refuses to run with uncommitted changes.
# Usage: make lint-reports
set -eu
cd "$(dirname "$0")/.."

if [ -n "$(git status --porcelain)" ]; then
    echo "lint-reports: commit or stash your changes first" >&2
    exit 1
fi

reports=build/lint
rm -rf "$reports"
mkdir -p "$reports"

cargo fmt --all || true
swiftformat --quiet . || true
git -c diff.noprefix=false diff --no-color >"$reports/format.diff"
git checkout --quiet -- .

swiftlint lint --quiet --reporter checkstyle | sed "s|$PWD/||g" >"$reports/swiftlint.xml" || true
cargo clippy --workspace --all-targets --message-format=short 2>"$reports/clippy.txt" || true
actionlint -oneline >"$reports/actionlint.txt" || true
