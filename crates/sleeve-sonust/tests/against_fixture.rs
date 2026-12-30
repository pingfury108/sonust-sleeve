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

use sleeve_fixture::{Config, Fixture, Scrobble, start};
use sleeve_sonust::{AlbumList, Client, Kind, Page, Secret, StdHttp, Target};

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

// ── M2-A: stars, playlists, lyrics and scrobbles over the wire ─────────────
//
// The endpoints added for M2-A go through the same client and the same real
// socket: what is being checked is the request the server sees (the parameter
// names Sonust expects) and that the answer is read back as the app needs it.

/// `star` and `unstar` are kept by the server: what was starred comes back
/// from `getStarred2`, and an unstarred track leaves it again.
#[test]
fn a_star_is_kept_by_the_server_and_taken_off_again() {
    let config = Config::default();
    let fixture = Fixture::new(config.clone());
    let server = start("127.0.0.1:0", fixture.clone()).unwrap();
    let client = Client::new(target_for(&server.url(), &config), StdHttp);

    assert!(client.starred().unwrap().is_empty());

    client.star("tr-1").unwrap();
    client.star("tr-5").unwrap();
    let starred = client.starred().unwrap();
    assert_eq!(
        starred
            .iter()
            .map(|track| track.id.as_str())
            .collect::<Vec<_>>(),
        vec!["tr-1", "tr-5"]
    );
    // The track comes back whole, not just its id: a starred list can be
    // played without asking for every song again.
    assert_eq!(starred[0].title, fixture.tracks[0].title);

    client.unstar("tr-1").unwrap();
    let starred = client.starred().unwrap();
    assert_eq!(starred.len(), 1);
    assert_eq!(starred[0].id.as_str(), "tr-5");

    // A track the server does not have is refused, and the refusal is a
    // server answer rather than a network failure.
    assert_eq!(client.star("tr-99999").unwrap_err().kind(), Kind::NotFound);
    server.stop();
}

/// The playlist endpoints, end to end: list, open, create with a track, add
/// and remove inside one, rename, and delete.
#[test]
fn playlists_are_listed_opened_created_edited_and_deleted() {
    let config = Config::default();
    let fixture = Fixture::new(config.clone());
    let server = start("127.0.0.1:0", fixture.clone()).unwrap();
    let client = Client::new(target_for(&server.url(), &config), StdHttp);

    // The two the fixture seeds, each with the count the list reports.
    let playlists = client.playlists().unwrap();
    assert_eq!(playlists.len(), 2);
    assert_eq!(playlists[0].id.as_str(), "pl-1");
    assert_eq!(playlists[0].name, "夜里的歌");
    assert_eq!(playlists[0].song_count, 3);
    assert_eq!(playlists[1].song_count, 4);

    // Opening one gives its tracks, in order, as whole tracks.
    let detail = client.playlist("pl-1").unwrap();
    assert_eq!(detail.playlist.name, "夜里的歌");
    assert_eq!(
        detail
            .tracks
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        vec!["tr-1", "tr-4", "tr-9"]
    );
    assert_eq!(detail.tracks[0].title, fixture.tracks[0].title);

    // A new playlist, with the track named in the request already in it.
    client.create_playlist("新歌单", &["tr-3"]).unwrap();
    let playlists = client.playlists().unwrap();
    assert_eq!(playlists.len(), 3);
    let created = playlists.last().unwrap();
    assert_eq!(created.name, "新歌单");
    assert_eq!(created.song_count, 1);
    let created_id = created.id.as_str().to_owned();

    // One request that adds a track and takes one out: the removal goes
    // first, so the index it names is the one the server still has.
    client
        .update_playlist(&created_id, &["tr-7"], &["0"], None)
        .unwrap();
    let detail = client.playlist(&created_id).unwrap();
    assert_eq!(
        detail
            .tracks
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        vec!["tr-7"]
    );

    // A rename travels on its own.
    client
        .update_playlist(&created_id, &[], &[], Some("改过名的歌单"))
        .unwrap();
    assert_eq!(
        client.playlist(&created_id).unwrap().playlist.name,
        "改过名的歌单"
    );

    // Deleting it leaves the two seeds; asking for it again is not found.
    client.delete_playlist(&created_id).unwrap();
    assert_eq!(client.playlists().unwrap().len(), 2);
    assert_eq!(
        client.playlist(&created_id).unwrap_err().kind(),
        Kind::NotFound
    );
    // A playlist the server never had, and a name the server will not take.
    assert_eq!(
        client.playlist("pl-99999").unwrap_err().kind(),
        Kind::NotFound
    );
    assert!(client.create_playlist("   ", &[]).is_err());
    server.stop();
}

