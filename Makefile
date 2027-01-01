# Prefer the rustup shims, so that rust-toolchain.toml decides the Rust version.
export PATH := $(HOME)/.cargo/bin:/opt/homebrew/opt/rustup/bin:$(PATH)

APP_PROJECT := apps/macos/Mockeca.xcodeproj
DERIVED := build/DerivedData
XCODEBUILD := xcodebuild -project $(APP_PROJECT) -scheme Mockeca \
	-destination 'platform=macOS,arch=arm64' -derivedDataPath $(DERIVED) -quiet

.PHONY: build test run lint format dmg project clean

build: project
	cargo build --workspace
	$(XCODEBUILD) build

test: project
	cargo test --workspace
	$(XCODEBUILD) test

run: build
	open $(DERIVED)/Build/Products/Debug/Mockeca.app

lint:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	swiftformat --lint --quiet .
	swiftlint lint --strict --quiet
	cargo deny --log-level error check

format:
	cargo fmt --all
	swiftformat --quiet .

# Unsigned unless SIGNING_IDENTITY is set; see scripts/package-dmg.sh.
dmg:
	scripts/package-dmg.sh $(or $(VERSION),0.0.0)

project:
	xcodegen generate --quiet --spec apps/macos/project.yml

clean:
	cargo clean
	rm -rf build $(APP_PROJECT)
