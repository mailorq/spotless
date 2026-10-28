// SPDX-License-Identifier: GPL-3.0-or-later
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

/// Longer links are refused; no provider page needs more.
pub const MAX_URL_LEN: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UrlError {
    #[error("the link is not a valid URL")]
    Invalid,
    #[error("the link is longer than allowed")]
    TooLong,
    #[error("only https links are accepted")]
    NotHttps,
    #[error("links with a user name or password are refused")]
    Credentials,
    #[error("links with a port are refused")]
    Port,
    #[error("links to an IP address are refused")]
    IpAddress,
    #[error("the site is not one of the supported sources")]
    HostNotAllowed,
}

/// Accepts `input` only as an https link to one of `hosts` (exact names, lowercase): no
/// user name or password, no port other than 443, and a host name, never an IP address.
/// The host is compared after URL normalization, so case, a trailing dot and IDNA forms
/// cannot slip past the list.
pub fn check_url(input: &str, hosts: &[&str]) -> Result<Url, UrlError> {
    if input.len() > MAX_URL_LEN {
        return Err(UrlError::TooLong);
    }
    let url = Url::parse(input.trim()).map_err(|_| UrlError::Invalid)?;
    if url.scheme() != "https" {
        return Err(UrlError::NotHttps);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(UrlError::Credentials);
    }
    if url.port().is_some_and(|port| port != 443) {
        return Err(UrlError::Port);
    }
    let host = match url.host() {
        Some(Host::Domain(host)) => host.trim_end_matches('.').to_owned(),
        Some(Host::Ipv4(_) | Host::Ipv6(_)) => return Err(UrlError::IpAddress),
        None => return Err(UrlError::Invalid),
    };
    if !hosts.contains(&host.as_str()) {
        return Err(UrlError::HostNotAllowed);
    }
    Ok(url)
}

/// Whether a resolved address is a public unicast address. Loopback, private, link-local,
/// unique local, shared (carrier NAT), documentation, benchmarking, multicast, broadcast,
/// reserved and unspecified addresses are not; IPv6 forms that carry an IPv4 address are
/// judged by that address. A client connects only after this holds for the address it
/// resolved, so a name cannot point a request into the local network.
pub fn is_public_address(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => is_public_v6(address),
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let [a, b, c, _] = address.octets();
    !(address.is_unspecified()
        || address.is_loopback()
        || address.is_private()
        || address.is_link_local()
        || address.is_broadcast()
        || address.is_documentation()
        || address.is_multicast()
        || a == 0
        || a >= 240
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (18..20).contains(&b)))
}

/// IPv6 blocks of the IANA special-purpose registry that are not public unicast space:
/// local-use NAT64, IPv4-translated, discard-only, IETF protocol assignments (Teredo among
/// them), documentation, SRv6 segment identifiers and the deprecated site-local block.
const SPECIAL_V6: [(Ipv6Addr, u32); 8] = [
    (Ipv6Addr::new(0x64, 0xff9b, 1, 0, 0, 0, 0, 0), 48),
    (Ipv6Addr::new(0, 0, 0, 0, 0xffff, 0, 0, 0), 96),
    (Ipv6Addr::new(0x100, 0, 0, 0, 0, 0, 0, 0), 64),
    (Ipv6Addr::new(0x2001, 0, 0, 0, 0, 0, 0, 0), 23),
    (Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32),
    (Ipv6Addr::new(0x3fff, 0, 0, 0, 0, 0, 0, 0), 20),
    (Ipv6Addr::new(0x5f00, 0, 0, 0, 0, 0, 0, 0), 16),
    (Ipv6Addr::new(0xfec0, 0, 0, 0, 0, 0, 0, 0), 10),
];

fn in_block(address: Ipv6Addr, (prefix, len): (Ipv6Addr, u32)) -> bool {
    (u128::from(address) ^ u128::from(prefix)) >> (128 - len) == 0
}

