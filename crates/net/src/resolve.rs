// SPDX-License-Identifier: GPL-3.0-or-later
use std::fmt;
use std::net::SocketAddr;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use spotless_core::is_public_address;

/// Resolves host names and keeps only public addresses. Every connection asks the resolver,
/// so a name that resolved to a public address at first and to a private one later (DNS
/// rebinding) is refused at the moment of connecting, not only when the link was checked.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            // The connector sets the port of every address it is given.
            let found = tokio::net::lookup_host((host.as_str(), 0)).await?;
            let public = public_only(found);
            if public.is_empty() {
                return Err(Box::new(NoPublicAddress) as _);
            }
            let addrs: Addrs = Box::new(public.into_iter());
            Ok(addrs)
        })
    }
}

/// A name resolved, but only to addresses that are not public. Told apart from other
/// connection failures because trying again cannot help.
#[derive(Debug)]
pub(crate) struct NoPublicAddress;

impl fmt::Display for NoPublicAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the name has no public address")
    }
}

impl std::error::Error for NoPublicAddress {}

pub(crate) fn public_only(addresses: impl IntoIterator<Item = SocketAddr>) -> Vec<SocketAddr> {
    addresses
        .into_iter()
        .filter(|address| is_public_address(address.ip()))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    #[tokio::test]
    async fn a_name_with_only_private_addresses_does_not_resolve() {
        let resolved = PublicResolver
            .resolve(Name::from_str("localhost").unwrap())
            .await;
        let error = resolved.err().expect("localhost has no public address");
        assert!(error.is::<NoPublicAddress>(), "{error}");
    }

    #[test]
    fn only_public_addresses_are_kept() {
        let addresses: Vec<SocketAddr> = [
            "127.0.0.1:0",
            "10.0.0.1:0",
            "192.168.1.1:0",
            "169.254.169.254:0",
            "[::1]:0",
            "[fd00::1]:0",
            "[::ffff:127.0.0.1]:0",
            "93.184.215.14:0",
            "[2606:4700:4700::1111]:0",
        ]
        .iter()
        .map(|address| address.parse().unwrap())
        .collect();
        let kept: Vec<String> = public_only(addresses)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(kept, ["93.184.215.14:0", "[2606:4700:4700::1111]:0"]);
    }
}
