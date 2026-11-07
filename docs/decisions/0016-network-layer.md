# 0016 Network layer

Date verified: 2026-11-07 (crates.io API; reqwest 0.13.5 sources; FSF license list; RustSec advisory database through cargo-deny)

## Finding

- reqwest 0.13.5 (MIT OR Apache-2.0, MSRV 1.85) is already in the lock file through Tauri, without TLS. Its default TLS is rustls with the aws-lc-rs provider and rustls-platform-verifier, which checks certificates against the trust store of the operating system. With `rustls-no-provider` a client panics unless a process-wide provider was installed first.
- aws-lc-rs 1.19.0 and aws-lc-sys 0.47.0 build on Windows MSVC without CMake or NASM installed (34 s, measured). ring 0.17.14 has had no release since 2025-03.
- The TLS stack needs the ISC license (rustls-webpki, untrusted, aws-lc-rs, aws-lc-sys). The FSF license list calls ISC "a free software license, and compatible with the GNU GPL" (https://www.gnu.org/licenses/license-list.html#ISC).
- RUSTSEC-2026-0382: rustls-webpki before 0.103.16 may accept certificate paths with distrusted emSign intermediates; 0.103.16 (2026-10-20) fixes it.
- reqwest takes a DNS resolver (`ClientBuilder::dns_resolver`) and asks it for every new connection. The connector sets the port of the addresses it gets back. Without the `gzip`, `brotli`, `deflate` and `zstd` features no answer is decompressed. Proxies from the environment are used unless `no_proxy()` is set, and a proxy resolves names itself.

## Decision

- One HTTP client (`crates/net`, `HttpClient`) for every request to an untrusted site:
  - Links: https only and only to hosts the caller lists, through `check_url` (no credentials, no port, no IP literal).
  - Addresses: a resolver that keeps only public addresses (`is_public_address`); every connection goes through it, so a name that later resolves to a private address (DNS rebinding) is refused when the connection is made. Proxies are off, since a proxy would resolve names out of reach of this check.
  - Redirects: automatic redirects are off; the client follows at most 5 itself and checks every target like the first link, so a redirect cannot lead to another host, a private address or plain http.
  - Limits: 10 s to connect, 30 s for a request with its body, 4 MiB for an answer by default; a larger answer is refused, by its stated length or as it arrives, never cut. No decompression, so a small answer cannot grow in memory.
  - TLS: rustls with aws-lc-rs and the platform verifier, TLS 1.2 at least.
  - User-Agent: the project name, version and repository; nothing about the user.
- ISC is added to the licenses `deny.toml` allows.

## Sources

- https://crates.io/api/v1/crates/reqwest, /aws-lc-rs, /aws-lc-sys, /ring, /rustls, /rustls-webpki, /rustls-platform-verifier (versions, features, licences, MSRV)
- reqwest 0.13.5 sources: `src/async_impl/client.rs` (provider selection, builder options), `src/dns/resolve.rs`, `src/redirect.rs`
- https://www.gnu.org/licenses/license-list.html#ISC
- https://rustsec.org/advisories/RUSTSEC-2026-0382
