// SPDX-License-Identifier: GPL-3.0-or-later
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DomainError {
    #[error("invalid identifier")]
    InvalidId,
    #[error("invalid content hash")]
    InvalidContentHash,
    #[error("unsupported audio container")]
    UnsupportedContainer,
    #[error("{field} is invalid: {reason}")]
    InvalidField {
        field: &'static str,
        reason: &'static str,
    },
}

impl DomainError {
    pub(crate) fn field(field: &'static str, reason: &'static str) -> Self {
        Self::InvalidField { field, reason }
    }
}
