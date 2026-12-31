APP_PROJECT := apps/macos/Mockeca.xcodeproj
DERIVED := build/DerivedData
XCODEBUILD := xcodebuild -project $(APP_PROJECT) -scheme Mockeca \
	-destination 'platform=macOS,arch=arm64' -derivedDataPath $(DERIVED) -quiet

.PHONY: build test run project clean

build: project
	cargo build --workspace
	$(XCODEBUILD) build

test: project
	cargo test --workspace
	$(XCODEBUILD) test

run: build
	open $(DERIVED)/Build/Products/Debug/Mockeca.app

project:
	xcodegen generate --quiet --spec apps/macos/project.yml

clean:
	cargo clean
	rm -rf build $(APP_PROJECT)