fn is_public_v6(address: Ipv6Addr) -> bool {
    if let Some(mapped) = address.to_ipv4_mapped() {
        return is_public_v4(mapped);
    }
    let segments = address.segments();
    let embedded = |high: u16, low: u16| {
        let [h0, h1] = high.to_be_bytes();
        let [l0, l1] = low.to_be_bytes();
        Ipv4Addr::new(h0, h1, l0, l1)
    };
    // NAT64 (64:ff9b::/96) and 6to4 (2002::/16) addresses lead to an IPv4 host.
    if segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return is_public_v4(embedded(segments[6], segments[7]));
    }
    if segments[0] == 0x2002 {
        return is_public_v4(embedded(segments[1], segments[2]));
    }
    !(address.is_unspecified()
        || address.is_loopback()
        || address.is_multicast()
        || address.is_unique_local()
        || address.is_unicast_link_local()
        || segments[..5] == [0, 0, 0, 0, 0]
        || SPECIAL_V6.iter().any(|block| in_block(address, *block)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOSTS: &[&str] = &["music.youtube.com", "soundcloud.com"];

    #[test]
    fn https_links_to_listed_hosts_are_accepted() {
        for link in [
            "https://music.youtube.com/watch?v=abc",
            "https://SoundCloud.com/artist/track",
            "https://soundcloud.com./artist/track",
            "https://soundcloud.com:443/artist",
            "  https://soundcloud.com/artist  ",
        ] {
            assert!(check_url(link, HOSTS).is_ok(), "{link}");
        }
    }

    #[test]
    fn everything_else_is_refused_with_a_reason() {
        let cases = [
            ("not a url", UrlError::Invalid),
            ("http://soundcloud.com/a", UrlError::NotHttps),
            ("file:///etc/passwd", UrlError::NotHttps),
            ("javascript:alert(1)", UrlError::NotHttps),
            ("https://user:pass@soundcloud.com/a", UrlError::Credentials),
            (
                "https://soundcloud.com@evil.example/a",
                UrlError::Credentials,
            ),
            ("https://soundcloud.com:8443/a", UrlError::Port),
            ("https://127.0.0.1/a", UrlError::IpAddress),
            ("https://[::1]/a", UrlError::IpAddress),
            ("https://2130706433/a", UrlError::IpAddress),
            ("https://0x7f.1/a", UrlError::IpAddress),
            (
                "https://soundcloud.com.evil.example/a",
                UrlError::HostNotAllowed,
            ),
            ("https://evilsoundcloud.com/a", UrlError::HostNotAllowed),
            ("https://www.soundcloud.com/a", UrlError::HostNotAllowed),
            ("https://ѕoundcloud.com/a", UrlError::HostNotAllowed),
        ];
        for (link, error) in cases {
            assert_eq!(check_url(link, HOSTS), Err(error), "{link}");
        }
        let long = format!("https://soundcloud.com/{}", "a".repeat(MAX_URL_LEN));
        assert_eq!(check_url(&long, HOSTS), Err(UrlError::TooLong));
    }

    fn public(address: &str) -> bool {
        is_public_address(address.parse().unwrap())
    }

    #[test]
    fn local_and_special_addresses_are_not_public() {
        for address in [
            "0.0.0.0",
            "0.1.2.3",
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "100.127.255.255",
            "192.0.0.8",
            "192.0.2.1",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::127.0.0.1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::a00:1",
            "2002:7f00:1::",
            "2002:a9fe:a9fe::",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "ff02::1",
            "2001:db8::1",
            "64:ff9b:1::a00:1",
            "64:ff9b:1::7f00:1",
            "::ffff:0:a00:1",
            "fec0::1",
            "100::1",
            "2001::1",
            "2001:20::1",
            "3fff::1",
            "5f00::1",
        ] {
            assert!(!public(address), "{address}");
        }
    }

    #[test]
    fn ordinary_internet_addresses_are_public() {
        for address in [
            "1.1.1.1",
            "8.8.8.8",
            "100.63.255.255",
            "100.128.0.1",
            "172.32.0.1",
            "198.20.0.1",
            "2606:4700:4700::1111",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
            "2002:808:808::",
        ] {
            assert!(public(address), "{address}");
        }
    }
}
