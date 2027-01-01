# Prefer the rustup shims, so that rust-toolchain.toml decides the Rust version.
export PATH := $(HOME)/.cargo/bin:/opt/homebrew/opt/rustup/bin:$(PATH)

APP_PROJECT := apps/macos/Mockeca.xcodeproj
DERIVED := build/DerivedData
XCODEBUILD := xcodebuild -project $(APP_PROJECT) -scheme Mockeca \
	-destination 'platform=macOS,arch=arm64' -derivedDataPath $(DERIVED) -quiet

.PHONY: build test run lint lint-reports format strings dmg ffi project clean

build: project
	cargo build --workspace
	$(XCODEBUILD) build

test: project
	cargo test --workspace
	$(XCODEBUILD) test $(TEST_FLAGS)
	scripts/check-strings.sh

run: build
	open $(DERIVED)/Build/Products/Debug/Mockeca.app

lint:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	swiftformat --lint --quiet .
	swiftlint lint --strict --quiet
	cargo deny --log-level error check
	actionlint

# What the linters found, as files in build/lint/.
lint-reports:
	scripts/lint-reports.sh

format:
	cargo fmt --all
	swiftformat --quiet .

# Adds new text to the String Catalog and marks what is no longer used.
strings: build
	scripts/check-strings.sh --update

# Unsigned unless SIGNING_IDENTITY is set; see scripts/package-dmg.sh.
dmg:
	scripts/package-dmg.sh $(or $(VERSION),0.0.0)

# The engine as an XCFramework with its Swift bindings; the app links it.
ffi:
	scripts/build-ffi.sh

project: ffi
	xcodegen generate --quiet --spec apps/macos/project.yml

clean:
	cargo clean
	rm -rf build apps/macos/Generated $(APP_PROJECT)
