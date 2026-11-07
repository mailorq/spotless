// SPDX-License-Identifier: GPL-3.0-or-later
use std::time::Duration;

use spotless_core::UrlError;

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
    /// No public address, a refused or reset connection, or a failed TLS handshake.
    #[error("the site could not be reached")]
    Unreachable,
    #[error("the network client could not be set up")]
    Setup,
}

impl NetError {
    pub(crate) fn from_reqwest(error: &reqwest::Error) -> Self {
        if error.is_timeout() {
            Self::TimedOut
        } else {
            Self::Unreachable
        }
    }
}
