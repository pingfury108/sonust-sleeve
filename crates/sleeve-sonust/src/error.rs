//! What can go wrong talking to Sonust, kept in one type so a screen can ask
//! a question ("is this an authentication problem?") instead of reading a
//! string.
//!
//! No variant carries a URL, a credential or a header: an error is safe to
//! log, show in a diagnostic and paste into an issue.

use std::fmt;

/// The kind of failure, without the words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The server could not be reached at all: no connection, no answer.
    Unreachable,
    /// The server answered, but not with an OpenSubsonic envelope.
    Protocol,
    /// The server rejected the credentials (codes 40–44).
    Auth,
    /// The thing asked for is gone (code 70).
    NotFound,
    /// Some other refusal the server named (any other code).
    Refused,
    /// An HTTP status the protocol does not use.
    Http,
    /// The response was missing something the protocol requires.
    Missing,
    /// The URL is not one this transport can fetch (an `https` URL on the
    /// plain-HTTP transport, a malformed address).
    Unsupported,
}

/// Why a request to Sonust failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SonustError {
    kind: Kind,
    /// The server's own words, when it sent any. Never a URL or a credential.
    detail: String,
}

impl SonustError {
    /// An error of `kind` with `detail` for the log.
    pub fn new(kind: Kind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }

    /// The kind of failure.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The server's words, or the transport's, for a log line.
    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// Whether the credentials are what stands in the way.
    pub fn is_auth(&self) -> bool {
        self.kind == Kind::Auth
    }

    /// Maps an OpenSubsonic error code (`status: "failed"`) to a kind.
    ///
    /// The codes are the protocol's: 40 wrong credentials, 41 token auth
    /// without a password, 42 plaintext password auth refused, 43
    /// conflicting mechanisms, 44 bad API key, 70 not found, 10 a missing
    /// parameter (the client's fault).
    pub fn from_code(code: i64, message: &str) -> Self {
        let kind = match code {
            40..=44 => Kind::Auth,
            70 => Kind::NotFound,
            _ => Kind::Refused,
        };
        Self::new(kind, message.to_owned())
    }
}

impl fmt::Display for SonustError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.kind {
            Kind::Unreachable => "server unreachable",
            Kind::Protocol => "not an OpenSubsonic response",
            Kind::Auth => "authentication refused",
            Kind::NotFound => "not found",
            Kind::Refused => "server refused the request",
            Kind::Http => "unexpected HTTP status",
            Kind::Missing => "response is missing a field",
            Kind::Unsupported => "unsupported address",
        };
        if self.detail.is_empty() {
            f.write_str(what)
        } else {
            write!(f, "{what}: {}", self.detail)
        }
    }
}

impl std::error::Error for SonustError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_protocols_error_codes_keep_their_meaning() {
        assert_eq!(SonustError::from_code(40, "wrong user").kind(), Kind::Auth);
        assert_eq!(SonustError::from_code(41, "no password").kind(), Kind::Auth);
        assert_eq!(SonustError::from_code(44, "bad key").kind(), Kind::Auth);
        assert_eq!(SonustError::from_code(70, "gone").kind(), Kind::NotFound);
        assert_eq!(SonustError::from_code(0, "boom").kind(), Kind::Refused);
        assert_eq!(
            SonustError::from_code(10, "missing id").kind(),
            Kind::Refused
        );
        assert!(SonustError::from_code(44, "bad key").is_auth());
    }

    #[test]
    fn the_display_names_the_kind_and_the_servers_words() {
        let error = SonustError::from_code(44, "invalid API key");
        assert_eq!(error.to_string(), "authentication refused: invalid API key");
        assert_eq!(
            SonustError::new(Kind::Unreachable, "").to_string(),
            "server unreachable"
        );
    }
}
