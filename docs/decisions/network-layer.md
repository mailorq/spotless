# Network layer

Date verified: 2026-11-07 (crates.io API; reqwest 0.13.5 sources; FSF license list; RustSec advisory database through cargo-deny)

## Finding

- reqwest 0.13.5 (MIT OR Apache-2.0, MSRV 1.85) is already in the lock file through Tauri, without TLS. Its default TLS is rustls with the aws-lc-rs provider and rustls-platform-verifier, which checks certificates against the trust store of the operating system. With `rustls-no-provider` a client panics unless a process-wide provider was installed first.
- aws-lc-rs 1.19.0 and aws-lc-sys 0.47.0 build on Windows MSVC without CMake or NASM installed (34 s, measured). ring 0.17.14 has had no release since 2025-03.
- The TLS stack needs the ISC license (rustls-webpki, untrusted, aws-lc-rs, aws-lc-sys). The FSF license list calls ISC "a free software license, and compatible with the GNU GPL" (https://www.gnu.org/licenses/license-list.html#ISC).
- RUSTSEC-2026-0382: rustls-webpki before 0.103.16 may accept certificate paths with distrusted emSign intermediates; 0.103.16 (2026-10-20) fixes it.
- reqwest takes a DNS resolver (`ClientBuilder::dns_resolver`) and asks it for every new connection. The connector sets the port of the addresses it gets back. Without the `gzip`, `brotli`, `deflate` and `zstd` features no answer is decompressed. Proxies from the environment are used unless `no_proxy()` is set, and a proxy resolves names itself.

## Decision

- The application makes one kind of request, the download of the pinned ffmpeg build the user asks for ([FFmpeg on request](ffmpeg-on-request.md)). Otherwise the client is a library for track sources ([track sources](local-library-and-track-sources.md)).
- One HTTP client (`crates/net`, `HttpClient`) for every request to an untrusted site. `get` and `download` are its only request methods, so every request passes the limits of its host. The limits live in the client, so a process keeps one client for a given host.
  - Links: https only and only to hosts the caller lists, through `check_url` (no credentials, no port, no IP literal). Listed hosts and the keys of per-host limits are compared in lowercase without a trailing dot, as `check_url` compares links.
  - Addresses: a resolver that keeps only public addresses (`is_public_address`); every connection goes through it, so a name that later resolves to a private address (DNS rebinding) is refused when the connection is made. Such a refusal is its own error (`PrivateAddress`) and is not tried again. Proxies are off, since a proxy would resolve names out of reach of this check.
  - Redirects: automatic redirects are off; the client follows at most 5 itself and checks every target like the first link, so a redirect cannot lead to another host, a private address or plain http.
  - Limits: 10 s to connect, 30 s for a request with all its redirects and the body of the last answer, 4 MiB for an answer by default; a larger answer is refused, by its stated length or as it arrives, never cut. No decompression, so a small answer cannot grow in memory.
  - TLS: rustls with aws-lc-rs and the platform verifier, TLS 1.2 at least.
  - User-Agent: the project name, version and repository; nothing about the user.
  - Downloads: `download` writes a large answer to a writer as it arrives, under the same link, address and redirect checks and under a size limit the caller gives. The caller's time limit covers the whole download; the start of the answer and every pause within it are held to the 30 s of the client. Nothing is tried again, and dropping the future stops it.
- Limits per host: a semaphore bounds the requests that run at once (1 by default) and a token bucket (governor 0.10.4, MIT, `std` only) the requests that start, spread evenly with no burst (60 a minute by default, slow enough for any public API), so a restart cannot fire a minute's worth at once. A redirect holds the slot of the first host, waits for a pause of the host it leads to and takes a token of that host; a pause longer than the policy waits for, or than the time left, ends the request as rate limited.
- Retries: after a 429, a 503, another server error, a timeout or a failed connection a request is tried again, 4 times in all by default. The wait is what `Retry-After` asks (seconds or an HTTP date, read with httpdate 1.0.3; a number beyond the range of `u64` is a very long wait, every wait is capped at a day, a malformed value is ignored), otherwise exponential backoff with full jitter (a random delay up to 1 s doubled per attempt, at most 30 s). After a 429 or a 503 the wait holds every request to the host that answered (after a redirect, the host it led to), not only the request that was told. A wait above 60 s is not waited for: the request, and every other request to the host while the wait lasts, ends as rate limited with that time, for the caller to try much later. Other client errors are not tried again.
- ISC is added to the licenses `deny.toml` allows.

## Sources

- https://crates.io/api/v1/crates/reqwest, /aws-lc-rs, /aws-lc-sys, /ring, /rustls, /rustls-webpki, /rustls-platform-verifier (versions, features, licences, MSRV)
- reqwest 0.13.5 sources: `src/async_impl/client.rs` (provider selection, builder options), `src/dns/resolve.rs`, `src/redirect.rs`
- https://www.gnu.org/licenses/license-list.html#ISC
- https://rustsec.org/advisories/RUSTSEC-2026-0382
