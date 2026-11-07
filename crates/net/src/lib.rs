// SPDX-License-Identifier: GPL-3.0-or-later
mod client;
mod error;
mod resolve;

pub use client::{ClientConfig, HttpClient, Response, user_agent};
pub use error::NetError;
