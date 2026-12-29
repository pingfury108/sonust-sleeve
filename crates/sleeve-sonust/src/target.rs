//! Where a server is, who we are to it, and how a request's URL is built.
//!
//! Every OpenSubsonic call is a `GET` to `/rest/<endpoint>` with the
//! credentials as query parameters, so this module is the one place a
//! credential ever becomes part of a string — and [`Target`]'s `Debug` hides
//! it, so a URL built here cannot leak through a log line by accident.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::md5;

/// How Sleeve proves who it is.
#[derive(Clone, PartialEq, Eq)]
pub enum Secret {
    /// An API key, the recommended way: Sonust keeps only its hash and the
    /// key never travels as anything but itself.
    ApiKey(String),
    /// The account's password, sent as `t = md5(password + s)` with a
    /// fresh salt `s` each time, the way the protocol intends.
    Password(String),
}

impl Secret {
    /// Whether there is anything to send.
    pub fn is_empty(&self) -> bool {
        match self {
            Self::ApiKey(value) | Self::Password(value) => value.trim().is_empty(),
        }
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ApiKey(_) => f.write_str("ApiKey(***)"),
            Self::Password(_) => f.write_str("Password(***)"),
        }
    }
}

/// A Sonust server and the credentials Sleeve reaches it with.
#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    server: String,
    user: String,
    secret: Secret,
}

impl Target {
    /// A target for `server`, with `user` and `secret`.
    ///
    /// The address is normalized the way a listener would type it: a bare
    /// host gets `http://`, a trailing slash and a trailing `/rest` are
    /// dropped, so both `music.example.com`, `http://music.example.com/` and
    /// `http://music.example.com/rest` mean the same server.
    pub fn new(server: impl AsRef<str>, user: impl Into<String>, secret: Secret) -> Self {
        Self {
            server: normalize_server(server.as_ref()),
            user: user.into(),
            secret,
        }
    }

    /// The server's base address, without a trailing slash.
    pub fn server(&self) -> &str {
        &self.server
    }

    /// The user Sleeve signs in as.
    pub fn user(&self) -> &str {
        &self.user
    }

    /// How Sleeve signs in.
    pub fn secret(&self) -> &Secret {
        &self.secret
    }

    /// The URL of `endpoint` (`"ping"`, `"getAlbumList2"`, …) with `params`
    /// and the credentials, asking for JSON.
    pub fn api_url(&self, endpoint: &str, params: &[(&str, &str)]) -> String {
        let mut query = String::new();
        push(&mut query, "u", &self.user);
        match &self.secret {
            Secret::ApiKey(key) => push(&mut query, "apiKey", key),
            Secret::Password(secret) => {
                let salt = salt();
                push(&mut query, "s", &salt);
                push(&mut query, "t", &md5::hex(&format!("{secret}{salt}")));
            }
        }
        for (key, value) in params {
            push(&mut query, key, value);
        }
        push(&mut query, "v", "1.16.1");
        push(&mut query, "c", "Sleeve");
        push(&mut query, "f", "json");
        format!("{}/rest/{endpoint}.view?{query}", self.server)
    }

    /// The URL of a track's audio stream.
    pub fn stream_url(&self, song_id: &str) -> String {
        self.api_url("stream", &[("id", song_id)])
    }

    /// The URL of cover `cover_id`, scaled to `size` pixels, or `None` when
    /// there is no cover to ask for.
    pub fn cover_url(&self, cover_id: Option<&str>, size: u32) -> Option<String> {
        let cover_id = cover_id.filter(|id| !id.is_empty())?;
        let size = size.to_string();
        Some(self.api_url("getCoverArt", &[("id", cover_id), ("size", &size)]))
    }
}

impl fmt::Debug for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Target")
            .field("server", &self.server)
            .field("user", &self.user)
            .field("secret", &self.secret)
            .finish()
    }
}

/// `server` as a base address: a scheme when none was given, no trailing
/// slash, and no trailing `/rest`.
pub fn normalize_server(server: &str) -> String {
    let mut base = server.trim().trim_end_matches('/').to_owned();
    if let Some(rest) = base.strip_suffix("/rest") {
        base = rest.to_owned();
    }
    if base.contains("://") {
        base
    } else {
        format!("http://{base}")
    }
}

/// Percent-encodes `value` as a query parameter (RFC 3986 unreserved kept).
pub fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn push(query: &mut String, key: &str, value: &str) {
    if !query.is_empty() {
        query.push('&');
    }
    query.push_str(&encode(key));
    query.push('=');
    query.push_str(&encode(value));
}

