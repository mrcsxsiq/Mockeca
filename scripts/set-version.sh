#!/bin/sh
# Sets the version of the whole project, or with --check says whether it already is that.
# Usage: scripts/set-version.sh [--check] X.Y.Z
set -eu

check=
if [ "${1:-}" = --check ]; then
    check=1
    shift
fi
version=${1:?usage: set-version.sh [--check] X.Y.Z}
cd "$(dirname "$0")/.."

if ! printf '%s' "$version" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+'; then
    echo "not a version: $version" >&2
    exit 1
fi

# The line of each file that holds the version.
cargo_line='^version = '
app_line='^ *MARKETING_VERSION: '

if [ -z "$check" ]; then
    sed -i.bak "/$cargo_line/s/\"[^\"]*\"/\"$version\"/" Cargo.toml
    sed -i.bak "/$app_line/s/\"[^\"]*\"/\"$version\"/" apps/macos/project.yml
    rm Cargo.toml.bak apps/macos/project.yml.bak
    cargo update --workspace --quiet
fi

for file in Cargo.toml apps/macos/project.yml; do
    if ! grep -E "$cargo_line|$app_line" "$file" | grep -qF "\"$version\""; then
        echo "$file is not at version $version" >&2
        exit 1
    fi
done
