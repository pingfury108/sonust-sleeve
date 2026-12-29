//! Reading OpenSubsonic JSON into Sleeve's model.
//!
//! Two rules run through all of it:
//!
//! * A response is only successful when the envelope says `"status": "ok"`.
//!   Sonust (like every Subsonic server) answers a refusal with HTTP 200 and
//!   `"status": "failed"`, so the HTTP status alone says nothing.
//! * A list with one element may arrive as that element, not as a list: some
//!   servers build their JSON from XML, where a container with one child has
//!   no way to say so. [`objects`] takes either shape.

use serde_json::{Map, Value};
use sleeve_core::{
    Album, AlbumDetail, AlbumId, Artist, ArtistId, LyricLine, Lyrics, Playlist, PlaylistDetail,
    PlaylistId, SearchResults, Track, TrackId,
};

use crate::error::{Kind, SonustError};

/// What `ping` says about the server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerInfo {
    /// The protocol version the server speaks (`1.16.1`).
    pub version: String,
    /// The server's own name (`sonust`, `navidrome`, …).
    pub kind: String,
    /// The server's build, when it reports one.
    pub server_version: String,
    /// Whether it reports the OpenSubsonic extensions.
    pub open_subsonic: bool,
}

/// Unwraps a response: its `subsonic-response` object, when the server said ok.
pub fn envelope(body: &str) -> Result<Map<String, Value>, SonustError> {
    let parsed: Value = serde_json::from_str(body).map_err(|_| {
        // Not a word of the body: it may echo a credential back in an error
        // page, and an error type never carries one.
        SonustError::new(Kind::Protocol, "response is not JSON")
    })?;
    let response = parsed
        .get("subsonic-response")
        .and_then(Value::as_object)
        .ok_or_else(|| SonustError::new(Kind::Protocol, "no subsonic-response"))?;

    match response.get("status").and_then(Value::as_str) {
        Some("ok") => Ok(response.clone()),
        // A refusal may carry no error object at all, so the code is optional.
        _ => {
            let error = response.get("error");
            let code = error
                .and_then(|e| e.get("code"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let message = error
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("the server refused the request")
                .to_owned();
            Err(SonustError::from_code(code, &message))
        }
    }
}

/// `ping`: who the server is.
pub fn ping(body: &str) -> Result<ServerInfo, SonustError> {
    let response = Value::Object(envelope(body)?);
    Ok(ServerInfo {
        version: text(&response, "version").unwrap_or_default(),
        kind: text(&response, "type").unwrap_or_default(),
        server_version: text(&response, "serverVersion").unwrap_or_default(),
        open_subsonic: matches!(response.get("openSubsonic"), Some(Value::Bool(true))),
    })
}

/// `getAlbumList2`: the albums of one list (`newest`, `recent`,
/// `alphabeticalByName`, …).
pub fn album_list(body: &str) -> Result<Vec<Album>, SonustError> {
    let response = envelope(body)?;
    let list = response
        .get("albumList2")
        .or_else(|| response.get("albumList"));
    Ok(objects(list.and_then(|list| list.get("album")))
        .into_iter()
        .filter_map(|value| album_of(value).ok())
        .collect())
}

/// `search3`: what matched, by kind.
pub fn search(body: &str) -> Result<SearchResults, SonustError> {
    let response = envelope(body)?;
    let result = response
        .get("searchResult3")
        .or_else(|| response.get("searchResult2"))
        .ok_or_else(|| SonustError::new(Kind::Missing, "no search result"))?;
    Ok(SearchResults {
        artists: objects(result.get("artist"))
            .into_iter()
            .filter_map(|value| artist_of(value).ok())
            .collect(),
        albums: objects(result.get("album"))
            .into_iter()
            .filter_map(|value| album_of(value).ok())
            .collect(),
        songs: objects(result.get("song"))
            .into_iter()
            .filter_map(|value| track_of(value).ok())
            .collect(),
    })
}

/// `getAlbum`: one album and its tracks.
pub fn album(body: &str) -> Result<AlbumDetail, SonustError> {
    let response = envelope(body)?;
    let value = response
        .get("album")
        .ok_or_else(|| SonustError::new(Kind::Missing, "no album"))?;
    Ok(AlbumDetail {
        album: album_of(value)?,
        tracks: objects(value.get("song"))
            .into_iter()
            .filter_map(|song| track_of(song).ok())
            .collect(),
    })
}

/// `getSong`: one track.
pub fn song(body: &str) -> Result<Track, SonustError> {
    let response = envelope(body)?;
    let value = response
        .get("song")
        .ok_or_else(|| SonustError::new(Kind::Missing, "no song"))?;
    track_of(value)
}

/// A response that says nothing but ok: `star`, `unstar`, `scrobble`,
/// `deletePlaylist`.
pub fn ok(body: &str) -> Result<(), SonustError> {
    envelope(body).map(|_| ())
}

/// `getStarred2`: the tracks the user starred.
pub fn starred(body: &str) -> Result<Vec<Track>, SonustError> {
    let response = envelope(body)?;
    let list = response.get("starred2").or_else(|| response.get("starred"));
    Ok(objects(list.and_then(|list| list.get("song")))
        .into_iter()
        .filter_map(|value| track_of(value).ok())
        .collect())
}

/// `getPlaylists`: the playlists the user made, without their tracks.
pub fn playlists(body: &str) -> Result<Vec<Playlist>, SonustError> {
    let response = envelope(body)?;
    let list = response.get("playlists");
    Ok(objects(list.and_then(|list| list.get("playlist")))
        .into_iter()
        .filter_map(|value| playlist_of(value).ok())
        .collect())
}

/// `getPlaylist`: one playlist with its tracks, in its own order.
pub fn playlist(body: &str) -> Result<PlaylistDetail, SonustError> {
    let response = envelope(body)?;
    let value = response
        .get("playlist")
        .ok_or_else(|| SonustError::new(Kind::Missing, "no playlist"))?;
    let playlist = playlist_of(value)?;
    Ok(PlaylistDetail {
        playlist,
        tracks: objects(value.get("entry"))
            .into_iter()
            .filter_map(|entry| track_of(entry).ok())
            .collect(),
    })
}

fn playlist_of(value: &Value) -> Result<Playlist, SonustError> {
    let id = text(value, "id").unwrap_or_default();
    if id.is_empty() {
        return Err(SonustError::new(Kind::Missing, "playlist without an id"));
    }
    Ok(Playlist {
        id: PlaylistId::new(id),
        name: text(value, "name").unwrap_or_default(),
        song_count: number(value, "songCount").unwrap_or(0) as u32,
        cover_id: text(value, "coverArt"),
        owner: text(value, "owner").unwrap_or_default(),
    })
}

/// `getLyricsBySongId`: the lyric sheets the server holds for a track.
///
/// The OpenSubsonic shape is `lyricsList.structuredLyrics`: a list of sheets,
/// each with `line` entries of `value` and — when it is timed — `start` in
/// milliseconds. A server may send more than one (a translation, a different
/// language); the first timed sheet is the one to sing along to, and a sheet
/// with no times at all is kept as plain text that never claims to know which
/// line is playing.
pub fn lyrics_by_song_id(body: &str) -> Result<Lyrics, SonustError> {
    let response = envelope(body)?;
    let sheets = objects(
        response
            .get("lyricsList")
            .and_then(|list| list.get("structuredLyrics")),
    );
    let mut plain: Option<Lyrics> = None;
    for sheet in sheets {
        let lines: Vec<LyricLine> = objects(sheet.get("line"))
            .into_iter()
            .map(|line| LyricLine {
                at_ms: number(line, "start")
                    .filter(|start| *start >= 0)
                    .map(|start| start as u64),
                text: text(line, "value").unwrap_or_default(),
            })
            .collect();
        if lines.is_empty() {
            // A sheet may still carry its words as one block of text.
            let block = text(sheet, "value").unwrap_or_default();
            if block.trim().is_empty() {
                continue;
            }
            let sheet = Lyrics {
                lines: block
                    .lines()
                    .map(|line| LyricLine {
                        at_ms: None,
                        text: line.to_owned(),
                    })
                    .collect(),
                display_artist: text(sheet, "displayArtist").unwrap_or_default(),
                display_title: text(sheet, "displayTitle").unwrap_or_default(),
                lang: text(sheet, "lang").unwrap_or_default(),
            };
            if sheet.synced() {
                return Ok(sheet);
            }
            plain.get_or_insert(sheet);
            continue;
        }
        let sheet = Lyrics {
            lines,
            display_artist: text(sheet, "displayArtist").unwrap_or_default(),
            display_title: text(sheet, "displayTitle").unwrap_or_default(),
            lang: text(sheet, "lang").unwrap_or_default(),
        };
        // `synced` is the server's claim; the times are the evidence and the
        // evidence wins.
        if sheet.synced() {
            return Ok(sheet);
        }
        plain.get_or_insert(sheet);
    }
    Ok(plain.unwrap_or_default())
}

/// `getLyrics`: the plain-text lyrics of a song, the older endpoint.
///
/// It has no timings at all, so what it gives is plain text and nothing more.
/// No lyrics at all is an empty answer rather than an error: a server says
/// "none" for a track by answering with no `lyrics` object.
pub fn lyrics(body: &str) -> Result<Lyrics, SonustError> {
    let response = envelope(body)?;
    let Some(value) = response.get("lyrics").filter(|value| !value.is_null()) else {
        return Ok(Lyrics::default());
    };
    let words = text(value, "value").unwrap_or_default();
    Ok(Lyrics {
        lines: words
            .lines()
            .map(|line| LyricLine {
                at_ms: None,
                text: line.to_owned(),
            })
            .collect(),
        display_artist: text(value, "artist").unwrap_or_default(),
        display_title: text(value, "title").unwrap_or_default(),
        lang: String::new(),
    })
}

/// One album object.
fn album_of(value: &Value) -> Result<Album, SonustError> {
    let id = text(value, "id").unwrap_or_default();
    if id.is_empty() {
        return Err(SonustError::new(Kind::Missing, "album without an id"));
    }
    Ok(Album {
        id: AlbumId::new(id),
        title: text(value, "name")
            .or_else(|| text(value, "title"))
            .unwrap_or_default(),
        artist: text(value, "artist")
            .or_else(|| text(value, "displayArtist"))
            .unwrap_or_default(),
        year: number(value, "year").unwrap_or(0) as u16,
        cover_id: text(value, "coverArt"),
        song_count: number(value, "songCount").unwrap_or(0) as u32,
    })
}

/// One track object.
fn track_of(value: &Value) -> Result<Track, SonustError> {
    let id = text(value, "id").unwrap_or_default();
    if id.is_empty() {
        return Err(SonustError::new(Kind::Missing, "song without an id"));
    }
    Ok(Track {
        id: TrackId::new(id),
        title: text(value, "title").unwrap_or_default(),
        artist: text(value, "artist")
            .or_else(|| text(value, "displayArtist"))
            .unwrap_or_default(),
        album: text(value, "album").unwrap_or_default(),
        album_id: AlbumId::new(text(value, "albumId").unwrap_or_default()),
        cover_id: text(value, "coverArt"),
        duration_secs: number(value, "duration").unwrap_or(0) as u32,
        playable: playable(value),
    })
}

/// Whether the server lists a file for this track.
///
/// A server that lists a track it cannot serve says so with a `size` of zero
/// or an empty `suffix`; a server that says neither is assumed to have the
/// file. Guessing the other way would make a minimal server's whole library
/// unplayable, which is the worse mistake.
fn playable(value: &Value) -> bool {
    if number(value, "size").is_some_and(|size| size == 0) {
        return false;
    }
    !matches!(value.get("suffix").and_then(Value::as_str), Some(""))
}

fn artist_of(value: &Value) -> Result<Artist, SonustError> {
    let id = text(value, "id").unwrap_or_default();
    if id.is_empty() {
        return Err(SonustError::new(Kind::Missing, "artist without an id"));
    }
    Ok(Artist {
        id: ArtistId::new(id),
        name: text(value, "name").unwrap_or_default(),
        album_count: number(value, "albumCount").unwrap_or(0) as u32,
    })
}

/// The objects in a `Value` that is a list, one object, or absent.
fn objects(value: Option<&Value>) -> Vec<&Value> {
    match value {
        Some(Value::Array(items)) => items.iter().collect(),
        Some(Value::Object(_)) => vec![value.expect("checked above")],
        _ => Vec::new(),
    }
}

/// A string field, or a number written where a string belongs.
fn text(value: &Value, key: &str) -> Option<String> {
    match value.get(key)? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// A number field, or digits written where a number belongs.
fn number(value: &Value, key: &str) -> Option<i64> {
    match value.get(key)? {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|f| f as i64)),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OK: &str = r#"{"subsonic-response":{"status":"ok","version":"1.16.1","type":"sonust","serverVersion":"0.1.0","openSubsonic":true"#;

    /// An ok envelope around `extra`: the response object and the root closed.
    fn ok(extra: &str) -> String {
        let mut body = String::from(OK);
        body.push(',');
        body.push_str(extra);
        body.push_str("}}");
        body
    }

    #[test]
    fn ping_reads_the_server_s_own_name_and_version() {
        let info = ping(&ok(r#""serverVersion":"0.1.0""#)).unwrap();
        assert_eq!(info.version, "1.16.1");
        assert_eq!(info.kind, "sonust");
        assert!(info.open_subsonic);
    }

    #[test]
    fn a_refusal_that_came_with_http_200_is_an_error() {
        let body = r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":44,"message":"invalid API key"}}}"#;
        let error = ping(body).unwrap_err();
        assert_eq!(error.kind(), Kind::Auth);
        assert_eq!(error.detail(), "invalid API key");
    }

    #[test]
    fn a_refusal_without_an_error_object_is_still_a_refusal() {
        let body = r#"{"subsonic-response":{"status":"failed"}}"#;
        let error = ping(body).unwrap_err();
        assert_eq!(error.kind(), Kind::Refused);
    }

    #[test]
    fn something_that_is_not_json_or_not_an_envelope_is_a_protocol_error() {
        assert_eq!(ping("<html>502</html>").unwrap_err().kind(), Kind::Protocol);
        assert_eq!(ping("{}").unwrap_err().kind(), Kind::Protocol);
        assert_eq!(
            ping(r#"{"subsonic-response":{"status":"weird"}}"#)
                .unwrap_err()
                .kind(),
            Kind::Refused
        );
    }

    #[test]
    fn an_error_never_carries_the_body_it_read() {
        let body = r#"{"subsonic-response":{"status":"failed","error":{"code":40,"message":"wrong username or password"}}}"#;
        let text = ping(body).unwrap_err().to_string();
        assert!(text.contains("wrong username or password"));
        let garbage = "user=admin&apiKey=SUPERSECRET";
        let error = ping(garbage).unwrap_err();
        assert!(!error.to_string().contains("SUPERSECRET"));
        assert!(!error.detail().contains("SUPERSECRET"));
    }

    #[test]
    fn an_album_list_reads_from_both_spellings() {
        let body = ok(
            r#""albumList2":{"album":[{"id":"al-1","name":"封套","artist":"Sleeve","year":2001,"coverArt":"al-1","songCount":9}]}"#,
        );
        let albums = album_list(&body).unwrap();
        assert_eq!(albums.len(), 1);
        assert_eq!(albums[0].id.as_str(), "al-1");
        assert_eq!(albums[0].title, "封套");
        assert_eq!(albums[0].year, 2001);
        assert_eq!(albums[0].cover_id.as_deref(), Some("al-1"));
        assert_eq!(albums[0].song_count, 9);

        let legacy = r#"{"subsonic-response":{"status":"ok","albumList":{"album":{"id":"al-2","name":"One"}}}}"#;
        assert_eq!(album_list(legacy).unwrap()[0].id.as_str(), "al-2");
    }

    #[test]
    fn a_single_result_is_read_from_either_shape() {
        // Servers that build JSON from XML send one element as an object.
        let one = ok(r#""searchResult3":{"song":{"id":"tr-1","title":"Solo","duration":12}}"#);
        assert_eq!(search(&one).unwrap().songs.len(), 1);

        let many = ok(r#""searchResult3":{"song":[{"id":"tr-1"},{"id":"tr-2"}]}"#);
        assert_eq!(search(&many).unwrap().songs.len(), 2);
    }

    #[test]
    fn search_reads_all_three_kinds() {
        let body = ok(concat!(
            r#""searchResult3":{"artist":[{"id":"ar-1","name":"坂本龍一","albumCount":3}],"#,
            r#""album":[{"id":"al-1","name":"async","artist":"坂本龍一"}],"#,
            r#""song":[{"id":"tr-9","title":"andata","artist":"坂本龍一","album":"async","albumId":"al-1","duration":271,"coverArt":"tr-9"}]}"#
        ));
        let results = search(&body).unwrap();
        assert_eq!(results.artists[0].album_count, 3);
        assert_eq!(results.albums[0].artist, "坂本龍一");
        assert_eq!(results.songs[0].duration_secs, 271);
        assert_eq!(results.songs[0].album_id.as_str(), "al-1");
        assert!(results.songs[0].playable);
        assert_eq!(results.len(), 3);
        assert!(!results.is_empty());
    }

    #[test]
    fn an_album_carries_its_tracks_in_order() {
        let body = ok(concat!(
            r#""album":{"id":"al-1","name":"async","artist":"坂本龍一","songCount":2,"coverArt":"al-1","#,
            r#""song":[{"id":"tr-1","title":"andata","duration":271,"suffix":"flac","size":100},"#,
            r#"{"id":"tr-2","title":"disintegration","duration":218,"suffix":"","size":0}]}"#
        ));
        let detail = album(&body).unwrap();
        assert_eq!(detail.album.title, "async");
        assert_eq!(detail.tracks.len(), 2);
        assert!(detail.tracks[0].playable);
        // A row the server cannot serve is marked so the queue steps over it.
        assert!(!detail.tracks[1].playable);
    }

    #[test]
    fn a_track_without_an_id_is_not_a_track() {
        let body = ok(r#""song":{"title":"Nameless"}"#);
        assert_eq!(song(&body).unwrap_err().kind(), Kind::Missing);
        // An album is named by its id too: without one there is nothing the
        // app could open or ask the server for.
        let album_body = ok(r#""album":{"song":[{"title":"Nameless"}]}"#);
        assert_eq!(album(&album_body).unwrap_err().kind(), Kind::Missing);
        // And the nameless track inside a good album is dropped, not shown.
        let body = ok(r#""album":{"id":"al-1","name":"X","song":[{"title":"Nameless"}]}"#);
        assert!(album(&body).unwrap().tracks.is_empty());
    }

    #[test]
    fn numbers_written_as_strings_are_still_numbers() {
        let body = ok(r#""song":{"id":"tr-1","duration":"181","year":"1999"}"#);
        let track = song(&body).unwrap();
        assert_eq!(track.duration_secs, 181);
        let body = ok(r#""album":{"id":"al-1","name":"X","year":"1999"}"#);
        assert_eq!(album(&body).unwrap().album.year, 1999);
    }

    #[test]
    fn a_missing_year_or_artist_is_empty_rather_than_an_error() {
        let body = ok(r#""album":{"id":"al-1","name":"Untitled"}"#);
        let album = album(&body).unwrap().album;
        assert_eq!(album.artist, "");
        assert_eq!(album.year, 0);
        assert_eq!(album.cover_id, None);
        assert_eq!(album.song_count, 0);
    }

    #[test]
    fn the_starred_list_reads_both_spellings_and_drops_nameless_rows() {
        let body = ok(r#""starred2":{"song":[{"id":"tr-1","title":"One"},{"title":"Nameless"}]}"#);
        let stars = super::starred(&body).unwrap();
        assert_eq!(stars.len(), 1);
        assert_eq!(stars[0].id.as_str(), "tr-1");

        // The older spelling of the same list.
        let legacy = ok(r#""starred":{"song":{"id":"tr-2","title":"Two"}}"#);
        assert_eq!(super::starred(&legacy).unwrap()[0].id.as_str(), "tr-2");
        // Nothing starred at all is an empty list, not an error.
        assert!(
            super::starred(&ok(r#""version":"1.16.1""#))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn playlists_and_one_playlist_with_its_entries() {
        let list = ok(concat!(
            r#""playlists":{"playlist":[{"id":"pl-1","name":"夜里的歌","songCount":3,"owner":"admin"},"#,
            r#"{"id":"pl-2","name":"跑起来","songCount":1}]}"#
        ));
        let playlists = playlists(&list).unwrap();
        assert_eq!(playlists.len(), 2);
        assert_eq!(playlists[0].id.as_str(), "pl-1");
        assert_eq!(playlists[0].name, "夜里的歌");
        assert_eq!(playlists[0].song_count, 3);
        assert_eq!(playlists[0].owner, "admin");
        assert_eq!(playlists[1].owner, "", "an owner the server left out");

        let one = ok(concat!(
            r#""playlist":{"id":"pl-1","name":"夜里的歌","songCount":2,"entry":["#,
            r#"{"id":"tr-1","title":"One"},{"id":"tr-4","title":"Four"}]}"#
        ));
        let detail = playlist(&one).unwrap();
        assert_eq!(detail.playlist.name, "夜里的歌");
        assert_eq!(detail.tracks.len(), 2);
        assert_eq!(detail.tracks[1].title, "Four");

        // A playlist without an id is nothing to open.
        assert_eq!(
            playlist(&ok(r#""playlist":{"name":"Nameless"}"#))
                .unwrap_err()
                .kind(),
            Kind::Missing
        );
    }

    #[test]
    fn a_timed_lyric_sheet_is_preferred_over_a_plain_one() {
        let body = ok(concat!(
            r#""lyricsList":{"structuredLyrics":["#,
            r#"{"displayArtist":"Björk","displayTitle":"andata","lang":"eng","synced":false,"#,
            r#""line":[{"value":"plain first"}]},"#,
            r#"{"displayArtist":"Björk","displayTitle":"andata","lang":"eng","synced":true,"#,
            r#""line":[{"start":2000,"value":"first"},{"start":6000,"value":"second"}]}]}"#
        ));
        let sheet = lyrics_by_song_id(&body).unwrap();
        assert!(sheet.synced());
        assert_eq!(sheet.lines.len(), 2);
        assert_eq!(sheet.lines[0].at_ms, Some(2_000));
        assert_eq!(sheet.line_at(6_000), Some(1));
        assert_eq!(sheet.display_artist, "Björk");
        assert_eq!(sheet.lang, "eng");
    }

    #[test]
    fn a_sheet_the_server_called_synced_without_times_is_only_plain_words() {
        // The server's claim is not the evidence: without `start` there is no
        // timeline to highlight.
        let body = ok(concat!(
            r#""lyricsList":{"structuredLyrics":[{"synced":true,"#,
            r#""line":[{"value":"one"},{"value":"two"}]}]}"#
        ));
        let sheet = lyrics_by_song_id(&body).unwrap();
        assert!(!sheet.synced());
        assert_eq!(sheet.line_at(9_000), None);
        assert_eq!(sheet.text(), "one\ntwo");
    }

    #[test]
    fn no_lyrics_is_an_empty_sheet_rather_than_an_error() {
        let empty_list = ok(r#""lyricsList":{"structuredLyrics":[]}"#);
        assert!(lyrics_by_song_id(&empty_list).unwrap().is_empty());
        // The older endpoint says "nothing" by leaving the object out.
        assert!(lyrics(&ok(r#""version":"1.16.1""#)).unwrap().is_empty());

        let plain = ok(r#""lyrics":{"artist":"Björk","title":"andata","value":"一行\n又一行"}"#);
        let sheet = lyrics(&plain).unwrap();
        assert!(!sheet.synced(), "getLyrics has no timing at all");
        assert_eq!(sheet.lines.len(), 2);
        assert_eq!(sheet.display_title, "andata");
    }

    #[test]
    fn a_response_that_only_says_ok_reads_as_ok_and_a_refusal_does_not() {
        // `ok` is this module's test helper above; the parser's own `ok` is
        // `parse::ok`, and it is what a `star` or a `scrobble` is read with.
        assert!(super::ok(&ok(r#""version":"1.16.1""#)).is_ok());
        let refused = r#"{"subsonic-response":{"status":"failed","error":{"code":70,"message":"not found"}}}"#;
        assert_eq!(super::ok(refused).unwrap_err().kind(), Kind::NotFound);
    }
}
