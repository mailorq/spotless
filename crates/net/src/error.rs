// SPDX-License-Identifier: GPL-3.0-or-later
use std::error::Error;
use std::time::Duration;

use spotless_core::UrlError;

use crate::resolve::NoPublicAddress;

#[derive(Debug, thiserror::Error)]
pub enum NetError {
    /// The link, or a redirect it led to, is not one the client may open.
    #[error("the link is refused: {0}")]
    Refused(#[from] UrlError),
    #[error("the site redirected too many times")]
    TooManyRedirects,
    #[error("the site answered with status {0}")]
    Status(u16),
    #[error("the answer is larger than allowed")]
    TooLarge,
    #[error("the site did not answer in time")]
    TimedOut,
    /// The site asks to wait longer than a request may; the caller schedules a later attempt.
    #[error("the site limits requests")]
    RateLimited { retry_after: Option<Duration> },
    /// The name of the site resolves only to addresses outside the public internet.
    #[error("the site resolves only to addresses that are not public")]
    PrivateAddress,
    /// A failed name lookup, a refused or reset connection, or a failed TLS handshake.
    #[error("the site could not be reached")]
    Unreachable,
    /// The target of a download could not be written.
    #[error("the download could not be written")]
    Write(#[source] std::io::Error),
    #[error("the network client could not be set up")]
    Setup,
}

impl NetError {
    pub(crate) fn from_reqwest(error: &reqwest::Error) -> Self {
        if error.is_timeout() {
            return Self::TimedOut;
        }
        let mut cause: Option<&(dyn Error + 'static)> = Some(error);
        while let Some(current) = cause {
            if current.is::<NoPublicAddress>() {
                return Self::PrivateAddress;
            }
            cause = current.source();
        }
        Self::Unreachable
    }
}
