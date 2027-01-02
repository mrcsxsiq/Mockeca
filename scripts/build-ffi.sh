#!/bin/sh
# Builds the engine as build/MockecaFFI.xcframework and writes its Swift bindings. Builds the
# `mockeca` command too, which the app carries, as build/cli/mockeca.
# Usage: scripts/build-ffi.sh [debug|release]
set -eu

profile=${1:-debug}
release=
if [ "$profile" = release ]; then release=--release; fi
cd "$(dirname "$0")/.."

target=aarch64-apple-darwin
export MACOSX_DEPLOYMENT_TARGET=15.0

# shellcheck disable=SC2086 # $release is empty or a single flag
cargo build -p mockeca-ffi --target "$target" $release
library=target/$target/$profile/libmockeca_ffi.a

# shellcheck disable=SC2086 # $release is empty or a single flag
cargo build -p mockeca-cli --target "$target" $release
mkdir -p build/cli
cp "target/$target/$profile/mockeca" build/cli/mockeca

bindgen() {
    cargo run --quiet -p mockeca-ffi --features bindgen --bin uniffi-bindgen-swift -- "$@"
}

rm -rf build/ffi build/MockecaFFI.xcframework apps/macos/Generated
bindgen --swift-sources "$library" apps/macos/Generated
bindgen --headers --modulemap --module-name mockeca_ffiFFI --modulemap-filename module.modulemap \
    "$library" build/ffi/headers

xcodebuild -create-xcframework -library "$library" -headers build/ffi/headers \
    -output build/MockecaFFI.xcframework >/dev/null
