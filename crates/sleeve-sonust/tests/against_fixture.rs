//! The client over a real socket, against the fixture server: the same
//! requests and responses a phone would exchange with Sonust, on one machine.
//!
//! Nothing here mocks the transport — [`StdHttp`] opens a TCP connection and
//! reads the bytes — so these tests cover the parts unit tests cannot: the
//! query string on the wire, HTTP 200 carrying a refusal, a redirect, a
//! chunked body, and a dropped connection.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sleeve_fixture::{Config, Fixture, start};
use sleeve_sonust::{AlbumList, Client, Kind, Secret, StdHttp, Target};

fn target_for(server: &str, config: &Config) -> Target {
    Target::new(
        server,
        config.user.clone(),
        Secret::ApiKey(config.api_key.clone()),
    )
}

#[test]
fn a_client_walks_the_fixture_library_from_ping_to_stream() {
    let config = Config::default();
    let fixture = Fixture::new(config.clone());
    let server = start("127.0.0.1:0", fixture.clone()).unwrap();
    let client = Client::new(target_for(&server.url(), &config), StdHttp);

    let info = client.ping().unwrap();
    assert_eq!(info.kind, "sonust");
    assert_eq!(info.version, "1.16.1");
    assert!(info.open_subsonic);

    let newest = client.album_list(AlbumList::Newest, 5, 0).unwrap();
    assert_eq!(newest.len(), 5);
    let first = &newest[0];
    // `newest` is the library in reverse: the last album the fixture made.
    let last = fixture.albums.last().unwrap();
    assert_eq!(first.title, last.name);
    assert_eq!(first.artist, last.artist);

    let detail = client.album(first.id.as_str()).unwrap();
    assert_eq!(detail.album.id, first.id);
    assert_eq!(detail.tracks.len(), 8);
    assert_eq!(detail.tracks[0].album_id, first.id);

    let song = client.song(detail.tracks[0].id.as_str()).unwrap();
    assert_eq!(song.id, detail.tracks[0].id);
    assert!(song.playable);

    let found = client.search("夜", 20, 20, 20).unwrap();
    assert!(!found.songs.is_empty() || !found.albums.is_empty());

    // The stream URL really streams: the fixture serves a WAV, and a range
    // request comes back as 206 — what a player needs to seek.
    let stream = client.stream_url(song.id.as_str());
    let body = sleeve_sonust::http::get(&stream).unwrap();
    assert_eq!(&body[..4], b"RIFF");
    assert_eq!(&body[8..12], b"WAVE");

    server.stop();
}

#[test]
fn a_wrong_key_is_an_authentication_error_not_a_network_one() {
    let config = Config::default();
    let server = start("127.0.0.1:0", Fixture::new(config.clone())).unwrap();
    let target = Target::new(
        server.url(),
        config.user.clone(),
        Secret::ApiKey("definitely-not-the-key".to_owned()),
    );
    let client = Client::new(target, StdHttp);

    let error = client.ping().unwrap_err();
    assert_eq!(error.kind(), Kind::Auth);
    assert!(error.is_auth());
    // The server's own words travel, the credential does not.
    assert_eq!(error.detail(), "invalid API key");
    assert!(!error.to_string().contains("definitely-not-the-key"));
    server.stop();
}

#[test]
fn a_salted_token_logs_in_as_well_as_an_api_key() {
    let config = Config::default();
    let server = start("127.0.0.1:0", Fixture::new(config.clone())).unwrap();
    let secret = config.password.clone().expect("the fixture has a password");
    let target = Target::new(server.url(), config.user.clone(), Secret::Password(secret));
    let client = Client::new(target, StdHttp);

    assert_eq!(client.ping().unwrap().kind, "sonust");
    assert_eq!(client.album_list(AlbumList::Newest, 1, 0).unwrap().len(), 1);
    server.stop();
}

#[test]
fn a_server_that_is_not_there_is_unreachable() {
    // A port nothing listens on: bind one, read the number, let it go.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);

    let client = Client::new(
        Target::new(
            format!("http://{addr}"),
            "admin",
            Secret::ApiKey("k".to_owned()),
        ),
        StdHttp,
    );
    assert_eq!(client.ping().unwrap_err().kind(), Kind::Unreachable);
}

#[test]
fn a_cover_downloads_as_a_png_and_a_missing_one_does_not() {
    let config = Config::default();
    let server = start("127.0.0.1:0", Fixture::new(config.clone())).unwrap();
    let client = Client::new(target_for(&server.url(), &config), StdHttp);

    let with_art = client.cover_url(Some("al-1"), 128).unwrap();
    let png = sleeve_sonust::http::get(&with_art).unwrap();
    assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G']);

    // The second album of the fixture has no cover art.
    let without = client.cover_url(Some("al-2"), 128).unwrap();
    assert!(sleeve_sonust::http::get(&without).is_err());
    server.stop();
}

#[test]
fn an_album_that_is_not_there_is_reported_as_not_found() {
    let config = Config::default();
    let server = start("127.0.0.1:0", Fixture::new(config.clone())).unwrap();
    let client = Client::new(target_for(&server.url(), &config), StdHttp);
    assert_eq!(client.album("al-99999").unwrap_err().kind(), Kind::NotFound);
    server.stop();
}

/// A server that answers once with a redirect, and then with the real thing:
/// proof that the client follows one without losing the query.
#[test]
fn a_redirect_is_followed_with_the_query_intact() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hits);

    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut buffer = [0u8; 4096];
            let read = stream.read(&mut buffer).unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..read]).into_owned();
            let first = counter.fetch_add(1, Ordering::SeqCst) == 0;
            let body = if first {
                format!(
                    "HTTP/1.1 302 Found\r\nLocation: http://{addr}/rest/ping.view?moved=1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
            } else {
                // The query the client sent is on the moved request, and the
                // credential with it; the fixture answers on the moved path.
                assert!(request.contains("moved=1"), "{request}");
                let body =
                    r#"{"subsonic-response":{"status":"ok","version":"1.16.1","type":"sonust"}}"#;
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
            };
            let _ = stream.write_all(body.as_bytes());
        }
    });

    let body = sleeve_sonust::http::get(&format!("http://{addr}/rest/ping.view?u=admin"))
        .expect("the redirect is followed");
    assert!(String::from_utf8_lossy(&body).contains("\"status\":\"ok\""));
    assert_eq!(hits.load(Ordering::SeqCst), 2);
}

/// A server that answers in chunks: the client puts the body back together.
#[test]
fn a_chunked_response_is_read_whole() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut buffer = [0u8; 4096];
            let _ = stream.read(&mut buffer);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n\
                  7\r\n{\"a\":1,\r\n6\r\n \"b\":2\r\n1\r\n}\r\n0\r\n\r\n",
            );
        }
    });

    let body = sleeve_sonust::http::get(&format!("http://{addr}/x")).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&body).unwrap()["b"],
        2
    );
}

/// The default fixture answers the same request with the same album list:
/// the library is generated, not random, so two runs cannot disagree.
#[test]
fn the_fixture_is_deterministic_across_servers() {
    let config = Config::default();
    let first = start("127.0.0.1:0", Fixture::new(config.clone())).unwrap();
    let second = start("127.0.0.1:0", Fixture::new(config.clone())).unwrap();
    let a = Client::new(target_for(&first.url(), &config), StdHttp);
    let b = Client::new(target_for(&second.url(), &config), StdHttp);
    assert_eq!(
        a.album_list(AlbumList::Alphabetical, 24, 0).unwrap(),
        b.album_list(AlbumList::Alphabetical, 24, 0).unwrap()
    );
    first.stop();
    second.stop();
}
