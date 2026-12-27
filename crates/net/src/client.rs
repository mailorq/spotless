// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::HashMap;
use std::io::Write;
use std::time::{Duration, SystemTime};

use reqwest::header::{HeaderMap, LOCATION};
use reqwest::{StatusCode, Url, redirect, tls};
use spotless_core::{UrlError, check_url};
use tokio::sync::SemaphorePermit;

use crate::error::NetError;
use crate::limits::{Gate, HostLimits, RetryPolicy, backoff, retry_after};
use crate::resolve::PublicResolver;

/// Redirects followed for one request; every target is checked like the first link.
const MAX_REDIRECTS: usize = 5;

#[derive(Clone, Debug)]
pub struct ClientConfig {
    /// ASCII host names the client may open, exact; case and a trailing dot do not matter.
    pub hosts: Vec<String>,
    pub user_agent: String,
    pub connect_timeout: Duration,
    /// For the whole request, its redirects and the body included.
    pub timeout: Duration,
    /// The largest body read; a larger answer is refused, not cut.
    pub max_body: u64,
    /// The limits of every listed host without an entry in `host_limits`.
    pub limits: HostLimits,
    pub host_limits: HashMap<String, HostLimits>,
    pub retry: RetryPolicy,
}

impl ClientConfig {
    pub fn new(hosts: &[&str]) -> Self {
        Self {
            hosts: hosts.iter().map(|host| (*host).to_owned()).collect(),
            user_agent: user_agent(),
            connect_timeout: Duration::from_secs(10),
            timeout: Duration::from_secs(30),
            max_body: 4 << 20,
            limits: HostLimits::default(),
            host_limits: HashMap::new(),
            retry: RetryPolicy::default(),
        }
    }

    /// The listed hosts in the form `check_url` compares them.
    fn listed_hosts(&self) -> Vec<String> {
        self.hosts.iter().map(|host| host_key(host)).collect()
    }

    fn gates(&self, hosts: &[String]) -> HashMap<String, Gate> {
        let limits: HashMap<String, HostLimits> = self
            .host_limits
            .iter()
            .map(|(host, limits)| (host_key(host), *limits))
            .collect();
        hosts
            .iter()
            .map(|host| {
                let limits = limits.get(host).copied().unwrap_or(self.limits);
                (host.clone(), Gate::new(limits))
            })
            .collect()
    }
}

/// A host name as `check_url` compares it: lowercase, without a trailing dot.
fn host_key(host: &str) -> String {
    host.trim_end_matches('.').to_ascii_lowercase()
}

/// The name and repository of the project; nothing about the user.
pub fn user_agent() -> String {
    format!(
        "Spotless/{} (+https://github.com/mailorq/spotless)",
        env!("CARGO_PKG_VERSION")
    )
}

#[derive(Clone, Debug)]
pub struct Response {
    /// Where the answer came from, after redirects.
    pub url: Url,
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

/// Which links the client opens.
#[derive(Debug)]
enum Links {
    /// https links to the listed hosts, as `check_url` accepts them.
    Hosts(Vec<String>),
    /// Links to local test servers, each origin with limits of its own host.
    #[cfg(test)]
    Origins(Vec<Url>),
}

/// An HTTP client for untrusted sites: https to listed hosts only, public addresses only,
/// no proxy, no automatic redirects, no decompression, a time limit for each request and a
/// size limit for each answer.
///
/// `get` and `download` are the only ways to send a request, so every request passes the
/// limits of its host:
///
/// ```no_run
/// # async fn load(client: &spotless_net::HttpClient) {
/// let _ = client.get("https://example.org/").await;
/// # }
/// ```
///
/// ```compile_fail
/// # async fn load(client: &spotless_net::HttpClient) {
/// let _ = client.fetch("https://example.org/").await;
/// # }
/// ```
#[derive(Debug)]
pub struct HttpClient {
    inner: reqwest::Client,
    links: Links,
    max_body: u64,
    /// For a request with all its redirects and the body of the last answer.
    timeout: Duration,
    gates: HashMap<String, Gate>,
    retry: RetryPolicy,
}

impl std::fmt::Debug for Gate {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Gate")
    }
}

impl HttpClient {
    pub fn new(config: ClientConfig) -> Result<Self, NetError> {
        let inner = builder(&config)
            .https_only(true)
            .dns_resolver(PublicResolver)
            .build()
            .map_err(|_| NetError::Setup)?;
        let hosts = config.listed_hosts();
        Ok(Self {
            inner,
            gates: config.gates(&hosts),
            links: Links::Hosts(hosts),
            max_body: config.max_body,
            timeout: config.timeout,
            retry: config.retry,
        })
    }

