//! A small blocking HTTP/1.1 GET client over `std::net`.
//!
//! Why write one instead of taking a dependency: the app's requests go
//! through the platform's own stack (nsh's `fetch`), which brings TLS, the
//! system's proxy and certificate store to Android. This client exists for
//! the two places that stack does not reach — `cargo test` against a local
//! fixture, and plain-HTTP servers like Sonust itself, which is meant to sit
//! behind a reverse proxy that terminates TLS. Keeping it dependency-free
//! keeps the Android cross-build free of a TLS stack it would never use.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use crate::error::{Kind, SonustError};

/// How long a request may take, end to end, before it is called unreachable.
pub const TIMEOUT: Duration = Duration::from_secs(15);

/// The body of `url`, or why there is none.
pub fn get(url: &str) -> Result<Vec<u8>, SonustError> {
    get_with(url, TIMEOUT)
}

/// [`get`] with an explicit timeout.
pub fn get_with(url: &str, timeout: Duration) -> Result<Vec<u8>, SonustError> {
    let mut url = url.to_owned();
    for _ in 0..MAX_REDIRECTS {
        match request_once(&url, timeout)? {
            Answer::Body(body) => return Ok(body),
            Answer::Redirect(location) => url = location,
        }
    }
    Err(SonustError::new(Kind::Unreachable, "too many redirects"))
}

/// How many redirects a request follows.
const MAX_REDIRECTS: usize = 3;

enum Answer {
    Body(Vec<u8>),
    Redirect(String),
}