/// A fresh salt for a `t`/`s` login: the clock, in hex, different every time.
fn salt() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut state = nanos ^ (nanos >> 29) ^ 0x9E37_79B9_7F4A_7C15;
    state = state.wrapping_mul(6_364_136_223_846_793_005) ^ (state >> 31);
    format!("{state:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query_of(url: &str) -> Vec<(String, String)> {
        let query = url.split_once('?').expect("a query").1;
        query
            .split('&')
            .map(|pair| {
                let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
                (k.to_owned(), v.to_owned())
            })
            .collect()
    }

    fn param<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a str> {
        params
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn a_bare_host_becomes_an_address() {
        assert_eq!(
            normalize_server("music.example.com"),
            "http://music.example.com"
        );
        assert_eq!(
            normalize_server("  http://10.0.0.2:4533/  "),
            "http://10.0.0.2:4533"
        );
        assert_eq!(
            normalize_server("https://st.example.com/rest/"),
            "https://st.example.com"
        );
        assert_eq!(normalize_server("http://h/rest"), "http://h");
    }

    #[test]
    fn an_api_key_request_carries_the_key_and_asks_for_json() {
        let target = Target::new("http://h:4533", "admin", Secret::ApiKey("k3y".to_owned()));
        let url = target.api_url("ping", &[]);
        assert!(url.starts_with("http://h:4533/rest/ping.view?"), "{url}");
        let params = query_of(&url);
        assert_eq!(param(&params, "u"), Some("admin"));
        assert_eq!(param(&params, "apiKey"), Some("k3y"));
        assert_eq!(param(&params, "f"), Some("json"));
        assert_eq!(param(&params, "v"), Some("1.16.1"));
        assert_eq!(param(&params, "c"), Some("Sleeve"));
        assert_eq!(param(&params, "t"), None, "no token when a key is used");
        assert_eq!(param(&params, "s"), None);
    }

    #[test]
    fn a_token_request_carries_a_salted_token_and_never_the_secret() {
        let target = Target::new("http://h", "admin", Secret::Password("s3cret".to_owned()));
        let url = target.api_url("ping", &[]);
        let params = query_of(&url);
        assert_eq!(param(&params, "apiKey"), None);
        let salt = param(&params, "s").expect("a salt");
        let token = param(&params, "t").expect("a token");
        assert_eq!(token, md5::hex(&format!("s3cret{salt}")));
        assert!(!url.contains("s3cret"), "the secret never travels");
    }

    #[test]
    fn each_login_gets_a_fresh_salt() {
        let target = Target::new("http://h", "admin", Secret::Password("s3cret".to_owned()));
        let first = param(&query_of(&target.api_url("ping", &[])), "s")
            .unwrap()
            .to_owned();
        let second = param(&query_of(&target.api_url("ping", &[])), "s")
            .unwrap()
            .to_owned();
        assert_ne!(first, second);
    }

    #[test]
    fn parameters_are_encoded_so_a_query_survives_the_url() {
        let target = Target::new("http://h", "admin", Secret::ApiKey("k".to_owned()));
        let url = target.api_url("search3", &[("query", "坂本 龍一 & 海")]);
        assert!(
            url.contains("query=%E5%9D%82%E6%9C%AC%20%E9%BE%8D%E4%B8%80%20%26%20%E6%B5%B7"),
            "{url}"
        );
        let params = query_of(&url);
        assert_eq!(
            param(&params, "query"),
            Some("%E5%9D%82%E6%9C%AC%20%E9%BE%8D%E4%B8%80%20%26%20%E6%B5%B7")
        );
    }

    #[test]
    fn stream_and_cover_urls_point_at_the_track_and_the_size() {
        let target = Target::new("http://h", "admin", Secret::ApiKey("k".to_owned()));
        let stream = target.stream_url("tr-7");
        assert!(stream.contains("/rest/stream.view?"), "{stream}");
        assert_eq!(param(&query_of(&stream), "id"), Some("tr-7"));

        let cover = target.cover_url(Some("al-3"), 300).expect("a cover url");
        assert!(cover.contains("/rest/getCoverArt.view?"));
        let params = query_of(&cover);
        assert_eq!(param(&params, "id"), Some("al-3"));
        assert_eq!(param(&params, "size"), Some("300"));
        assert!(target.cover_url(None, 300).is_none());
        assert!(target.cover_url(Some(""), 300).is_none());
    }

    #[test]
    fn the_debug_of_a_target_hides_the_secret() {
        let api = Target::new("http://h", "admin", Secret::ApiKey("k3y".to_owned()));
        let text = format!("{api:?}");
        assert!(!text.contains("k3y"), "{text}");
        assert!(text.contains("ApiKey(***)"), "{text}");

        let pass_target = Target::new("http://h", "admin", Secret::Password("s3cret".to_owned()));
        let text = format!("{pass_target:?}");
        assert!(!text.contains("s3cret"), "{text}");
        assert_eq!(
            format!("{:?}", Secret::Password("x".to_owned())),
            "Password(***)"
        );
    }
}