    /// A client for a plain http test server on the loopback address; the address checks
    /// of `new` would refuse it.
    #[cfg(test)]
    pub(crate) fn for_local_server(config: ClientConfig, origin: Url) -> Self {
        Self::for_local_servers(config, vec![origin])
    }

    /// A test client for several plain http origins; their hosts must differ, as `localhost`
    /// and `127.0.0.1` do for one server.
    #[cfg(test)]
    pub(crate) fn for_local_servers(config: ClientConfig, origins: Vec<Url>) -> Self {
        let hosts: Vec<String> = origins
            .iter()
            .map(|origin| origin.host_str().unwrap_or_default().to_owned())
            .collect();
        Self {
            inner: builder(&config).build().unwrap(),
            gates: config.gates(&hosts),
            links: Links::Origins(origins),
            max_body: config.max_body,
            timeout: config.timeout,
            retry: config.retry,
        }
    }

    /// Fetches `link` within the limits of its host and tries again after a 429, a 503, a
    /// server error, a timeout or a failed connection, waiting as `Retry-After` asks or with
    /// growing random delays. A wait a 429 or 503 asks for holds every request to the host.
    /// A successful answer comes back; anything else ends as an error.
    pub async fn get(&self, link: &str) -> Result<Response, NetError> {
        let url = self.check(link)?;
        let gate = self.gate(&url).ok_or(UrlError::HostNotAllowed)?;
        let mut last = NetError::Unreachable;
        for attempt in 0..self.retry.attempts.max(1) {
            let result = {
                let _slot = self.enter(gate).await?;
                self.fetch(url.as_str()).await
            };
            let delay = match result {
                Ok(response) if response.status.is_success() => return Ok(response),
                Ok(response) if matches!(response.status.as_u16(), 429 | 503) => {
                    let wait = retry_after(&response.headers, SystemTime::now());
                    let delay = wait.unwrap_or_else(|| backoff(&self.retry, attempt));
                    // The host that answered asked for the wait, which after a redirect is
                    // not the host of the link.
                    self.gate(&response.url).unwrap_or(gate).pause(delay);
                    if wait.is_some_and(|wait| wait > self.retry.max_wait) {
                        return Err(NetError::RateLimited { retry_after: wait });
                    }
                    last = NetError::RateLimited { retry_after: wait };
                    delay
                }
                Ok(response) if response.status.is_server_error() => {
                    last = NetError::Status(response.status.as_u16());
                    backoff(&self.retry, attempt)
                }
                Ok(response) => return Err(NetError::Status(response.status.as_u16())),
                Err(error @ (NetError::TimedOut | NetError::Unreachable)) => {
                    last = error;
                    backoff(&self.retry, attempt)
                }
                Err(error) => return Err(error),
            };
            if attempt + 1 < self.retry.attempts {
                tokio::time::sleep(delay).await;
            }
        }
        Err(last)
    }