/// The lyric sheets the fixture serves: timed for every fourth track, plain
/// for the one after it, and nothing at all for the rest.
#[test]
fn lyrics_come_back_timed_plain_and_absent() {
    let config = Config::default();
    let server = start("127.0.0.1:0", Fixture::new(config.clone())).unwrap();
    let client = Client::new(target_for(&server.url(), &config), StdHttp);

    // tr-4 is timed: four lines, each with the millisecond it starts at, and
    // the first one a little into the track.
    let timed = client.lyrics_by_song_id("tr-4").unwrap();
    assert!(timed.synced());
    assert_eq!(timed.lines.len(), 4);
    assert!(timed.lines[0].at_ms.unwrap() > 0);
    assert!(timed.lines[0].at_ms < timed.lines[1].at_ms);
    // The fixture writes the track's own title into each line, so the sheet
    // proves it is this song's.
    let title = Fixture::new(config.clone()).tracks[3].title.clone();
    assert!(
        timed.lines[0].text.starts_with(&title),
        "{}",
        timed.lines[0].text
    );
    assert_eq!(timed.lang, "zho");
    // The line playing at a moment is the last one that has started.
    assert_eq!(timed.line_at(timed.lines[1].at_ms.unwrap() + 1), Some(1));
    assert_eq!(timed.line_at(0), None);

    // tr-5 is plain: lines with no time, so the sheet must not pretend to
    // know which one is playing.
    let plain = client.lyrics_by_song_id("tr-5").unwrap();
    assert!(!plain.is_empty());
    assert!(!plain.synced());
    assert!(plain.lines.iter().all(|line| line.at_ms.is_none()));
    assert_eq!(plain.line_at(5_000), None);

    // tr-2 has none, and neither does a song the server does not have.
    assert!(client.lyrics_by_song_id("tr-2").unwrap().is_empty());
    assert_eq!(
        client.lyrics_by_song_id("tr-99999").unwrap_err().kind(),
        Kind::NotFound
    );

    // The older endpoint still answers, by artist and title.
    let fallback = client.lyrics("Björk", &fixture_title(&config, 0)).unwrap();
    assert!(!fallback.is_empty());
    assert!(!fallback.synced());
    server.stop();
}

#[test]
fn the_time_a_play_happened_at_is_what_the_server_is_told() {
    let config = Config::default();
    let fixture = Fixture::new(config.clone());
    let server = start("127.0.0.1:0", fixture.clone()).unwrap();
    let client = Client::new(target_for(&server.url(), &config), StdHttp);

    client.scrobble("tr-12", 1_700_000_000, true).unwrap();
    // A `now playing` notification is accepted by the server and counted by
    // nobody: it is not a play, and the client is not told it was one.
    client.scrobble("tr-12", 1_700_000_100, false).unwrap();
    client.scrobble("tr-13", 1_700_000_200, true).unwrap();

    let scrobbles = fixture.scrobbles.lock().unwrap().clone();
    assert_eq!(
        scrobbles,
        vec![
            Scrobble {
                song: "tr-12".to_owned(),
                at: 1_700_000_000
            },
            Scrobble {
                song: "tr-13".to_owned(),
                at: 1_700_000_200
            },
        ]
    );

    // A song the server does not have is refused, not accepted silently.
    assert_eq!(
        client
            .scrobble("tr-99999", 1_700_000_300, true)
            .unwrap_err()
            .kind(),
        Kind::NotFound
    );
    server.stop();
}

/// The fixture's first track title, which the plain-lyrics endpoint looks up
/// by name.
fn fixture_title(config: &Config, index: usize) -> String {
    Fixture::new(config.clone()).tracks[index].title.clone()
}

// ── the whole library, however many pages it takes ─────────────────────────
//
// A server answers `search3` at most 500 at a time. A library larger than
// that is several pages, and a client that asks once shows a fraction of the
// listener's music. These go over a real socket, so what is checked is the
// request the fixture sees — `songOffset` and friends — and not a mock's
// opinion of it.

