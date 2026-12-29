//! Domain error types: `CodecError`, `ConfigError`, `TurnError`.

use std::fmt;

/// Errors while parsing / serializing STUN/TURN messages.
/// Parsers return these instead of panicking on malformed network input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecError {
    TooShort,
    BadHeader,
    BadMagicCookie,
    BadLength,
    BadAttribute,
    BadFingerprint,
    BadAddress,
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::TooShort => "message too short",
            Self::BadHeader => "invalid STUN header",
            Self::BadMagicCookie => "invalid magic cookie",
            Self::BadLength => "invalid message length",
            Self::BadAttribute => "malformed attribute",
            Self::BadFingerprint => "FINGERPRINT mismatch",
            Self::BadAddress => "malformed address attribute",
        };
        f.write_str(s)
    }
}

impl std::error::Error for CodecError {}

/// Configuration errors (env parsing / validation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    key: &'static str,
    value: String,
    reason: String,
}

impl ConfigError {
    pub fn new(key: &'static str, value: impl Into<String>, reason: impl Into<String>) -> Self {
        ConfigError {
            key,
            value: value.into(),
            reason: reason.into(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ConfigError { key, value, reason } = self;
        write!(f, "invalid config {key}={value:?}: {reason}")
    }
}

impl std::error::Error for ConfigError {}

/// Reasons to refuse a TURN request; `protocol::turn` maps them to error codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnError {
    BadRequest,
    Unauthorized,
    StaleNonce,
    /// A comprehension-required attribute this server does not know.
    UnknownAttribute,
    /// The relay has no address of the requested family.
    UnsupportedAddressFamily,
    /// Peer (or Refresh) of another family than the allocation.
    AddressFamilyMismatch,
    AllocationMismatch,
    ForbiddenPeer,
    QuotaExceeded,
    InsufficientCapacity,
    InternalError,
}

impl fmt::Display for TurnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for TurnError {}
