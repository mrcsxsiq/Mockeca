# 0001: Proxy foundation

Date: 2026-12-31. Status: accepted.

## Decision

The proxy is built on [`hudsucker`](https://crates.io/crates/hudsucker) 0.25, which sits on `tokio`, `hyper`, `rustls` and `rcgen`.

`hudsucker` was preferred to `http-mitm-proxy` for its larger community. Writing directly on `hyper` was the fallback if it failed a check: we would then own CONNECT, TLS interception, certificate caching, ALPN and the WebSocket upgrade.

## Checks

The checks of SPEC section 10 are tests in [`crates/mockeca-core/tests/proxy_foundation.rs`](../../crates/mockeca-core/tests/proxy_foundation.rs). All passed.

| Check | Result |
|---|---|
| Match a response to its request over HTTP/2 | The handler is cloned for each request, so what it learns from the request is there for the response. Checked with 50 requests on one connection, answered out of order. |
| Stream bodies | Each part reaches the client before the body ends. |
| Server-sent events | Same: one event at a time. |
| Tunnel a host without decrypting it | The client is shown the certificate of the origin. |
| Hold one request for minutes | Held for three minutes while other requests on the same connection went through. |

Two more things the product depends on were checked:

- When the app gives up on a held request, over HTTP/1.1 or HTTP/2, the handler is dropped. This is how a breakpoint learns that the app is gone (SPEC section 6).
- A body that nobody edited arrives byte for byte.

## What we write ourselves

- **Certificate authority.** `hudsucker` accepts any `CertificateAuthority`. The built-in one writes every host as a DNS name, so a client that calls a server by IP address rejects the certificate. Ours also loads its key from the Keychain.
- **Upstream proxy.** Decrypted traffic leaves through a connector we provide, which can go through an upstream proxy. Tunnelled hosts are connected to directly, so behind a company proxy we have to answer their CONNECT ourselves.

## Limits seen

- Inside a CONNECT tunnel, plain text is only read when it starts with `GET`, as a WebSocket handshake does. Anything else that is not TLS is tunnelled.

## Not checked yet

- WebSocket messages. `hudsucker` has a handler for them.
- Keeping the letter case of HTTP/1.1 header names. `hyper` has an option for it.