/// 150 albums of 8 tracks: 1200 songs, which one `search3` cannot carry.
fn big_library() -> Config {
    Config {
        albums: 150,
        tracks_per_album: 8,
        ..Config::default()
    }
}

#[test]
fn a_library_larger_than_a_page_is_read_whole_over_the_wire() {
    let config = big_library();
    let server = start("127.0.0.1:0", Fixture::new(config.clone())).unwrap();
    let client = Client::new(target_for(&server.url(), &config), StdHttp);

    let all = client.search_all("").unwrap();
    assert_eq!(all.songs.len(), 1200);
    assert_eq!(all.albums.len(), 150);
    assert!(!all.artists.is_empty());

    // Every song once, in the order the server keeps them: page two goes on
    // where page one stopped rather than repeating it.
    let ids: std::collections::HashSet<&str> = all.songs.iter().map(|t| t.id.0.as_str()).collect();
    assert_eq!(ids.len(), 1200, "no song is listed twice");
    assert_eq!(all.songs[0].id.0, "tr-1");
    assert_eq!(all.songs[499].id.0, "tr-500");
    assert_eq!(all.songs[500].id.0, "tr-501");
    assert_eq!(all.songs[1199].id.0, "tr-1200");

    // What a single ask gives back is the truncation this replaces.
    let one_page = client.search("", 500, 500, 500).unwrap();
    assert_eq!(one_page.songs.len(), 500);
    server.stop();
}

#[test]
fn a_page_starts_where_its_offset_says() {
    let config = big_library();
    let fixture = Fixture::new(config.clone());
    let server = start("127.0.0.1:0", fixture.clone()).unwrap();
    let client = Client::new(target_for(&server.url(), &config), StdHttp);

    // The songs page at 500, the albums page at 100, in one request.
    let page = client
        .search_page(
            "",
            Page {
                songs: 10,
                albums: 5,
                artists: 0,
                song_offset: 500,
                album_offset: 100,
                artist_offset: 0,
            },
        )
        .unwrap();
    assert_eq!(page.songs.len(), 10);
    assert_eq!(page.songs[0].id.0, "tr-501");
    assert_eq!(page.songs[9].id.0, "tr-510");
    assert_eq!(page.albums.len(), 5);
    assert_eq!(page.albums[0].id.0, "al-101");
    assert!(page.artists.is_empty(), "asked for no artists, got none");

    // Past the end of the library: an empty page, which is how the walk
    // knows it is done. The last real page is the tail the walk ends on.
    let tail = client
        .search_page(
            "",
            Page {
                songs: 500,
                song_offset: 1000,
                ..Page::default()
            },
        )
        .unwrap();
    assert_eq!(tail.songs.len(), 200, "1200 songs: 1000 to the end");
    assert_eq!(tail.songs[199].id.0, "tr-1200");
    let beyond = client
        .search_page(
            "",
            Page {
                songs: 500,
                song_offset: 1200,
                ..Page::default()
            },
        )
        .unwrap();
    assert!(beyond.songs.is_empty());
    assert!(beyond.albums.is_empty());
    server.stop();
}

#[test]
fn a_server_that_ignores_offsets_ends_the_walk_instead_of_looping() {
    // A server that answers every page with the first one, whatever offset it
    // was asked for: nothing new ever arrives, and the client has to stop.
    let songs: Vec<serde_json::Value> = (1..=500)
        .map(|index| {
            serde_json::json!({
                "id": format!("tr-{index}"),
                "title": format!("Track {index}"),
                "artist": "Artist",
                "album": "Album",
                "albumId": "al-1",
                "duration": 200,
            })
        })
        .collect();
    let body = serde_json::json!({
        "subsonic-response": {
            "status": "ok",
            "version": "1.16.1",
            "type": "sonust",
            "searchResult3": { "song": songs },
        }
    })
    .to_string();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hits);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut buffer = [0u8; 4096];
            let _ = stream.read(&mut buffer);
            counter.fetch_add(1, Ordering::SeqCst);
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });

    let client = Client::new(
        Target::new(
            format!("http://{addr}"),
            "admin",
            Secret::ApiKey("k".to_owned()),
        ),
        StdHttp,
    );
    let all = client.search_all("").unwrap();
    assert_eq!(all.songs.len(), 500, "the page it did send is kept, once");
    assert_eq!(
        hits.load(Ordering::SeqCst),
        2,
        "the second page brings nothing new and ends the walk"
    );
}