    /// Waits until a request to the host may start: the host is not paused, a slot is free
    /// and a token is due. A pause longer than the policy waits for ends the request as rate
    /// limited before anything is sent.
    async fn enter<'gate>(&self, gate: &'gate Gate) -> Result<SemaphorePermit<'gate>, NetError> {
        loop {
            if let Some(left) = gate.pause_left() {
                if left > self.retry.max_wait {
                    return Err(NetError::RateLimited {
                        retry_after: Some(left),
                    });
                }
                tokio::time::sleep(left).await;
                continue;
            }
            let slot = gate.slots.acquire().await.map_err(|_| NetError::Setup)?;
            gate.rate.until_ready().await;
            // The host may have asked to wait while this request queued.
            if gate.pause_left().is_none() {
                return Ok(slot);
            }
        }
    }

    /// Writes the answer of `link` to `sink` as it arrives and returns its length. The link
    /// and its redirects pass the checks and limits of `get`; nothing is tried again. The
    /// whole download may take `time_limit`, while the start of the answer and every pause
    /// within it get the time limit of the client. `progress` hears the bytes written and the
    /// length the site states. Dropping the future stops the download. After an error or a
    /// stop `sink` holds an incomplete answer.
    pub async fn download(
        &self,
        link: &str,
        sink: &mut (dyn Write + Send),
        max_bytes: u64,
        time_limit: Duration,
        progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    ) -> Result<u64, NetError> {
        let url = self.check(link)?;
        let gate = self.gate(&url).ok_or(UrlError::HostNotAllowed)?;
        let _slot = self.enter(gate).await?;
        let start = self.follow(url.as_str(), deadline_after(time_limit));
        let mut response = tokio::time::timeout(self.timeout, start)
            .await
            .map_err(|_| NetError::TimedOut)??;
        let status = response.status();
        if matches!(status.as_u16(), 429 | 503) {
            let wait = retry_after(response.headers(), SystemTime::now());
            let delay = wait.unwrap_or_else(|| backoff(&self.retry, 0));
            self.gate(response.url()).unwrap_or(gate).pause(delay);
            return Err(NetError::RateLimited { retry_after: wait });
        }
        if !status.is_success() {
            return Err(NetError::Status(status.as_u16()));
        }
        let stated = response.content_length();
        if stated.is_some_and(|len| len > max_bytes) {
            return Err(NetError::TooLarge);
        }
        let mut written = 0;
        loop {
            let chunk = tokio::time::timeout(self.timeout, response.chunk())
                .await
                .map_err(|_| NetError::TimedOut)?
                .map_err(|error| NetError::from_reqwest(&error))?;
            let Some(chunk) = chunk else {
                break;
            };
            written = length_within(written, &chunk, max_bytes)?;
            sink.write_all(&chunk).map_err(NetError::Write)?;
            progress(written, stated);
        }
        sink.flush().map_err(NetError::Write)?;
        Ok(written)
    }

    /// Fetches `link` once and follows redirects, each checked like the link itself. The
    /// answer comes back whatever its status; only its size and time are limited here, so
    /// this stays private to `get`.
    async fn fetch(&self, link: &str) -> Result<Response, NetError> {
        let response = self.follow(link, deadline_after(self.timeout)).await?;
        self.read(response).await
    }

    /// Sends the request for `link` and for every redirect it leads to, up to the first
    /// answer that is not one. The body is left unread.
    async fn follow(
        &self,
        link: &str,
        deadline: tokio::time::Instant,
    ) -> Result<reqwest::Response, NetError> {
        let mut url = self.check(link)?;
        for hop in 0..=MAX_REDIRECTS {
            // A redirect is one more request, to the host it leads to: it waits for a pause
            // of that host and takes one of its tokens.
            if hop > 0
                && let Some(gate) = self.gate(&url)
            {
                if let Some(left) = gate.pause_left() {
                    let time_left = deadline.saturating_duration_since(tokio::time::Instant::now());
                    if left > self.retry.max_wait || left >= time_left {
                        return Err(NetError::RateLimited {
                            retry_after: Some(left),
                        });
                    }
                    tokio::time::sleep(left).await;
                }
                tokio::time::timeout_at(deadline, gate.rate.until_ready())
                    .await
                    .map_err(|_| NetError::TimedOut)?;
            }
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                return Err(NetError::TimedOut);
            }
            let response = self
                .inner
                .get(url.clone())
                .timeout(left)
                .send()
                .await
                .map_err(|error| NetError::from_reqwest(&error))?;
            let status = response.status();
            if !is_redirect(status) {
                return Ok(response);
            }
            let location = response
                .headers()
                .get(LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or(NetError::Status(status.as_u16()))?;
            let next = url.join(location).map_err(|_| UrlError::Invalid)?;
            url = self.check(next.as_str())?;
        }
        Err(NetError::TooManyRedirects)
    }

    /// The limits of the host of `url`, under the name `check_url` compared: a trailing dot
    /// names the same host.
    fn gate(&self, url: &Url) -> Option<&Gate> {
        url.host_str()
            .and_then(|host| self.gates.get(&host_key(host)))
    }

    fn check(&self, link: &str) -> Result<Url, NetError> {
        match &self.links {
            Links::Hosts(hosts) => {
                let hosts: Vec<&str> = hosts.iter().map(String::as_str).collect();
                Ok(check_url(link, &hosts)?)
            }
            #[cfg(test)]
            Links::Origins(origins) => {
                let url = Url::parse(link).map_err(|_| UrlError::Invalid)?;
                if origins.iter().any(|origin| origin.origin() == url.origin()) {
                    Ok(url)
                } else {
                    Err(UrlError::HostNotAllowed.into())
                }
            }
        }
    }

    async fn read(&self, mut response: reqwest::Response) -> Result<Response, NetError> {
        if response
            .content_length()
            .is_some_and(|len| len > self.max_body)
        {
            return Err(NetError::TooLarge);
        }
        let url = response.url().clone();
        let status = response.status();
        let headers = response.headers().clone();
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| NetError::from_reqwest(&error))?
        {
            length_within(body.len() as u64, &chunk, self.max_body)?;
            body.extend_from_slice(&chunk);
        }
        Ok(Response {
            url,
            status,
            headers,
            body,
        })
    }
}

