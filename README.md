# Mockeca

[![CI](https://github.com/mrcsxsiq/Mockeca/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/mrcsxsiq/Mockeca/actions/workflows/ci.yml)

A native macOS app that shows the HTTP traffic of your mobile app and mocks it, in the same window.

> **Status: early development.** The first builds are not signed by Apple yet (see [Install](#install)). The images below are prototypes with invented data.

![Traffic list with the inspector open](design/screens/02-main-window.png)

## What it is for

- **Inspect** every request and response of an app running on a phone, simulator or emulator.
- **Mock** a response, starting from the one you are looking at.
- **Stop** a request or a response at a breakpoint, edit it, and decide what goes on.

Going from "I see this response" to "next time return this edited version" takes one click.

![A request held at a breakpoint](design/screens/08-breakpoint-in-main-window.png)

It is built with a Rust engine and a SwiftUI interface, for macOS 15 or later on Apple Silicon.

## Install

For macOS 15 or later on Apple Silicon. Download the disk image from [Releases](https://github.com/mrcsxsiq/Mockeca/releases) and drag Mockeca to Applications, or use Homebrew:

```sh
brew install --cask mrcsxsiq/tap/mockeca
```

A build with `unsigned` in its file name has no Apple Developer ID, so macOS blocks it. Check that the file you have is the one published, with the `.sha256` file downloaded next to it:

```sh
shasum -a 256 -c Mockeca-*.dmg.sha256
```

Then open Mockeca once, go to System Settings > Privacy & Security and choose **Open Anyway**.

## Build

On a Mac with Apple Silicon, Xcode 26 or later and [Homebrew](https://brew.sh):

```sh
brew install rustup xcodegen swiftformat swiftlint cargo-deny actionlint shellcheck
make build
```

`make test` runs the engine and app tests, `make run` opens the app, `make lint` checks formatting, lint and dependencies, and `make format` fixes the formatting. The Rust version is pinned in `rust-toolchain.toml`. The Xcode project is generated from `apps/macos/project.yml` and is not committed. The app links the Rust engine through `build/MockecaFFI.xcframework`, which `make ffi` builds together with its Swift bindings.

Text the app shows lives in `apps/macos/Resources/Localizable.xcstrings`. `make strings` adds new text to it, and `make test` fails while it is out of date.

The app is signed to run on your own Mac. To sign it with a team, create `apps/macos/Config/Signing.local.xcconfig`, which Git ignores:

```
CODE_SIGN_STYLE = Automatic
CODE_SIGN_IDENTITY = Apple Development
DEVELOPMENT_TEAM = YOUR_TEAM_ID
```

## The app

`make run` opens it. It listens on port 9090. "Connect device" points the running Android emulators or the booted iOS simulators at it, as the command line options below do, and explains how to set up an iPhone or an Android phone on the same Wi-Fi: proxy, certificate and trust. The app listens to the network only while that sheet is open or a device is allowed, and a new device is refused until you allow it. A host shows as "Not read" until you press "Read"; its requests are listed from its next connection on. A host whose certificate an app refuses, as one that pins its server's does, shows as "Refused", with why and a button that passes it through. The Devices screen gives each device its own scenario and network, from 4G to no internet, and says whether HTTPS is read from it. Live messages lists the messages of WebSockets and server-sent events, holds those of the server to be edited, released or discarded, and sends messages of your own. The Log says, step by step, why each request got its answer, and exports as a `.log` file. File > Import… adds endpoints to the project from a HAR file, a Postman collection, an OpenAPI description or a cURL command, with their secrets hidden. File > Export… writes the project as a folder, its recorded responses as HAR or its endpoints as OpenAPI, masked too. Settings (⌘,) lists the hosts and what to do with each, manages the certificate and the names to hide, installs the `mockeca` command, and changes the port and HTTP/2, what happens when the app opens, the company proxy of a network that has one and how much traffic is kept. Quitting puts every setting back.

The tag at the left of a request stops the next ones with the same method, host and path, before they reach the server. A popup lets you continue, or answer with a JSON of your own, which the app receives byte for byte.

File > All Projects… lists and creates [project folders](docs/PROJECT-FORMAT.md), and File > Open Project… opens any other. The mocks, rules and scenarios of the open project then answer, and Saved endpoints in the sidebar edits its endpoints and their responses, adds new ones and lists what was saved from the server (with secrets hidden, kept only on your computer); "Answered by" names the one that did. Rules in the sidebar lists the rules in the order they are tried, edits them and shows what one would do with a captured request. Scenarios is a table with a column for each scenario: turn one on, choose who answers each endpoint in it and copy the command that runs it with no window. The icon in the menu bar opens a panel that switches the mocks, the scenario and the answers of recent endpoints without the window.

This is a first version of the windows in the images above.

## Command line

The app carries the `mockeca` command: Settings, Command line, installs it. Without the app, `cargo run` builds and runs it, as below.

The proxy runs on its own, without the window. It listens on this computer only, decrypts the hosts you name, or that the project names, and tunnels the others:

```sh
cargo run -p mockeca-cli -- run --read api.example.com
cargo run -p mockeca-cli -- certificate > mockeca-ca.pem
```

A device has to trust that certificate to be read. The first run creates it, with its private key in your Keychain. The app's setup screen can make this Mac trust it, after you type your password; to undo that, delete the certificate named "Mockeca CA" in Keychain Access.

### A project

Give it a [project folder](docs/PROJECT-FORMAT.md) and it answers with its mocks, rules and scenarios. The one in `fixtures/` is a sample with invented data:

```sh
cargo run -p mockeca-cli -- run fixtures/CornerMarket.mockeca --scenario "Everything down" --report mockeca.json
```

`--unmatched pass|error|drop` decides what happens to requests with no mock, whatever the project says. A breakpoint gets the unmatched error, since nobody can answer it. When it stops, `--report` lists the requests with no mock, the ones a breakpoint stopped and the mocks nothing used.

### In CI

```sh
mockeca run MyApp.mockeca --new-certificate ca.pem --report mockeca.json
```

`--new-certificate` makes a certificate for that run only and writes it to the file, for the client to trust; its key stays in memory. This is how every run works on Linux, where the command also runs. Stop it with `SIGINT` or `SIGTERM`: it exits with 0 after writing the report, 1 when the run fails and 2 on bad usage.

### Devices

With `--emulator`, on macOS or Linux, the running Android emulators use the proxy until it stops, and the certificate is left in their Downloads folder. Install it once: search for "CA certificate" in the Settings of the emulator. Browsers accept it; an app has to allow user certificates in its `network_security_config`.

`--simulator` and `--system-proxy` need macOS. With `--simulator`, the booted iOS simulators are made to trust the certificate, and the system proxy is turned on, because a simulator uses the network of the Mac.

With `--system-proxy`, this Mac uses the proxy until it stops. Only the network service in use is changed, and it is put back as it was, also when the process is killed. If the Mac already uses a proxy, nothing is changed: Mockeca cannot go through another proxy yet.

A build you compile yourself is not signed with a stable identity, so macOS asks again for the Keychain item after each build.

## Documents

| Document | What is in it |
|---|---|
| [Guide](docs/GUIDE.md) | Using the app: connecting each kind of device and what to do when something fails |
| [Specification](docs/SPEC.md) | Behaviour, architecture, file format and known traps |
| [Screens](docs/SCREENS.md) | Every screen, with its image |
| [Build plan](docs/PLAN.md) | Milestones and acceptance criteria |

Progress is tracked in the issues and milestones of this repository.

## Contributions

Outside code contributions are not accepted for now. How branches and releases work is in [CONTRIBUTING.md](CONTRIBUTING.md).

## Security

Mockeca decrypts traffic, so security matters here. See [SECURITY.md](SECURITY.md) to report a problem.

## Licence

Copyright (c) 2026 Marcos Paulo Farias.

Mockeca is free software under the [GNU General Public License v3.0](LICENSE) (`GPL-3.0-only`), with no warranty.

The licence does not grant rights to the Mockeca name or icon: a modified version needs its own.

The libraries inside the app keep their own licences. Their notices are in `THIRD-PARTY-LICENCES.txt`, in the disk image and in the app.
