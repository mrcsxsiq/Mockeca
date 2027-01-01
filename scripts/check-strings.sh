#!/bin/sh
# Fails when the app shows text that the String Catalog does not have, or keeps text it no longer shows.
# Usage: scripts/check-strings.sh [--update], after a debug build of the app.
set -eu
cd "$(dirname "$0")/.."
mode=${1:-}

catalog=apps/macos/Resources/Localizable.xcstrings
objects=build/DerivedData/Build/Intermediates.noindex/Mockeca.build/Debug/Mockeca.build/Objects-normal/arm64

synced=$(mktemp -d)
trap 'rm -rf "$synced"' EXIT
cp "$catalog" "$synced/"

# One argument per file of the app that the compiler extracted strings from.
set --
for data in "$objects"/*.stringsdata; do
    set -- "$@" --stringsdata "$data"
done
xcrun xcstringstool sync "$synced/Localizable.xcstrings" "$@"

if [ "$mode" = --update ]; then
    cp "$synced/Localizable.xcstrings" "$catalog"
elif ! diff -u "$catalog" "$synced/Localizable.xcstrings"; then
    echo "error: $catalog is out of date; run \"make strings\" and check the result" >&2
    exit 1
fi
