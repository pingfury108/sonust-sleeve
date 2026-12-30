//! Where a server is, who we are to it, and how a request's URL is built.
//!
//! Every OpenSubsonic call is a `GET` to `/rest/<endpoint>` with the
//! credentials as query parameters, so this module is the one place a
//! credential ever becomes part of a string — and [`Target`]'s `Debug` hides
//! it, so a URL built here cannot leak through a log line by accident.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::md5;

/// What Sleeve asks the server for when it streams a track.
///
/// Sonust keeps an MP3 mirror beside the original upload, and `format=mp3`
/// asks for it. It matters on a phone: the original is often a lossless file
/// tens of megabytes long (measured on a real server: a 150 MB FLAC where the
/// MP3 mirror is 9 MB), which neither a weak network nor a phone's cache can
/// carry. The bitrate is deliberately **not** pinned with `maxBitRate`: the
/// server we tested ignores it outright and answers with the same file
/// anyway, so asking would be a promise Sleeve does not keep.
///
/// A server without a mirror may still answer with the original — the player
/// reads whatever comes back and does not assume the content type.
pub const STREAM_FORMAT: &str = "mp3";

/// The revision of the cache key scheme below. Part of every key, so a key
/// made by an older Sleeve is never read as this one's.
pub const CACHE_REVISION: &str = "v1";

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

    /// The URL of a track's audio stream: the MP3 mirror
    /// ([`STREAM_FORMAT`]), never a bitrate cap.
    pub fn stream_url(&self, song_id: &str) -> String {
        self.api_url("stream", &[("id", song_id), ("format", STREAM_FORMAT)])
    }

    /// `text` with the credentials taken out, for a log line.
    ///
    /// A transport's own error message may quote the request it failed on,
    /// and a request's query carries the API key (or the token and salt). So:
    /// the secret's own value becomes `***`, and any URL in the text loses its
    /// query, keeping the address only — never the credential.
    pub fn redact(&self, text: &str) -> String {
        let secret = match &self.secret {
            Secret::ApiKey(value) | Secret::Password(value) => value.trim(),
        };
        let mut out = text.to_owned();
        if !secret.is_empty() {
            out = out.replace(secret, "***");
        }
        out.split(' ')
            .map(|word| match word.split_once('?') {
                Some((address, _)) if word.contains("://") => address.to_owned(),
                _ => word.to_owned(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The key a track's audio is cached under on the phone.
    ///
    /// It is made of the cache revision, a scope for *which* library this is
    /// ([`Self::cache_scope`]), the track's id and the format asked for — and
    /// nothing else. In particular it is **not** the stream URL: that URL
    /// carries the listener's API key (or token and salt), and a cache index
    /// full of them would be the credential in a second place, in the clear.
    /// The key is stable for as long as the server, the user, the track and
    /// the format are.
    pub fn cache_key(&self, song_id: &str) -> String {
        format!(
            "sleeve:{CACHE_REVISION}:{}:{song_id}:{STREAM_FORMAT}",
            self.cache_scope()
        )
    }

    /// Which library a cache entry belongs to, as a hash: the server and the
    /// user that made it, and nothing that would be news to someone reading
    /// the cache directory.
    ///
    /// It is here so a phone that has talked to two servers (a fixture on the
    /// desk, a real one at home — both using `tr-1`, `tr-2`, …) does not serve
    /// one server's audio under the other's track ids.
    pub fn cache_scope(&self) -> String {
        format!(
            "{:016x}",
            fnv1a(format!("{}\n{}", self.server, self.user).as_bytes())
        )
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

/// FNV-1a, 64-bit: a hash with no dependencies and no pretence of secrecy —
/// it only has to keep two libraries apart in a cache directory.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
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
    fn a_stream_asks_for_the_mp3_mirror_and_never_caps_the_bitrate() {
        for target in [
            Target::new("http://h:4533", "admin", Secret::ApiKey("k".to_owned())),
            Target::new(
                "https://st.example.com",
                "admin",
                Secret::Password("s3cret".to_owned()),
            ),
        ] {
            let url = target.stream_url("tr-33");
            let params = query_of(&url);
            assert_eq!(param(&params, "format"), Some("mp3"), "{url}");
            // The server we measured ignores a bitrate cap and answers with the
            // same file, so Sleeve does not ask for one.
            assert_eq!(param(&params, "maxBitRate"), None, "{url}");
            assert_eq!(param(&params, "estimateContentLength"), None);
            assert!(url.starts_with(target.server()), "{url}");
            assert!(url.contains("/rest/stream.view?"), "{url}");
        }
        // Both schemes are still spoken: nothing here forces https.
        assert!(
            Target::new(
                "http://10.0.0.2:4533",
                "admin",
                Secret::ApiKey("k".to_owned())
            )
            .stream_url("tr-1")
            .starts_with("http://10.0.0.2:4533/")
        );
        assert!(
            Target::new("https://h", "admin", Secret::ApiKey("k".to_owned()))
                .stream_url("tr-1")
                .starts_with("https://h/")
        );
    }

    #[test]
    fn a_cache_key_names_the_track_and_the_format_and_no_credential() {
        let target = Target::new(
            "https://st.example.com",
            "listener",
            Secret::ApiKey("super-secret-key".to_owned()),
        );
        let key = target.cache_key("tr-33");
        assert_eq!(
            key,
            format!("sleeve:v1:{}:tr-33:mp3", target.cache_scope()),
            "{key}"
        );
        // Stable: the same track on the same library is one cache entry.
        assert_eq!(key, target.cache_key("tr-33"));
        assert_ne!(key, target.cache_key("tr-34"));

        // Nothing that would matter to someone reading the cache directory:
        // no key, no server, no user. The scope is a hash and the rest is the
        // track's id and the format.
        assert!(!key.contains("super-secret-key"), "{key}");
        assert!(!key.contains("st.example.com"), "{key}");
        assert!(!key.contains("listener"), "{key}");
        assert!(!key.contains("://"), "{key}");
        assert!(!key.contains('/'), "{key}");
        assert!(!key.contains('?'), "{key}");

        // Two libraries that both number their tracks tr-1 do not share a
        // cache entry.
        let other_server = Target::new(
            "http://127.0.0.1:4533",
            "listener",
            Secret::ApiKey("super-secret-key".to_owned()),
        );
        assert_ne!(target.cache_key("tr-1"), other_server.cache_key("tr-1"));
        let other_user = Target::new(
            "https://st.example.com",
            "someone-else",
            Secret::ApiKey("super-secret-key".to_owned()),
        );
        assert_ne!(target.cache_key("tr-1"), other_user.cache_key("tr-1"));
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

    #[test]
    fn a_redacted_message_keeps_the_address_and_loses_the_credential() {
        let target = Target::new(
            "https://st.example.com",
            "admin",
            Secret::ApiKey("super-secret-key".to_owned()),
        );
        // A transport quoting the request it failed on: the address may stay,
        // the query may not.
        let url = target.api_url("search3", &[("query", "")]);
        let quoted = format!("failed to fetch {url}: connection reset");
        let line = target.redact(&quoted);
        assert!(!line.contains("super-secret-key"), "{line}");
        assert!(!line.contains("apiKey"), "{line}");
        assert!(!line.contains('?'), "{line}");
        assert!(
            line.contains("https://st.example.com/rest/search3.view"),
            "{line}"
        );
        assert!(line.ends_with("connection reset"), "{line}");

        // A message naming the secret without a URL at all.
        let line = target.redact("bad credential super-secret-key");
        assert_eq!(line, "bad credential ***");

        // An empty secret is not a blank to replace everywhere.
        let none = Target::new(
            "https://st.example.com",
            "admin",
            Secret::ApiKey(String::new()),
        );
        assert_eq!(none.redact("read timed out"), "read timed out");
    }
}
