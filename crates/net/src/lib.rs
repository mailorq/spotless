// SPDX-License-Identifier: GPL-3.0-or-later
mod client;
mod error;
mod limits;
mod resolve;

pub use client::{ClientConfig, HttpClient, Response, user_agent};
pub use error::NetError;
pub use limits::{HostLimits, RetryPolicy};
