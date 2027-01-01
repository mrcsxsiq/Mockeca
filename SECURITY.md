# Security policy

## Reporting a vulnerability

Please do not open a public issue for a security problem.

Use **Report a vulnerability** in the [Security tab](https://github.com/mrcsxsiq/Mockeca/security) of this repository. The report is private.

Include what you did, what happened and what you expected. Do not attach real captured traffic, tokens, certificates or private keys: reproduce the problem with invented data.

## Supported versions

Mockeca has no release yet. Once it does, only the latest release receives fixes.

## What is in scope

Mockeca installs a certificate authority, changes the system proxy and reads decrypted traffic. Problems that are especially important:

- the private key of the certificate authority leaving the Keychain;
- captured secrets written to disk or exported without being masked;
- an unapproved device using the proxy;
- the system proxy staying on after the app stops.

## How the repository is protected

- Secret scanning, with pushes that contain a secret blocked.
- CodeQL analysis of the workflows, the Rust code and the Swift code, on the default branch and weekly. Pull requests get the same, except that the Swift analysis runs only when they touch the app.
- Private vulnerability reporting and dependency alerts.
- `main` only changes through a pull request, and cannot be force-pushed or deleted.
- Workflows run with a read-only token unless a job asks for more, and every action is pinned to a commit.
- Workflows from outside contributors run only after the maintainer approves them.
- Every file has an owner in `.github/CODEOWNERS`.
