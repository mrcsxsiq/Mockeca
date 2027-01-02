# Build plan

One milestone at a time. Finish it, demonstrate it running, then start the next. Each one ends with something usable. The tasks of each milestone are GitHub issues, one pull request per issue.

## M0. Foundation

Workspace from SPEC section 10, a SwiftUI window that shows the engine version through the FFI layer, lint, CI, dependency checks, release pipeline, app icon in place.

**Done when** a clean clone builds with one documented command, and `cargo test` and the Xcode tests pass in CI.

## M1. Prove the idea (do this first, keep it rough)

The thinnest path through the whole product: capture HTTPS from the iOS simulator and from an Android emulator, list it, stop one request at a breakpoint, answer it with a mock. Both are driven with their browsers opening a local test page.

- Spike the proxy crates against the checklist in SPEC section 10. Write the result in `docs/decisions/0001-proxy.md`.
- Create the CA and install it on an emulator and on a booted simulator.
- Set the emulator's proxy. Turn the system proxy on and off for the simulator.
- Table with time, method, path, status. A minimal popup with "continue" and "answer with this JSON".

**Done when**
- the browser of the simulator and that of the emulator show their HTTPS traffic in the window;
- holding one request for 60 seconds does not delay the others;
- the app receives the typed JSON and the server is never called;
- after `kill -9` the Mac is online with the proxy settings it had before, without reopening the app;
- the emulator is left without a proxy when the capture stops.

## M2. Engine

The full resolution order, endpoints, mocks, dynamic values, sequence and random modes, rules, unmatched policy, masking, project folder, `mockeca run`.

**Done when**
- each step and each "easy to get wrong" item in SPEC section 3 has a test;
- the sample rules in `Rules.dc.html` give the same verdicts in the engine;
- an untouched body arrives byte for byte, including gzip, `8.90` and integers above 2^53;
- a saved project contains no captured value from the mask list;
- the CLI serves the sample project in CI without a window.

## M3. Main window

Screens 02 to 09 and 32 to 34: table with columns, inspector, "Next time" box, "Mock this response", context menu, sidebar, dark mode, JSON editor.

**Done when** 10,000 rows scroll smoothly while traffic arrives, every action works from the keyboard, and VoiceOver reads the table and the inspector.

## M4. Breakpoints, complete

Screens 10 to 12 and 08: request and response, editing, the queue, the app giving up, notifications, the menu bar dot.

## M5. Project screens

Endpoints, rules with the tester, scenarios, new endpoint, new response, project list, menu bar panel.

## M6. Devices

First run, connect device with QR code, approval, iPhone, Android phone, emulator, network profiles, a scenario per device, pinning detection.

**Done when** a person who never used a proxy connects an iPhone and an Android phone by following only the app.

## M7. Live messages, log, import and export

WebSocket and SSE, the step-by-step log, HAR, Postman, OpenAPI, cURL.

## M8. Release

Settings, updates, notarized build, the help text.

## Targets

| What | Target | Measured |
|---|---|---|
| Launch to usable window | under 1 s | 0.5 s; 0.7 s for the first launch of a build, which makes the certificate |
| Memory, idle | under 150 MB | 75 MB |
| Time added per passed-through request | under 5 ms on the same machine | 0.05 ms on a kept connection, 0.3 ms with a new one; 0.07 ms for a request that is read |
| Download size | under 30 MB | 16 MB |

Measured on 2 January 2027 on an Apple M3 Max with macOS 27, with the release build of 0.1.0 plus the `mockeca` command. Memory was read 20 s after the window showed, with the first-run sheet open and no device connected. The launches were not made after a restart of the Mac. The times per request are medians of 300 requests over loopback.

To measure again: `swift scripts/measure-app.swift Mockeca.app` for the app, `cargo test --release -p mockeca-core --test performance -- --ignored --nocapture` for the proxy, and the size of the disk image that `scripts/package-dmg.sh` writes.