fn builder(config: &ClientConfig) -> reqwest::ClientBuilder {
    // A proxy would resolve names itself, out of reach of the address checks.
    reqwest::Client::builder()
        .no_proxy()
        .redirect(redirect::Policy::none())
        .user_agent(config.user_agent.clone())
        .connect_timeout(config.connect_timeout)
        .timeout(config.timeout)
        .tls_version_min(tls::Version::TLS_1_2)
}

fn is_redirect(status: StatusCode) -> bool {
    matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308)
}

/// The length after `chunk` follows `length` bytes, unless that exceeds `max`; a body
/// without a stated length is limited as it arrives.
fn length_within(length: u64, chunk: &[u8], max: u64) -> Result<u64, NetError> {
    length
        .checked_add(chunk.len() as u64)
        .filter(|total| *total <= max)
        .ok_or(NetError::TooLarge)
}

fn deadline_after(limit: Duration) -> tokio::time::Instant {
    let now = tokio::time::Instant::now();
    // A time limit beyond the range of the clock means none worth counting.
    now.checked_add(limit)
        .unwrap_or_else(|| now + Duration::from_secs(365 * 24 * 60 * 60))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    async fn local(server: &MockServer, adjust: impl FnOnce(&mut ClientConfig)) -> HttpClient {
        let mut config = ClientConfig::new(&[]);
        config.timeout = Duration::from_secs(5);
        config.limits.per_minute = std::num::NonZeroU32::new(60_000).unwrap();
        config.retry = RetryPolicy {
            attempts: 3,
            base_delay: Duration::from_millis(10),
            max_delay: Duration::from_millis(50),
            max_wait: Duration::from_secs(2),
        };
        adjust(&mut config);
        HttpClient::for_local_server(config, Url::parse(&server.uri()).unwrap())
    }

    #[tokio::test]
    async fn an_answer_comes_back_with_status_headers_and_body() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/page"))
            .respond_with(
                ResponseTemplate::new(404)
                    .insert_header("x-test", "yes")
                    .set_body_string("missing"),
            )
            .mount(&server)
            .await;
        let client = local(&server, |_| {}).await;
        let response = client
            .fetch(&format!("{}/page", server.uri()))
            .await
            .unwrap();
        assert_eq!(response.status, StatusCode::NOT_FOUND);
        assert_eq!(response.headers["x-test"], "yes");
        assert_eq!(response.body, b"missing");
    }

    #[tokio::test]
    async fn redirects_are_followed_and_each_target_is_checked() {
        let server = MockServer::start().await;
        Mock::given(path("/from"))
            .respond_with(ResponseTemplate::new(302).insert_header("location", "/to"))
            .mount(&server)
            .await;
        Mock::given(path("/to"))
            .respond_with(ResponseTemplate::new(200).set_body_string("here"))
            .mount(&server)
            .await;
        Mock::given(path("/away"))
            .respond_with(
                ResponseTemplate::new(307)
                    .insert_header("location", "http://169.254.169.254/latest/meta-data"),
            )
            .mount(&server)
            .await;
        let client = local(&server, |_| {}).await;
        let here = client
            .fetch(&format!("{}/from", server.uri()))
            .await
            .unwrap();
        assert_eq!(here.body, b"here");
        let away = client.fetch(&format!("{}/away", server.uri())).await;
        assert!(
            matches!(away, Err(NetError::Refused(UrlError::HostNotAllowed))),
            "{away:?}"
        );
    }

    #[tokio::test]
    async fn a_redirect_loop_ends() {
        let server = MockServer::start().await;
        Mock::given(path("/loop"))
            .respond_with(ResponseTemplate::new(301).insert_header("location", "/loop"))
            .mount(&server)
            .await;
        let client = local(&server, |_| {}).await;
        let result = client.fetch(&format!("{}/loop", server.uri())).await;
        assert!(
            matches!(result, Err(NetError::TooManyRedirects)),
            "{result:?}"
        );
        assert_eq!(
            server.received_requests().await.unwrap().len(),
            MAX_REDIRECTS + 1
        );
    }

    #[tokio::test]
    async fn a_large_answer_is_refused_and_a_slow_one_times_out() {
        let server = MockServer::start().await;
        Mock::given(path("/large"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![b'x'; 2_000]))
            .mount(&server)
            .await;
        Mock::given(path("/slow"))
            .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(3)))
            .mount(&server)
            .await;
        let client = local(&server, |config| {
            config.max_body = 1_000;
            config.timeout = Duration::from_millis(300);
        })
        .await;
        let large = client.fetch(&format!("{}/large", server.uri())).await;
        assert!(matches!(large, Err(NetError::TooLarge)), "{large:?}");
        let slow = client.fetch(&format!("{}/slow", server.uri())).await;
        assert!(matches!(slow, Err(NetError::TimedOut)), "{slow:?}");
    }

    #[tokio::test]
    async fn the_time_limit_covers_the_whole_redirect_chain() {
        let server = MockServer::start().await;
        let delay = Duration::from_millis(300);
        for (from, to) in [("/a", "/b"), ("/b", "/c")] {
            Mock::given(path(from))
                .respond_with(
                    ResponseTemplate::new(302)
                        .insert_header("location", to)
                        .set_delay(delay),
                )
                .mount(&server)
                .await;
        }
        Mock::given(path("/c"))
            .respond_with(ResponseTemplate::new(200).set_delay(delay))
            .mount(&server)
            .await;
        let client = local(&server, |config| {
            config.timeout = Duration::from_millis(700)
        })
        .await;
        let result = client.fetch(&format!("{}/a", server.uri())).await;
        assert!(matches!(result, Err(NetError::TimedOut)), "{result:?}");
    }

    #[tokio::test]
    async fn every_redirect_takes_a_token_of_its_host() {
        let server = MockServer::start().await;
        for (from, to) in [("/r1", "/r2"), ("/r2", "/end")] {
            Mock::given(path(from))
                .respond_with(ResponseTemplate::new(302).insert_header("location", to))
                .mount(&server)
                .await;
        }
        Mock::given(path("/end"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        let client = local(&server, |config| {
            config.limits.per_minute = std::num::NonZeroU32::new(240).unwrap();
        })
        .await;
        let started = std::time::Instant::now();
        client.get(&format!("{}/r1", server.uri())).await.unwrap();
        // Four a second: the two redirects wait a quarter second each.
        assert!(
            started.elapsed() >= Duration::from_millis(450),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_body_without_a_stated_length_is_limited_as_it_arrives() {
        assert_eq!(length_within(0, &[1; 600], 1_000).unwrap(), 600);
        assert!(matches!(
            length_within(600, &[2; 600], 1_000),
            Err(NetError::TooLarge)
        ));
        assert!(matches!(
            length_within(u64::MAX, &[3], u64::MAX),
            Err(NetError::TooLarge)
        ));
    }

    #[tokio::test]
    async fn only_https_links_to_listed_hosts_open() {
        let client = HttpClient::new(ClientConfig::new(&["music.example"])).unwrap();
        for (link, expected) in [
            ("http://music.example/", UrlError::NotHttps),
            ("https://other.example/", UrlError::HostNotAllowed),
            ("https://127.0.0.1/", UrlError::IpAddress),
        ] {
            let result = client.fetch(link).await;
            assert!(
                matches!(&result, Err(NetError::Refused(error)) if *error == expected),
                "{link}: {result:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_listed_host_that_resolves_to_a_private_address_is_not_reached_nor_retried() {
        // localhost resolves without a network; the resolver drops the loopback address.
        let client = HttpClient::new(ClientConfig::new(&["localhost"])).unwrap();
        let started = std::time::Instant::now();
        let result = client.get("https://localhost/").await;
        assert!(
            matches!(result, Err(NetError::PrivateAddress)),
            "{result:?}"
        );
        // Retries would wait a random part of 1 s, 2 s and 4 s.
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_host_written_with_a_trailing_dot_passes_the_limits_of_its_host() {
        let client = HttpClient::new(ClientConfig::new(&["localhost"])).unwrap();
        let url = client.check("https://localhost./").unwrap();
        let gate = client.gate(&url).expect("the host is listed");
        assert!(std::ptr::eq(gate, &client.gates["localhost"]));
    }

    /// Answers `first` once and `then` afterwards, noting when each request arrived.
    struct Clocked {
        arrivals: std::sync::Arc<std::sync::Mutex<Vec<std::time::Instant>>>,
        first: ResponseTemplate,
        then: ResponseTemplate,
    }

    impl wiremock::Respond for Clocked {
        fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
            let mut arrivals = self.arrivals.lock().unwrap();
            arrivals.push(std::time::Instant::now());
            if arrivals.len() == 1 {
                self.first.clone()
            } else {
                self.then.clone()
            }
        }
    }

    #[tokio::test]
    async fn a_wait_asked_of_one_request_holds_every_request_to_the_host() {
        let server = MockServer::start().await;
        let arrivals = std::sync::Arc::default();
        Mock::given(path("/busy"))
            .respond_with(Clocked {
                arrivals: std::sync::Arc::clone(&arrivals),
                first: ResponseTemplate::new(429).insert_header("retry-after", "1"),
                then: ResponseTemplate::new(200),
            })
            .mount(&server)
            .await;
        let client = local(&server, |config| config.limits.concurrent = 4).await;
        let link = format!("{}/busy", server.uri());
        let later = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            client.get(&link).await
        };
        let (first, second) = tokio::join!(client.get(&link), later);
        assert!(first.is_ok() && second.is_ok(), "{first:?} {second:?}");
        let arrivals = arrivals.lock().unwrap().clone();
        assert_eq!(arrivals.len(), 3);
        for arrival in &arrivals[1..] {
            let after = arrival.duration_since(arrivals[0]);
            assert!(after >= Duration::from_millis(950), "{after:?}");
        }
    }

    #[tokio::test]
    async fn a_long_wait_asked_by_the_host_ends_later_requests_before_they_are_sent() {
        let server = MockServer::start().await;
        Mock::given(path("/closed"))
            .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "3600"))
            .mount(&server)
            .await;
        Mock::given(path("/open"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        let client = local(&server, |_| {}).await;
        let closed = client.get(&format!("{}/closed", server.uri())).await;
        assert!(
            matches!(closed, Err(NetError::RateLimited { .. })),
            "{closed:?}"
        );
        let open = client.get(&format!("{}/open", server.uri())).await;
        assert!(
            matches!(
                open,
                Err(NetError::RateLimited { retry_after: Some(wait) }) if wait > Duration::from_secs(3500)
            ),
            "{open:?}"
        );
        assert_eq!(hits(&server).await, 1);
    }

    #[tokio::test]
    async fn listed_hosts_and_their_limits_match_whatever_case_they_are_written_in() {
        let mut config = ClientConfig::new(&["LocalHost."]);
        config.host_limits.insert(
            "LOCALHOST".to_owned(),
            HostLimits {
                concurrent: 7,
                per_minute: std::num::NonZeroU32::new(60).unwrap(),
            },
        );
        let client = HttpClient::new(config).unwrap();
        assert_eq!(client.gates["localhost"].slots.available_permits(), 7);
        let result = client.get("https://localhost/").await;
        assert!(
            matches!(result, Err(NetError::PrivateAddress)),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn a_redirect_is_not_sent_to_a_host_that_asked_to_wait() {
        let server = MockServer::start().await;
        Mock::given(path("/slow"))
            .respond_with(
                ResponseTemplate::new(302)
                    .insert_header("location", "/target")
                    .set_delay(Duration::from_millis(500)),
            )
            .mount(&server)
            .await;
        Mock::given(path("/closed"))
            .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "3600"))
            .mount(&server)
            .await;
        Mock::given(path("/target"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        let client = local(&server, |config| config.limits.concurrent = 2).await;
        let closed = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            client.get(&format!("{}/closed", server.uri())).await
        };
        let slow = format!("{}/slow", server.uri());
        let (redirected, closed) = tokio::join!(client.get(&slow), closed);
        assert!(
            matches!(closed, Err(NetError::RateLimited { .. })),
            "{closed:?}"
        );
        assert!(
            matches!(redirected, Err(NetError::RateLimited { .. })),
            "{redirected:?}"
        );
        assert_eq!(hits(&server).await, 2, "the redirect target was asked");
    }

    #[tokio::test]
    async fn a_wait_is_kept_by_the_host_that_asked_for_it() {
        let server = MockServer::start().await;
        let port = server.address().port();
        Mock::given(path("/hop"))
            .respond_with(
                ResponseTemplate::new(302)
                    .insert_header("location", format!("http://localhost:{port}/busy")),
            )
            .mount(&server)
            .await;
        Mock::given(path("/busy"))
            .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "3600"))
            .mount(&server)
            .await;
        Mock::given(path("/ok"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        let mut config = ClientConfig::new(&[]);
        config.limits.per_minute = std::num::NonZeroU32::new(60_000).unwrap();
        let client = HttpClient::for_local_servers(
            config,
            vec![
                Url::parse(&format!("http://127.0.0.1:{port}")).unwrap(),
                Url::parse(&format!("http://localhost:{port}")).unwrap(),
            ],
        );
        let hop = client.get(&format!("http://127.0.0.1:{port}/hop")).await;
        assert!(matches!(hop, Err(NetError::RateLimited { .. })), "{hop:?}");
        let other = client.get(&format!("http://localhost:{port}/ok")).await;
        assert!(
            matches!(other, Err(NetError::RateLimited { .. })),
            "{other:?}"
        );
        assert_eq!(hits(&server).await, 2);
        client
            .get(&format!("http://127.0.0.1:{port}/ok"))
            .await
            .unwrap();
    }

    /// A server for one request that states `length` bytes and sends `parts`, waiting before
    /// each, then closes the connection.
    fn paced_server(length: usize, parts: Vec<(Duration, &'static [u8])>) -> Url {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n");
            let _ = stream.write_all(head.as_bytes());
            for (pause, part) in parts {
                std::thread::sleep(pause);
                let _ = stream.write_all(part);
            }
        });
        Url::parse(&format!("http://{address}/file")).unwrap()
    }

    async fn download_from(url: &Url, max_bytes: u64) -> (Result<u64, NetError>, Vec<u8>) {
        let mut config = ClientConfig::new(&[]);
        config.timeout = Duration::from_millis(400);
        let client = HttpClient::for_local_server(config, url.clone());
        let mut sink = Vec::new();
        let result = client
            .download(
                url.as_str(),
                &mut sink,
                max_bytes,
                Duration::from_secs(10),
                &|_, _| {},
            )
            .await;
        (result, sink)
    }

    #[tokio::test]
    async fn a_download_may_take_longer_than_one_request_while_data_keeps_coming() {
        let pause = Duration::from_millis(150);
        let parts: Vec<(Duration, &'static [u8])> = vec![(pause, b"ab"); 5];
        let (result, sink) = download_from(&paced_server(10, parts), 100).await;
        assert_eq!(result.unwrap(), 10);
        assert_eq!(sink, b"ababababab");
    }

    #[tokio::test]
    async fn a_download_that_stalls_or_ends_early_fails() {
        let stalled = vec![
            (Duration::ZERO, b"ab".as_slice()),
            (Duration::from_secs(2), b"cd".as_slice()),
        ];
        let (result, _) = download_from(&paced_server(4, stalled), 100).await;
        assert!(matches!(result, Err(NetError::TimedOut)), "{result:?}");

        let cut = vec![(Duration::ZERO, b"ab".as_slice())];
        let (result, _) = download_from(&paced_server(4, cut), 100).await;
        assert!(matches!(result, Err(NetError::Unreachable)), "{result:?}");
    }

    #[tokio::test]
    async fn a_download_stops_at_the_size_limit() {
        let parts = vec![(Duration::ZERO, b"abcdefgh".as_slice())];
        let (result, sink) = download_from(&paced_server(8, parts), 4).await;
        assert!(matches!(result, Err(NetError::TooLarge)), "{result:?}");
        assert!(sink.is_empty());
    }

    #[tokio::test]
    async fn a_download_follows_checked_redirects_and_takes_only_a_success() {
        let server = MockServer::start().await;
        Mock::given(path("/from"))
            .respond_with(ResponseTemplate::new(302).insert_header("location", "/file"))
            .mount(&server)
            .await;
        Mock::given(path("/file"))
            .respond_with(ResponseTemplate::new(200).set_body_string("content"))
            .mount(&server)
            .await;
        Mock::given(path("/away"))
            .respond_with(
                ResponseTemplate::new(302).insert_header("location", "https://other.example/x"),
            )
            .mount(&server)
            .await;
        Mock::given(path("/gone"))
            .respond_with(ResponseTemplate::new(404).set_body_string("missing"))
            .mount(&server)
            .await;
        let client = local(&server, |_| {}).await;
        let seen = std::sync::Mutex::new(Vec::new());
        let mut sink = Vec::new();
        let limit = Duration::from_secs(5);
        let link = |name: &str| format!("{}/{name}", server.uri());
        let length = client
            .download(&link("from"), &mut sink, 100, limit, &|done, total| {
                seen.lock().unwrap().push((done, total));
            })
            .await
            .unwrap();
        assert_eq!((length, sink.as_slice()), (7, b"content".as_slice()));
        assert_eq!(seen.lock().unwrap().last(), Some(&(7, Some(7))));

        let mut sink = Vec::new();
        let away = client
            .download(&link("away"), &mut sink, 100, limit, &|_, _| {})
            .await;
        assert!(matches!(away, Err(NetError::Refused(_))), "{away:?}");
        let gone = client
            .download(&link("gone"), &mut sink, 100, limit, &|_, _| {})
            .await;
        assert!(matches!(gone, Err(NetError::Status(404))), "{gone:?}");
        assert!(sink.is_empty());
    }

    #[tokio::test]
    async fn a_download_reports_that_its_target_could_not_be_written() {
        struct Full;
        impl std::io::Write for Full {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::StorageFull.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let url = paced_server(2, vec![(Duration::ZERO, b"ab".as_slice())]);
        let client = HttpClient::for_local_server(ClientConfig::new(&[]), url.clone());
        let result = client
            .download(
                url.as_str(),
                &mut Full,
                100,
                Duration::from_secs(5),
                &|_, _| {},
            )
            .await;
        assert!(
            matches!(&result, Err(NetError::Write(error)) if error.kind() == std::io::ErrorKind::StorageFull),
            "{result:?}"
        );
    }

    async fn hits(server: &MockServer) -> usize {
        server.received_requests().await.unwrap().len()
    }

    #[tokio::test]
    async fn a_server_error_is_tried_again_and_a_client_error_is_not() {
        let server = MockServer::start().await;
        Mock::given(path("/flaky"))
            .respond_with(ResponseTemplate::new(503))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(path("/flaky"))
            .respond_with(ResponseTemplate::new(200).set_body_string("ok"))
            .mount(&server)
            .await;
        Mock::given(path("/gone"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server)
            .await;
        Mock::given(path("/broken"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&server)
            .await;
        let client = local(&server, |_| {}).await;
        let ok = client
            .get(&format!("{}/flaky", server.uri()))
            .await
            .unwrap();
        assert_eq!(ok.body, b"ok");
        assert_eq!(hits(&server).await, 2);
        let gone = client.get(&format!("{}/gone", server.uri())).await;
        assert!(matches!(gone, Err(NetError::Status(404))), "{gone:?}");
        assert_eq!(hits(&server).await, 3);
        let broken = client.get(&format!("{}/broken", server.uri())).await;
        assert!(matches!(broken, Err(NetError::Status(500))), "{broken:?}");
        assert_eq!(hits(&server).await, 6);
    }

    #[tokio::test]
    async fn retry_after_is_waited_for_unless_it_asks_for_too_long() {
        let server = MockServer::start().await;
        Mock::given(path("/busy"))
            .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "1"))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(path("/busy"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        Mock::given(path("/closed"))
            .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "3600"))
            .mount(&server)
            .await;
        let client = local(&server, |_| {}).await;
        let started = std::time::Instant::now();
        client.get(&format!("{}/busy", server.uri())).await.unwrap();
        assert!(started.elapsed() >= Duration::from_secs(1));
        let closed = client.get(&format!("{}/closed", server.uri())).await;
        assert!(
            matches!(
                closed,
                Err(NetError::RateLimited { retry_after: Some(wait) }) if wait == Duration::from_secs(3600)
            ),
            "{closed:?}"
        );
        assert_eq!(hits(&server).await, 3);
    }

    #[tokio::test]
    async fn requests_to_one_host_are_spaced_and_run_one_at_a_time() {
        let server = MockServer::start().await;
        Mock::given(path("/slow"))
            .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_millis(200)))
            .mount(&server)
            .await;
        Mock::given(path("/fast"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        let spaced = local(&server, |config| {
            config.limits = HostLimits {
                concurrent: 4,
                per_minute: std::num::NonZeroU32::new(240).unwrap(),
            };
        })
        .await;
        let started = std::time::Instant::now();
        for _ in 0..3 {
            spaced.get(&format!("{}/fast", server.uri())).await.unwrap();
        }
        // Four a second: the second and third request wait a quarter second each.
        assert!(
            started.elapsed() >= Duration::from_millis(450),
            "{:?}",
            started.elapsed()
        );

        let serial = local(&server, |_| {}).await;
        let started = std::time::Instant::now();
        let link = format!("{}/slow", server.uri());
        let (a, b, c) = tokio::join!(serial.get(&link), serial.get(&link), serial.get(&link));
        assert!(a.is_ok() && b.is_ok() && c.is_ok());
        assert!(
            started.elapsed() >= Duration::from_millis(600),
            "{:?}",
            started.elapsed()
        );
    }
}