/// One request, without following anything.
fn request_once(url: &str, timeout: Duration) -> Result<Answer, SonustError> {
    let parsed = Url::parse(url)?;
    let mut stream = connect(&parsed, timeout)?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: Sleeve/{}\r\nAccept: */*\r\nConnection: close\r\n\r\n",
        parsed.path_and_query,
        parsed.host_header,
        env!("CARGO_PKG_VERSION")
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|error| SonustError::new(Kind::Unreachable, error.to_string()))?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|error| SonustError::new(Kind::Unreachable, error.to_string()))?;

    let (head, body) = split_head(&raw)?;
    let status = status_of(head)?;
    match status {
        200..=299 => Ok(Answer::Body(decode_body(head, body)?)),
        301 | 302 | 303 | 307 | 308 => {
            let location = header(head, "location")
                .ok_or_else(|| SonustError::new(Kind::Http, "a redirect without a location"))?;
            Ok(Answer::Redirect(parsed.join(location)))
        }
        _ => Err(SonustError::new(Kind::Http, format!("HTTP {status}"))),
    }
}

/// Connects to `url`'s host, giving up after `timeout` seconds per address:
/// a server that is off, or a phone on a network that does not route to it,
/// must answer the listener with "cannot reach" rather than sit there.
fn connect(url: &Url, timeout: Duration) -> Result<TcpStream, SonustError> {
    let addrs = (url.host.as_str(), url.port)
        .to_socket_addrs()
        .map_err(|error| SonustError::new(Kind::Unreachable, error.to_string()))?;
    let mut last = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => return Ok(stream),
            Err(error) => last = Some(error),
        }
    }
    Err(SonustError::new(
        Kind::Unreachable,
        last.map(|error| error.to_string())
            .unwrap_or_else(|| "the address resolved to nothing".to_owned()),
    ))
}

/// A URL: enough of one to make a request, which is all this client needs.
#[derive(Debug)]
struct Url {
    host: String,
    port: u16,
    host_header: String,
    path_and_query: String,
}

impl Url {
    fn parse(url: &str) -> Result<Self, SonustError> {
        let Some((scheme, rest)) = url.split_once("://") else {
            return Err(SonustError::new(Kind::Unsupported, "not an absolute URL"));
        };
        if !scheme.eq_ignore_ascii_case("http") {
            return Err(SonustError::new(
                Kind::Unsupported,
                "the built-in transport speaks plain HTTP only",
            ));
        }
        let (authority, path) = match rest.find('/') {
            Some(at) => (&rest[..at], &rest[at..]),
            None => (rest, "/"),
        };
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) => (
                host.to_owned(),
                port.parse()
                    .map_err(|_| SonustError::new(Kind::Unsupported, "the port is not a number"))?,
            ),
            None => (authority.to_owned(), 80),
        };
        if host.is_empty() {
            return Err(SonustError::new(
                Kind::Unsupported,
                "the address has no host",
            ));
        }
        Ok(Self {
            host_header: authority.to_owned(),
            host,
            port,
            path_and_query: path.to_owned(),
        })
    }

    /// `location` resolved against this URL, for the shapes a redirect uses.
    fn join(&self, location: &str) -> String {
        if location.starts_with("http://") || location.starts_with("https://") {
            location.to_owned()
        } else if location.starts_with('/') {
            format!("http://{}{}", self.host_header, location)
        } else {
            let base = self
                .path_and_query
                .rsplit_once('/')
                .map(|(dir, _)| dir)
                .unwrap_or("");
            format!("http://{}{base}/{location}", self.host_header)
        }
    }
}

fn split_head(raw: &[u8]) -> Result<(&str, &[u8]), SonustError> {
    let Some(at) = raw.windows(4).position(|window| window == b"\r\n\r\n") else {
        return Err(SonustError::new(
            Kind::Protocol,
            "the response stopped before its body",
        ));
    };
    let head = std::str::from_utf8(&raw[..at])
        .map_err(|_| SonustError::new(Kind::Protocol, "the response head is not text"))?;
    Ok((head, &raw[at + 4..]))
}

fn status_of(head: &str) -> Result<u16, SonustError> {
    head.lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| SonustError::new(Kind::Protocol, "no status line"))
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

/// The body, de-chunked when the server chunked it.
fn decode_body(head: &str, body: &[u8]) -> Result<Vec<u8>, SonustError> {
    let chunked = header(head, "transfer-encoding")
        .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"));
    if !chunked {
        return Ok(body.to_vec());
    }
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let Some(at) = rest.windows(2).position(|window| window == b"\r\n") else {
            break;
        };
        let size_text = std::str::from_utf8(&rest[..at])
            .map_err(|_| SonustError::new(Kind::Protocol, "a chunk size is not text"))?;
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| SonustError::new(Kind::Protocol, "a chunk size is not a number"))?;
        if size == 0 {
            break;
        }
        let start = at + 2;
        let end = start + size;
        if end > rest.len() {
            return Err(SonustError::new(
                Kind::Protocol,
                "a chunk runs past the body",
            ));
        }
        out.extend_from_slice(&rest[start..end]);
        rest = rest.get(end + 2..).unwrap_or(&[]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_splits_into_the_parts_a_request_needs() {
        let url = Url::parse("http://10.0.0.2:4533/rest/ping.view?u=a").unwrap();
        assert_eq!(url.host, "10.0.0.2");
        assert_eq!(url.port, 4533);
        assert_eq!(url.host_header, "10.0.0.2:4533");
        assert_eq!(url.path_and_query, "/rest/ping.view?u=a");

        let bare = Url::parse("http://example.com").unwrap();
        assert_eq!(bare.port, 80);
        assert_eq!(bare.path_and_query, "/");
    }

    #[test]
    fn only_plain_http_is_this_transport_s_business() {
        assert_eq!(
            Url::parse("https://example.com").unwrap_err().kind(),
            Kind::Unsupported
        );
        assert_eq!(
            Url::parse("example.com").unwrap_err().kind(),
            Kind::Unsupported
        );
        assert_eq!(Url::parse("http://").unwrap_err().kind(), Kind::Unsupported);
    }

    #[test]
    fn a_redirect_resolves_against_the_address_it_came_from() {
        let url = Url::parse("http://h:1/rest/ping.view?u=a").unwrap();
        assert_eq!(url.join("http://other/x"), "http://other/x");
        assert_eq!(url.join("/rest/other.view"), "http://h:1/rest/other.view");
        assert_eq!(url.join("other.view"), "http://h:1/rest/other.view");
    }

    #[test]
    fn a_chunked_body_is_put_back_together() {
        let head = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked";
        let body = b"5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        assert_eq!(decode_body(head, body).unwrap(), b"hello world");
    }

    #[test]
    fn a_body_that_is_not_chunked_is_left_alone() {
        let head = "HTTP/1.1 200 OK\r\nContent-Length: 5";
        assert_eq!(decode_body(head, b"hello").unwrap(), b"hello");
    }

    #[test]
    fn the_status_and_a_header_are_read_from_the_head() {
        let head = "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain";
        assert_eq!(status_of(head).unwrap(), 404);
        assert_eq!(header(head, "content-type"), Some("text/plain"));
        assert_eq!(header(head, "missing"), None);
    }
}
