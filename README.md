# Mockeca

A native macOS app that shows the HTTP traffic of your mobile app and mocks it, in the same window.

> **Status: design stage.** There is nothing to download or run yet. The images below are prototypes with invented data.

![Traffic list with the inspector open](design/screens/02-main-window.png)

## What it is for

- **Inspect** every request and response of an app running on a phone, simulator or emulator.
- **Mock** a response, starting from the one you are looking at.
- **Stop** a request or a response at a breakpoint, edit it, and decide what goes on.

Going from "I see this response" to "next time return this edited version" takes one click.

![A request held at a breakpoint](design/screens/08-breakpoint-in-main-window.png)

It is built with a Rust engine and a SwiftUI interface, for macOS 15 or later on Apple Silicon.

## Documents

| Document | What is in it |
|---|---|
| [Specification](docs/SPEC.md) | Behaviour, architecture, file format and known traps |
| [Screens](docs/SCREENS.md) | Every screen, with its image |
| [Build plan](docs/PLAN.md) | Milestones and acceptance criteria |

Progress is tracked in the issues and milestones of this repository.

## Contributions

Outside code contributions are not accepted for now.

## Security

Mockeca decrypts traffic, so security matters here. See [SECURITY.md](SECURITY.md) to report a problem.

## Licence

All rights reserved. See [LICENSE](LICENSE).
