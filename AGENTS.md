# Mockeca

Native macOS app that inspects the HTTP traffic of mobile apps and mocks it at the same time, with breakpoints. Rust engine, SwiftUI shell.

**Current state:** the engine forwards HTTP and HTTPS and answers with the mocks, rules and scenarios of a project folder. `mockeca run` does that with no window, on macOS and Linux, and reports what had no mock. The app shows the traffic, connects iOS simulators and Android emulators through the engine and UniFFI, lets an iPhone or an Android phone of the local network use the proxy once the user allows it, says when an app refuses the certificate and lets its host pass through, gives each device its own scenario and network profile, sets up a new Mac in three steps, holds, edits and sends the messages of WebSockets and server-sent events, logs why each request got its answer, imports HAR, Postman, OpenAPI and cURL, exports the project as a folder, HAR or OpenAPI, goes through a company proxy, has Settings for the proxy, the hosts, security and the command line, holds a request at a breakpoint, lists, creates and switches projects, edits and adds their endpoints and responses, and saves responses of the server with secrets hidden. `make build` builds both; `make test` runs their tests. The screens in `design/` are clickable prototypes with fake data; nothing in them captures real traffic.

## Read in this order

1. `docs/SPEC.md`: behaviour, architecture, file format, known traps. This is the source of truth for behaviour.
2. `docs/SCREENS.md`: every screen, its image and its prototype source.
3. `docs/PLAN.md`: build order with acceptance criteria. Work one milestone at a time.

When the spec and a screen disagree about behaviour, the spec wins. For layout, spacing and color, the screen wins. If neither answers it, ask instead of guessing.

## Rules

- Mockeca is licensed under `GPL-3.0-only`; the name and the icon are not part of that grant.
- **This repository is public.** Never commit secrets, keys, private links, personal data, or names of other products that are not needed to describe interoperability.
- Everything in the repository is in English: code, comments, commits, issues, documentation and user-facing text.
- User-facing text goes through a String Catalog (`make strings` updates it). The app ships in English only for now.
- The engine (`crates/mockeca-core`) never depends on UI code. The app and the CLI are both thin clients of the same engine.
- Use native macOS controls and behaviour (menus, shortcuts, focus, VoiceOver, dark mode). Do not embed a web view and do not port the prototypes' HTML.
- Never write a captured secret to disk in clear text: mask first, save after (SPEC section 9).
- Never leave the system proxy on after the app stops, including after a crash.
- A JSON body that the user did not edit must be delivered byte for byte. Never round-trip it through a parser.
- Every rule of the resolution order (SPEC section 3) needs a test in the engine, without UI.
- Ask before adding a dependency that brings a browser engine, a runtime or telemetry. No copyleft dependencies in what ships with the app, except MPL-2.0; `cargo-deny` rejects GPL, LGPL and AGPL. Tools that only run in CI and are never distributed are not covered.
- A pull request needs the approval of the review bot on its last commit, and also of the maintainer when someone else opened it; a new commit drops the approvals (`scripts/approvals.rb`).
- One issue per pull request. Commit messages follow Conventional Commits. CI checks pull requests against these rules (`Dangerfile`, rules in `scripts/pr_rules.rb`).
- A change to the interface also updates `design/`.
- Target: macOS 15 or later, Apple Silicon. Bundle identifier: `app.mockeca`.

## Branches and releases

The flow is in `CONTRIBUTING.md`. In short:

- Work goes on `feature/<issue>-<short-name>` from `develop`, with a pull request into `develop`, squashed. `develop` is the default branch.
- `main` holds only released code. Only `release/X.Y.Z` and `hotfix/X.Y.Z` go into it, with a merge commit, and `main` is then merged back into `develop`.
- A release is the tag `vX.Y.Z` on `main`. The Release workflow waits for the approval of a maintainer: never give it in their name.
- Never push straight to `main` or `develop`, and never move a `v*` tag.

## Not decided yet: ask the maintainer

The signing team for release builds. Do not invent it.
