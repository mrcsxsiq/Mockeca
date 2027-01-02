#!/bin/sh
# Builds the release app and packs it into a disk image with its checksum.
# Usage: scripts/package-dmg.sh VERSION
#
# With SIGNING_IDENTITY set, the app is signed; with NOTARY_KEY_PATH, NOTARY_KEY_ID and
# NOTARY_ISSUER_ID also set, the image is notarized. Without them the file name says "unsigned".
set -eu

version=${1:?usage: package-dmg.sh VERSION}
cd "$(dirname "$0")/.."

derived=build/DerivedData
app=$derived/Build/Products/Release/Mockeca.app

scripts/build-ffi.sh release
# The notices of the libraries inside the app, which their licences ask to travel with it. Written
# where XcodeGen takes it into the app.
ruby scripts/licences.rb >apps/macos/Generated/ThirdPartyLicences.txt
xcodegen generate --quiet --spec apps/macos/project.yml
xcodebuild -project apps/macos/Mockeca.xcodeproj -scheme Mockeca -configuration Release \
    -destination 'platform=macOS,arch=arm64' -derivedDataPath "$derived" \
    MARKETING_VERSION="$version" -quiet build

suffix=-unsigned
if [ -n "${SIGNING_IDENTITY:-}" ]; then
    # What is inside the app is signed before the app.
    codesign --force --options runtime --timestamp --sign "$SIGNING_IDENTITY" "$app/Contents/Helpers/mockeca"
    codesign --force --options runtime --timestamp --sign "$SIGNING_IDENTITY" "$app"
    codesign --verify --strict "$app"
    suffix=
fi

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp -R "$app" "$stage/"
cp LICENSE "$stage/LICENSE.txt"
cp "$app/Contents/Resources/ThirdPartyLicences.txt" "$stage/THIRD-PARTY-LICENCES.txt"
ln -s /Applications "$stage/Applications"

mkdir -p dist
dmg=dist/Mockeca-$version$suffix.dmg
hdiutil create -quiet -volname Mockeca -srcfolder "$stage" -ov -format UDZO "$dmg"

if [ -z "$suffix" ] && [ -n "${NOTARY_KEY_PATH:-}" ]; then
    xcrun notarytool submit "$dmg" --key "$NOTARY_KEY_PATH" --key-id "$NOTARY_KEY_ID" \
        --issuer "$NOTARY_ISSUER_ID" --wait
    xcrun stapler staple "$dmg"
fi

(cd dist && shasum -a 256 "${dmg#dist/}" >"${dmg#dist/}.sha256")
echo "$dmg"
