// SPDX-License-Identifier: GPL-3.0-or-later
use std::time::Duration;

use reqwest::header::{HeaderMap, LOCATION};
use reqwest::{StatusCode, Url, redirect, tls};
use spotless_core::{UrlError, check_url};

use crate::error::NetError;
use crate::resolve::PublicResolver;

/// Redirects followed for one request; every target is checked like the first link.
const MAX_REDIRECTS: usize = 5;

#[derive(Clone, Debug)]
pub struct ClientConfig {
    /// Host names the client may open, exact and lowercase.
    pub hosts: Vec<String>,
    pub user_agent: String,
    pub connect_timeout: Duration,
    /// For the whole request, the body included.
    pub timeout: Duration,
    /// The largest body read; a larger answer is refused, not cut.
    pub max_body: u64,
}

impl ClientConfig {
    pub fn new(hosts: &[&str]) -> Self {
        Self {
            hosts: hosts.iter().map(|host| (*host).to_owned()).collect(),
            user_agent: user_agent(),
            connect_timeout: Duration::from_secs(10),
            timeout: Duration::from_secs(30),
            max_body: 4 << 20,
        }
    }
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
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

/// Which links the client opens.
#[derive(Debug)]
enum Links {
    /// https links to the listed hosts, as `check_url` accepts them.
    Hosts(Vec<String>),
    /// Links to one local test server.
    #[cfg(test)]
    Origin(Url),
}

/// An HTTP client for untrusted sites: https to listed hosts only, public addresses only,
/// no proxy, no automatic redirects, no decompression, a time limit for each request and a
/// size limit for each answer.
#[derive(Debug)]
pub struct HttpClient {
    inner: reqwest::Client,
    links: Links,
    max_body: u64,
}

impl HttpClient {
    pub fn new(config: ClientConfig) -> Result<Self, NetError> {
        let inner = builder(&config)
            .https_only(true)
            .dns_resolver(PublicResolver)
            .build()
            .map_err(|_| NetError::Setup)?;
        Ok(Self {
            inner,
            links: Links::Hosts(config.hosts),
            max_body: config.max_body,
        })
    }

    /// A client for a plain http test server on the loopback address; the address checks
    /// of `new` would refuse it.
    #[cfg(test)]
    pub(crate) fn for_local_server(config: ClientConfig, origin: Url) -> Self {
        Self {
            inner: builder(&config).build().unwrap(),
            links: Links::Origin(origin),
            max_body: config.max_body,
        }
    }

    /// Fetches `link` and follows redirects, each checked like the link itself. The answer
    /// comes back whatever its status; only its size and time are limited here.
    pub async fn fetch(&self, link: &str) -> Result<Response, NetError> {
        let mut url = self.check(link)?;
        for _ in 0..=MAX_REDIRECTS {
            let response = self
                .inner
                .get(url.clone())
                .send()
                .await
                .map_err(|error| NetError::from_reqwest(&error))?;
            let status = response.status();
            if !is_redirect(status) {
                return self.read(response).await;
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

    fn check(&self, link: &str) -> Result<Url, NetError> {
        match &self.links {
            Links::Hosts(hosts) => {
                let hosts: Vec<&str> = hosts.iter().map(String::as_str).collect();
                Ok(check_url(link, &hosts)?)
            }
            #[cfg(test)]
            Links::Origin(origin) => {
                let url = Url::parse(link).map_err(|_| UrlError::Invalid)?;
                if url.origin() == origin.origin() {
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
        let status = response.status();
        let headers = response.headers().clone();
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| NetError::from_reqwest(&error))?
        {
            append_within(&mut body, &chunk, self.max_body)?;
        }
        Ok(Response {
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

/// Adds `chunk` to `body` unless that makes it larger than `max`; a body without a stated
/// length is limited as it arrives.
fn append_within(body: &mut Vec<u8>, chunk: &[u8], max: u64) -> Result<(), NetError> {
    if body.len() as u64 + chunk.len() as u64 > max {
        return Err(NetError::TooLarge);
    }
    body.extend_from_slice(chunk);
    Ok(())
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

    #[test]
    fn a_body_without_a_stated_length_is_limited_as_it_arrives() {
        let mut body = Vec::new();
        append_within(&mut body, &[1; 600], 1_000).unwrap();
        assert!(matches!(
            append_within(&mut body, &[2; 600], 1_000),
            Err(NetError::TooLarge)
        ));
        assert_eq!(body.len(), 600);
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
    async fn a_listed_host_that_resolves_to_a_private_address_is_not_reached() {
        // localhost resolves without a network; the resolver drops the loopback address.
        let client = HttpClient::new(ClientConfig::new(&["localhost"])).unwrap();
        let result = client.fetch("https://localhost/").await;
        assert!(matches!(result, Err(NetError::Unreachable)), "{result:?}");
    }
}
