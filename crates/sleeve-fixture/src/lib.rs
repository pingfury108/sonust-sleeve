//! A local stand-in for a Sonust server.
//!
//! It speaks enough OpenSubsonic to get Sleeve from "connect" to "sound comes
//! out of the phone": `ping`, `getAlbumList2`, `search3`, `getAlbum`,
//! `getSong`, `getCoverArt` and `stream`. It also repeats the habits a real
//! server has and a naive client trips over:
//!
//! * a refusal is `HTTP 200` with `"status": "failed"` in the body, exactly
//!   as Sonust (and every Subsonic server) does;
//! * authentication is `apiKey`, or `t`/`s` with `t = md5(password + s)`;
//! * one album lists a track the server cannot serve (`size: 0`, empty
//!   `suffix`), which the queue has to step over;
//! * one album has no cover art at all, so the sleeve's letter mark shows;
//! * a single-element list is sent as an object, the XML-derived habit some
//!   servers have.
//!
//! It is test and device-verification tooling: the app never ships it, and it
//! holds no credential but the one it was started with.

pub mod media;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::sync::Mutex;

// The tests read a whole answer off a socket of their own.
#[cfg(test)]
use std::io::Read;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use serde_json::{Value, json};

/// How a fixture server is set up.
#[derive(Debug, Clone)]
pub struct Config {
    /// The user name clients must send.
    pub user: String,
    /// The API key clients may send instead of a password.
    pub api_key: String,
    /// The password for `t`/`s` authentication, when the fixture allows it.
    pub password: Option<String>,
    /// How many albums the library has.
    pub albums: u32,
    /// How many tracks each album has.
    pub tracks_per_album: u32,
    /// How long each track's audio actually is, in seconds.
    pub audio_secs: u32,
    /// A real FLAC file to serve as the lossless fallback, instead of the
    /// generated tone: a stream whose server has no MP3 mirror for the track
    /// is the lossless original, and this is how a device check uses one
    /// encoded somewhere else. Not a repository asset — it is read at start.
    pub lossless_file: Option<std::path::PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            user: "admin".to_owned(),
            api_key: "fixture-api-key".to_owned(),
            password: Some("fixture-password".to_owned()),
            albums: 24,
            tracks_per_album: 8,
            audio_secs: 30,
            lossless_file: None,
        }
    }
}

/// One album of the fixture library.
#[derive(Debug, Clone)]
pub struct FixtureAlbum {
    pub id: u32,
    pub name: String,
    pub artist: String,
    pub year: u16,
    /// No artwork for this album, so the client falls back to the letter mark.
    pub coverless: bool,
}

impl FixtureAlbum {
    /// The album's Sonust identifier.
    pub fn sonust_id(&self) -> String {
        format!("al-{}", self.id)
    }
}

/// One track of the fixture library.
#[derive(Debug, Clone)]
pub struct FixtureTrack {
    pub id: u32,
    pub album: u32,
    pub title: String,
    pub track_no: u32,
    /// The server lists it but cannot serve it (`size: 0`, empty suffix).
    pub broken: bool,
    /// The server has no MP3 mirror for it: `stream?format=mp3` answers with
    /// the lossless original instead, as a real server may.
    pub lossless: bool,
}

impl FixtureTrack {
    /// The track's Sonust identifier.
    pub fn sonust_id(&self) -> String {
        format!("tr-{}", self.id)
    }
}

/// One playlist of the fixture's, as the server keeps it: a name and the
/// tracks in it, in order.
#[derive(Debug, Clone)]
pub struct FixturePlaylist {
    pub id: String,
    pub name: String,
    /// Track ids (`tr-12`), in the playlist's order.
    pub songs: Vec<String>,
    pub owner: String,
}

/// One play the fixture was told about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scrobble {
    /// The track's id.
    pub song: String,
    /// When the client says the play started, in seconds since the Unix epoch.
    pub at: u64,
}

/// The fixture's whole library.
#[derive(Debug, Clone)]
pub struct Fixture {
    pub config: Config,
    pub albums: Vec<FixtureAlbum>,
    pub tracks: Vec<FixtureTrack>,
    /// The tracks starred so far, in the order they were starred.
    pub starred: Arc<Mutex<Vec<String>>>,
    /// The playlists, as `createPlaylist` and friends leave them.
    pub playlists: Arc<Mutex<Vec<FixturePlaylist>>>,
    /// Every play the fixture was told about, in the order it heard them.
    pub scrobbles: Arc<Mutex<Vec<Scrobble>>>,
    /// How many playlists were made since the server started, so ids do not
    /// repeat after one is deleted.
    created: Arc<std::sync::atomic::AtomicU32>,
}

impl Fixture {
    /// The library `config` describes, generated deterministically.
    pub fn new(config: Config) -> Self {
        let mut albums = Vec::new();
        let mut tracks = Vec::new();
        for album in 0..config.albums {
            let artist = ARTISTS[album as usize % ARTISTS.len()];
            let title = format!(
                "{} {}",
                ALBUM_WORDS[album as usize % ALBUM_WORDS.len()],
                ALBUM_PLACES[(album as usize / ALBUM_WORDS.len()) % ALBUM_PLACES.len()]
            );
            albums.push(FixtureAlbum {
                id: album + 1,
                name: title,
                artist: artist.to_owned(),
                year: 1975 + (album as u16 * 7 % 45),
                // The second album has no artwork, on purpose.
                coverless: album == 1,
            });
            for track in 0..config.tracks_per_album {
                tracks.push(FixtureTrack {
                    id: album * config.tracks_per_album + track + 1,
                    album: album + 1,
                    title: format!(
                        "{} {}",
                        TRACK_WORDS[track as usize % TRACK_WORDS.len()],
                        ORDINALS[(album as usize) % ORDINALS.len()]
                    ),
                    track_no: track + 1,
                    // One broken upload in the third album.
                    broken: album == 2 && track == 1,
                    // The sixth album has no MP3 mirror: its stream is the
                    // lossless original, as a server without a mirror answers.
                    lossless: album == 5,
                });
            }
        }
        Self {
            config,
            albums,
            tracks,
            starred: Arc::new(Mutex::new(Vec::new())),
            playlists: Arc::new(Mutex::new(seed_playlists())),
            scrobbles: Arc::new(Mutex::new(Vec::new())),
            created: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        }
    }

    /// Counts a playlist the client made, and says which number it is.
    fn note_playlist_created(&self) -> u32 {
        self.created
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1
    }
}

/// Two playlists to start with, so a fresh fixture has something to open.
///
/// A real server has whatever the listener made; these are made of the
/// generated library's own tracks, so their covers and durations are real.
fn seed_playlists() -> Vec<FixturePlaylist> {
    vec![
        FixturePlaylist {
            id: "pl-1".to_owned(),
            name: "夜里的歌".to_owned(),
            songs: vec!["tr-1".to_owned(), "tr-4".to_owned(), "tr-9".to_owned()],
            owner: "admin".to_owned(),
        },
        FixturePlaylist {
            id: "pl-2".to_owned(),
            name: "跑起来".to_owned(),
            songs: vec![
                "tr-2".to_owned(),
                "tr-5".to_owned(),
                "tr-7".to_owned(),
                "tr-11".to_owned(),
            ],
            owner: "admin".to_owned(),
        },
    ]
}

/// A running fixture server.
pub struct Server {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Server {
    /// The address it listens on.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The base URL a client should use.
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Stops the server and waits for its thread.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // A connection to ourselves wakes the accept loop.
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
    }
}

/// The bytes a fixture server answers a `stream` request with.
///
/// Two of them, because a server may answer two ways: a WAV for a track it
/// serves as the fixture always did, and — for the tracks of the one album
/// that has no MP3 mirror — a FLAC, the lossless original a server falls back
/// to. Both carry the same tone.
#[derive(Debug, Clone)]
pub struct Audio {
    pub wav: Vec<u8>,
    pub flac: Vec<u8>,
}

/// Starts a fixture server on `bind` (`127.0.0.1:0` picks a free port).
pub fn start(bind: &str, fixture: Fixture) -> std::io::Result<Server> {
    let listener = TcpListener::bind(bind)?;
    let addr = listener.local_addr()?;
    let stop = Arc::new(AtomicBool::new(false));
    let fixture = Arc::new(fixture);
    let flac = match &fixture.config.lossless_file {
        // A real FLAC file, read at start: nothing of the sort is kept in the
        // repository, and a check that wants one passes the path.
        Some(path) => std::fs::read(path)?,
        None => media::flac(fixture.config.audio_secs),
    };
    let audio = Arc::new(Audio {
        wav: media::wav(fixture.config.audio_secs),
        flac,
    });
    let flag = Arc::clone(&stop);

    let handle = std::thread::spawn(move || {
        for stream in listener.incoming() {
            if flag.load(Ordering::SeqCst) {
                break;
            }
            let Ok(stream) = stream else { continue };
            let fixture = Arc::clone(&fixture);
            let audio = Arc::clone(&audio);
            std::thread::spawn(move || {
                let _ = serve_connection(stream, &fixture, &audio);
            });
        }
    });

    Ok(Server {
        addr,
        stop,
        handle: Some(handle),
    })
}

/// One response, before it is written to the socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub content_type: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    /// JSON with `code`: the body of a refusal, which always travels as 200.
    pub fn failed(code: i64, message: &str) -> Self {
        Self::json(&json!({
            "subsonic-response": {
                "status": "failed",
                "version": "1.16.1",
                "type": "sonust",
                "serverVersion": env!("CARGO_PKG_VERSION"),
                "openSubsonic": true,
                "error": { "code": code, "message": message }
            }
        }))
    }

    fn json(value: &Value) -> Self {
        Self {
            status: 200,
            content_type: "application/json".to_owned(),
            headers: Vec::new(),
            body: serde_json::to_vec(value).unwrap_or_default(),
        }
    }

    fn ok(payload: Value) -> Self {
        let mut response = json!({
            "status": "ok",
            "version": "1.16.1",
            "type": "sonust",
            "serverVersion": env!("CARGO_PKG_VERSION"),
            "openSubsonic": true,
        });
        let (Some(target), Some(extra)) = (response.as_object_mut(), payload.as_object()) else {
            return Self::failed(0, "the fixture built a bad payload");
        };
        for (key, value) in extra {
            target.insert(key.clone(), value.clone());
        }
        Self::json(&json!({ "subsonic-response": response }))
    }
}

fn serve_connection(
    mut stream: TcpStream,
    fixture: &Fixture,
    audio: &Audio,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    // The head's other fields are read to keep the connection's framing; the
    // `Range` one is the only one that changes the answer, because that is
    // how a player asks to seek.
    let mut range = None;
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("range") {
                range = Some(value.trim().to_owned());
            }
        }
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_owned();
    let target = parts.next().unwrap_or("/").to_owned();
    let (path, mut query) = match target.split_once('?') {
        Some((path, query)) => (path.to_owned(), parse_query(query)),
        None => (target.clone(), HashMap::new()),
    };
    // A test asks for a range with `__range` in the query, having no head to
    // put a `Range` field in; a player on a phone sends the field.
    if let Some(range) = range {
        query.entry("__range".to_owned()).or_insert(range);
    }

    let response = if method != "GET" && method != "HEAD" {
        Response::failed(0, "the fixture answers GET only")
    } else if let Some(id) = path.strip_prefix("/rest/stream") {
        serve_stream(fixture, &query, audio, id)
    } else {
        rest(&path, &query, fixture)
    };

    // One line per request, without the query: the endpoint asked for, how it
    // answered, and no credential (they travel in the query string). `--log`
    // style output for whoever is watching the fixture while a phone talks to
    // it.
    if std::env::var_os("SLEEVE_FIXTURE_LOG").is_some() {
        let range = match query.get("__range") {
            Some(range) => format!(", Range: {range}"),
            None => String::new(),
        };
        println!(
            "{method} {path} -> {}, {} bytes{range}",
            response.status,
            response.body.len()
        );
    }

    write_response(&mut stream, &response, method == "HEAD")
}

fn write_response(
    stream: &mut TcpStream,
    response: &Response,
    head_only: bool,
) -> std::io::Result<()> {
    let reason = match response.status {
        200 => "OK",
        206 => "Partial Content",
        404 => "Not Found",
        416 => "Range Not Satisfiable",
        _ => "Status",
    };
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        response.status,
        reason,
        response.content_type,
        response.body.len()
    );
    for (key, value) in &response.headers {
        head.push_str(&format!("{key}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if !head_only {
        stream.write_all(&response.body)?;
    }
    stream.flush()
}

/// The `stream` endpoint: one audio stream per track, with the range support
/// a player needs to seek.
///
/// The fixture's ordinary tracks are a WAV whatever the client asked for
/// (there is nothing to transcode). The one album without an MP3 mirror
/// answers with the lossless original — a FLAC — even when the request says
/// `format=mp3`, which is how a real server behaves when it has no mirror.
fn serve_stream(
    fixture: &Fixture,
    query: &HashMap<String, String>,
    audio: &Audio,
    rest: &str,
) -> Response {
    if let Some(error) = refuse(fixture, query) {
        return error;
    }
    let Some(id) = query.get("id") else {
        return Response::failed(10, "missing id");
    };
    let Some(track) = fixture.tracks.iter().find(|t| &t.sonust_id() == id) else {
        return Response::failed(70, "media not found");
    };
    if track.broken {
        return Response::failed(70, "media not found");
    }
    let _ = rest;

    let (body, content_type) = if track.lossless {
        (audio.flac.as_slice(), "audio/flac")
    } else {
        (audio.wav.as_slice(), "audio/wav")
    };

    let mut response = Response {
        status: 200,
        content_type: content_type.to_owned(),
        headers: vec![("Accept-Ranges".to_owned(), "bytes".to_owned())],
        body: body.to_vec(),
    };

    // Range: bytes=start-end, bytes=start-, bytes=-suffix
    let range = query.get("__range").map(String::as_str);
    if let Some(range) = range.and_then(|r| r.strip_prefix("bytes=")) {
        let (from, to) = range.split_once('-').unwrap_or((range, ""));
        let total = body.len() as u64;
        let parsed = match (from.trim(), to.trim()) {
            ("", suffix) => suffix
                .parse::<u64>()
                .ok()
                .map(|n| (total.saturating_sub(n), total - 1)),
            (start, "") => start.parse::<u64>().ok().map(|n| (n, total - 1)),
            (start, end) => match (start.parse::<u64>(), end.parse::<u64>()) {
                (Ok(a), Ok(b)) => Some((a, b.min(total - 1))),
                _ => None,
            },
        };
        match parsed {
            Some((start, end)) if start <= end && end < total => {
                response.status = 206;
                response.headers.push((
                    "Content-Range".to_owned(),
                    format!("bytes {start}-{end}/{total}"),
                ));
                response.body = body[start as usize..=end as usize].to_vec();
            }
            _ => {
                return Response {
                    status: 416,
                    content_type: "text/plain".to_owned(),
                    headers: vec![("Content-Range".to_owned(), format!("bytes */{total}"))],
                    body: Vec::new(),
                };
            }
        }
    }
    response
}

/// The JSON endpoints.
fn rest(path: &str, query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let Some(endpoint) = path
        .strip_prefix("/rest/")
        .map(|e| e.trim_end_matches(".view"))
    else {
        return Response::failed(70, "unknown endpoint");
    };
    if let Some(error) = refuse(fixture, query) {
        return error;
    }

    match endpoint {
        "ping" => Response::ok(json!({})),
        "getAlbumList2" => album_list_endpoint(query, fixture),
        "search3" => search_endpoint(query, fixture),
        "getAlbum" => album_endpoint(query, fixture),
        "getSong" => song_endpoint(query, fixture),
        "getCoverArt" => cover_endpoint(query, fixture),
        "getLicense" => Response::ok(json!({ "license": { "valid": true } })),
        // The M2 endpoints: stars, playlists, lyrics and play counts.
        "star" | "unstar" => star_endpoint(endpoint, query, fixture),
        "getStarred2" => starred_endpoint(query, fixture),
        "getPlaylists" => playlists_endpoint(query, fixture),
        "getPlaylist" => playlist_endpoint(query, fixture),
        "createPlaylist" => create_playlist_endpoint(query, fixture),
        "updatePlaylist" => update_playlist_endpoint(query, fixture),
        "deletePlaylist" => delete_playlist_endpoint(query, fixture),
        "getLyricsBySongId" => lyrics_by_song_id_endpoint(query, fixture),
        "getLyrics" => lyrics_endpoint(query, fixture),
        "scrobble" => scrobble_endpoint(query, fixture),
        _ => Response::failed(70, "unknown endpoint"),
    }
}

/// `star` / `unstar`: the fixture keeps the stars it is given, in memory.
fn star_endpoint(endpoint: &str, query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let Some(ids) = query.get("id").or_else(|| query.get("albumId")) else {
        return Response::failed(10, "required parameter is missing");
    };
    for id in ids.split(',').map(str::trim).filter(|id| !id.is_empty()) {
        if !fixture.tracks.iter().any(|track| track.sonust_id() == id) {
            return Response::failed(70, "song not found");
        }
    }
    let star = endpoint == "star";
    let mut starred = fixture.starred.lock().unwrap_or_else(|e| e.into_inner());
    for id in ids.split(',').map(str::trim).filter(|id| !id.is_empty()) {
        starred.retain(|track| track != id);
        if star {
            starred.push(id.to_owned());
        }
    }
    Response::ok(json!({}))
}

/// `getStarred2`: the tracks starred so far, newest last.
fn starred_endpoint(query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let _ = query;
    let ids = fixture
        .starred
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let songs: Vec<Value> = ids
        .iter()
        .filter_map(|id| fixture.tracks.iter().find(|t| &t.sonust_id() == id))
        .map(|track| song_json(track, fixture))
        .collect();
    Response::ok(json!({ "starred2": { "song": songs } }))
}

/// The fixture's playlists are in memory too: a restart is a fresh server.
fn playlists_endpoint(query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let _ = query;
    let playlists = fixture
        .playlists
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let list: Vec<Value> = playlists
        .iter()
        .map(|playlist| playlist_json(playlist, fixture))
        .collect();
    Response::ok(json!({ "playlists": { "playlist": list } }))
}

fn playlist_endpoint(query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let Some(id) = query.get("id") else {
        return Response::failed(10, "missing id");
    };
    let playlists = fixture.playlists.lock().unwrap_or_else(|e| e.into_inner());
    let Some(playlist) = playlists.iter().find(|p| &p.id == id) else {
        return Response::failed(70, "playlist not found");
    };
    let entries: Vec<Value> = playlist
        .songs
        .iter()
        .filter_map(|song| fixture.tracks.iter().find(|t| &t.sonust_id() == song))
        .map(|track| song_json(track, fixture))
        .collect();
    let mut value = playlist_json(playlist, fixture);
    value["entry"] = Value::Array(entries);
    Response::ok(json!({ "playlist": value }))
}

fn create_playlist_endpoint(query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let name = query
        .get("name")
        .map(|name| name.trim().to_owned())
        .unwrap_or_default();
    if name.is_empty() {
        return Response::failed(10, "a playlist needs a name");
    }
    let songs: Vec<String> = query
        .get("songId")
        .map(|ids| {
            ids.split(',')
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if let Some(missing) = songs
        .iter()
        .find(|id| !fixture.tracks.iter().any(|t| &t.sonust_id() == *id))
    {
        let _ = missing;
        return Response::failed(70, "song not found");
    }
    let mut playlists = fixture.playlists.lock().unwrap_or_else(|e| e.into_inner());
    let id = format!("pl-{}", 100 + fixture.note_playlist_created());
    playlists.push(FixturePlaylist {
        id,
        name,
        songs,
        owner: fixture.config.user.clone(),
    });
    Response::ok(json!({}))
}

fn update_playlist_endpoint(query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let Some(id) = query.get("playlistId") else {
        return Response::failed(10, "missing playlistId");
    };
    let mut playlists = fixture.playlists.lock().unwrap_or_else(|e| e.into_inner());
    let Some(playlist) = playlists.iter_mut().find(|p| &p.id == id) else {
        return Response::failed(70, "playlist not found");
    };
    // Removals are indices into the playlist as it is now; they go first so a
    // request that removes one track and adds another is not off by one.
    if let Some(indices) = query.get("songIndexToRemove") {
        let mut positions: Vec<usize> = indices
            .split(',')
            .filter_map(|index| index.trim().parse::<usize>().ok())
            .collect();
        positions.sort_unstable();
        positions.reverse();
        for position in positions {
            if position < playlist.songs.len() {
                playlist.songs.remove(position);
            }
        }
    }
    if let Some(ids) = query.get("songIdToAdd") {
        if let Some(missing) = ids
            .split(',')
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .find(|id| !fixture.tracks.iter().any(|t| &t.sonust_id() == *id))
        {
            let _ = missing;
            return Response::failed(70, "song not found");
        }
        for id in ids.split(',').map(str::trim).filter(|id| !id.is_empty()) {
            playlist.songs.push(id.to_owned());
        }
    }
    if let Some(name) = query
        .get("name")
        .map(|name| name.trim())
        .filter(|n| !n.is_empty())
    {
        playlist.name = name.to_owned();
    }
    Response::ok(json!({}))
}

fn delete_playlist_endpoint(query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let Some(id) = query.get("id") else {
        return Response::failed(10, "missing id");
    };
    let mut playlists = fixture.playlists.lock().unwrap_or_else(|e| e.into_inner());
    let before = playlists.len();
    playlists.retain(|playlist| &playlist.id != id);
    if playlists.len() == before {
        return Response::failed(70, "playlist not found");
    }
    Response::ok(json!({}))
}

fn playlist_json(playlist: &FixturePlaylist, fixture: &Fixture) -> Value {
    let first_cover = playlist
        .songs
        .iter()
        .filter_map(|id| fixture.tracks.iter().find(|t| &t.sonust_id() == id))
        .filter_map(|track| fixture.albums.iter().find(|a| a.id == track.album))
        .find(|album| !album.coverless)
        .map(|album| Value::String(album.sonust_id()));
    let mut value = json!({
        "id": playlist.id,
        "name": playlist.name,
        "songCount": playlist.songs.len(),
        "owner": playlist.owner,
        "public": false,
        "created": "2024-01-01T00:00:00Z",
    });
    if let Some(cover) = first_cover {
        value["coverArt"] = cover;
    }
    value
}

/// `getLyricsBySongId`: structured lyrics, timed for some tracks and plain for
/// others, so a client has to handle both.
///
/// The pattern is by track number, so it is the same on every run: every
/// fourth track is timed, the next one is plain, and the rest have no lyrics
/// at all — a server that has none for a song answers with an empty list.
fn lyrics_by_song_id_endpoint(query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let Some(id) = query.get("id") else {
        return Response::failed(10, "missing id");
    };
    let Some(track) = fixture.tracks.iter().find(|t| &t.sonust_id() == id) else {
        return Response::failed(70, "song not found");
    };
    let album = fixture.albums.iter().find(|a| a.id == track.album);
    let display_title = track.title.clone();
    let display_artist = album.map(|a| a.artist.clone()).unwrap_or_default();
    let secs = fixture.config.audio_secs;

    let sheet = match track.id % 4 {
        0 => {
            // Timed: a line every few seconds, the first one a little in.
            let lines: Vec<Value> = (0..4)
                .map(|index| {
                    json!({
                        "start": (index as u32 * secs / 5 + 2) * 1000,
                        "value": format!("{} · 第{}行", track.title, index + 1),
                    })
                })
                .collect();
            json!({
                "displayArtist": display_artist,
                "displayTitle": display_title,
                "lang": "zho",
                "synced": true,
                "line": lines,
            })
        }
        1 => {
            let lines: Vec<Value> = (0..3)
                .map(|index| json!({ "value": format!("{} · 纯文本第{}行", track.title, index + 1) }))
                .collect();
            json!({
                "displayArtist": display_artist,
                "displayTitle": display_title,
                "lang": "zho",
                "synced": false,
                "line": lines,
            })
        }
        _ => {
            // No lyrics for this song: the list is there and empty.
            return Response::ok(json!({ "lyricsList": { "structuredLyrics": [] } }));
        }
    };
    Response::ok(json!({ "lyricsList": { "structuredLyrics": [sheet] } }))
}

/// `getLyrics`: the older plain-text endpoint, by artist and title.
fn lyrics_endpoint(query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let title = query.get("title").map(|t| t.trim()).unwrap_or_default();
    let Some(track) = fixture
        .tracks
        .iter()
        .find(|t| t.title.eq_ignore_ascii_case(title))
    else {
        // A server with nothing for this song answers ok with no `lyrics` at
        // all, which is how a client learns there is nothing to show.
        return Response::ok(json!({}));
    };
    let album = fixture.albums.iter().find(|a| a.id == track.album);
    Response::ok(json!({
        "lyrics": {
            "artist": album.map(|a| a.artist.clone()).unwrap_or_default(),
            "title": track.title,
            "value": format!("{} · 纯文本\n第二行", track.title),
        }
    }))
}

/// `scrobble`: the fixture counts the plays it is told about and keeps them
/// for whoever asks (the tests, and `SLEEVE_FIXTURE_LOG` on a device check).
fn scrobble_endpoint(query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let Some(id) = query.get("id") else {
        return Response::failed(10, "missing id");
    };
    let time = query
        .get("time")
        .and_then(|time| time.parse::<u64>().ok())
        .unwrap_or(0);
    let submission = query.get("submission").map(String::as_str) != Some("false");
    for song in id.split(',').map(str::trim).filter(|id| !id.is_empty()) {
        if !fixture.tracks.iter().any(|t| t.sonust_id() == song) {
            return Response::failed(70, "song not found");
        }
        if submission {
            fixture
                .scrobbles
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Scrobble {
                    song: song.to_owned(),
                    at: time,
                });
        }
    }
    if std::env::var_os("SLEEVE_FIXTURE_LOG").is_some() {
        // A play is not a credential: the id and the time are what makes the
        // device evidence readable.
        println!("scrobble: {id} at {time} (submission={submission})");
    }
    Response::ok(json!({}))
}

/// The credentials, checked the way Sonust checks them.
fn refuse(fixture: &Fixture, query: &HashMap<String, String>) -> Option<Response> {
    let mechanisms = [
        query.contains_key("apiKey"),
        query.contains_key("t") || query.contains_key("s"),
        query.contains_key("p"),
    ]
    .iter()
    .filter(|present| **present)
    .count();
    if mechanisms > 1 {
        return Some(Response::failed(
            43,
            "multiple conflicting authentication mechanisms provided",
        ));
    }
    if let Some(user) = query.get("u") {
        if user != &fixture.config.user {
            return Some(Response::failed(40, "wrong username or password"));
        }
    }
    if let Some(key) = query.get("apiKey") {
        return (key != &fixture.config.api_key).then(|| Response::failed(44, "invalid API key"));
    }
    if let (Some(token), Some(salt)) = (query.get("t"), query.get("s")) {
        let Some(password) = &fixture.config.password else {
            return Some(Response::failed(
                41,
                "token auth requires a configured password",
            ));
        };
        let expected = md5_hex(&format!("{}{salt}", password));
        return (!expected.eq_ignore_ascii_case(token))
            .then(|| Response::failed(40, "wrong username or password"));
    }
    if query.contains_key("p") {
        return Some(Response::failed(
            42,
            "plaintext password auth is disabled; use apiKey or token auth",
        ));
    }
    Some(Response::failed(
        10,
        "required authentication parameter missing",
    ))
}

fn album_list_endpoint(query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let list_type = query.get("type").map(String::as_str).unwrap_or("random");
    let size = query
        .get("size")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(10)
        .clamp(1, 500);
    let offset = query
        .get("offset")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);

    // The fixture has no play history, so `recent` is empty, as a fresh
    // Sonust's is; `newest` and the alphabetical sorts are all of it.
    let albums: Vec<&FixtureAlbum> = match list_type {
        "recent" => Vec::new(),
        "newest" => fixture.albums.iter().rev().collect(),
        "alphabetical" | "alphabeticalByName" | "alphabeticalByArtist" | _ => {
            fixture.albums.iter().collect()
        }
    };
    let page: Vec<Value> = albums
        .into_iter()
        .skip(offset)
        .take(size)
        .map(|album| album_json(album, fixture.config.tracks_per_album))
        .collect();

    Response::ok(json!({ "albumList2": { "album": page } }))
}

fn search_endpoint(query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let needle = query
        .get("query")
        .map(|q| q.trim().trim_matches('"').to_lowercase())
        .unwrap_or_default();
    let matches = |text: &str| needle.is_empty() || text.to_lowercase().contains(&needle);
    let limit = |key: &str, default: usize| {
        query
            .get(key)
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(default)
            .min(500)
    };
    let offset = |key: &str| {
        query
            .get(key)
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0)
    };
    // Each list is built whole and then cut to the page that was asked for:
    // a page's entries — an artist's `ar-N` in particular — are the same
    // entries wherever in the list they land, so walking the pages adds up.
    let page = |items: Vec<Value>, size: usize, from: usize| -> Vec<Value> {
        items.into_iter().skip(from).take(size).collect()
    };

    let all_artists: Vec<Value> = {
        let mut seen: Vec<&str> = Vec::new();
        for album in &fixture.albums {
            if matches(&album.artist) && !seen.contains(&album.artist.as_str()) {
                seen.push(&album.artist);
            }
        }
        seen.into_iter()
            .enumerate()
            .map(|(index, name)| {
                json!({
                    "id": format!("ar-{}", index + 1),
                    "name": name,
                    "albumCount": fixture.albums.iter().filter(|a| a.artist == name).count(),
                })
            })
            .collect()
    };
    let artists = page(
        all_artists,
        limit("artistCount", 20),
        offset("artistOffset"),
    );
    let albums = page(
        fixture
            .albums
            .iter()
            .filter(|album| matches(&album.name) || matches(&album.artist))
            .map(|album| album_json(album, fixture.config.tracks_per_album))
            .collect(),
        limit("albumCount", 20),
        offset("albumOffset"),
    );
    let songs = page(
        fixture
            .tracks
            .iter()
            .filter(|track| {
                matches(&track.title)
                    || fixture
                        .albums
                        .iter()
                        .any(|a| a.id == track.album && matches(&a.name))
            })
            .map(|track| song_json(track, fixture))
            .collect(),
        limit("songCount", 20),
        offset("songOffset"),
    );

    // A single-element list as an object: the habit a JSON-from-XML server
    // has, and something the client has to read either way.
    let or_one = |items: Vec<Value>| -> Value {
        if items.len() == 1 {
            items.into_iter().next().unwrap_or(Value::Null)
        } else {
            Value::Array(items)
        }
    };
    Response::ok(json!({
        "searchResult3": {
            "artist": or_one(artists),
            "album": or_one(albums),
            "song": or_one(songs),
        }
    }))
}

fn album_endpoint(query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let Some(id) = query.get("id") else {
        return Response::failed(10, "missing or invalid id");
    };
    let Some(album) = fixture
        .albums
        .iter()
        .find(|a| &a.sonust_id() == id || &a.id.to_string() == id)
    else {
        return Response::failed(70, "album not found");
    };
    let songs: Vec<Value> = fixture
        .tracks
        .iter()
        .filter(|t| t.album == album.id)
        .map(|track| song_json(track, fixture))
        .collect();
    let mut album_json = album_json(album, songs.len() as u32);
    album_json["song"] = Value::Array(songs);
    Response::ok(json!({ "album": album_json }))
}

fn song_endpoint(query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let Some(id) = query.get("id") else {
        return Response::failed(10, "missing or invalid id");
    };
    let Some(track) = fixture
        .tracks
        .iter()
        .find(|t| &t.sonust_id() == id || &t.id.to_string() == id)
    else {
        return Response::failed(70, "song not found");
    };
    Response::ok(json!({ "song": song_json(track, fixture) }))
}

fn cover_endpoint(query: &HashMap<String, String>, fixture: &Fixture) -> Response {
    let Some(id) = query.get("id") else {
        return Response::failed(10, "missing id");
    };
    let size = query
        .get("size")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(300)
        .clamp(16, 1024);
    // A cover id of an album without artwork is a 404, as it is on Sonust,
    // so the sleeve falls back to its letter mark.
    let seed = id
        .rsplit('-')
        .next()
        .and_then(|n| n.parse::<u32>().ok())
        .unwrap_or(1);
    if fixture
        .albums
        .iter()
        .any(|album| album.coverless && album.id == seed)
    {
        return Response {
            status: 404,
            content_type: "text/plain".to_owned(),
            headers: Vec::new(),
            body: b"no cover".to_vec(),
        };
    }
    Response {
        status: 200,
        content_type: "image/png".to_owned(),
        headers: Vec::new(),
        body: media::png(size, seed),
    }
}

fn album_json(album: &FixtureAlbum, song_count: u32) -> Value {
    let mut value = json!({
        "id": album.sonust_id(),
        "name": album.name,
        "artist": album.artist,
        "artistId": format!("ar-{}", album.id),
        "songCount": song_count,
        "duration": song_count * 180,
        "year": album.year,
        "created": "2024-01-01T00:00:00Z",
    });
    if !album.coverless {
        value["coverArt"] = json!(album.sonust_id());
    }
    value
}

fn song_json(track: &FixtureTrack, fixture: &Fixture) -> Value {
    let album = fixture.albums.iter().find(|a| a.id == track.album);
    let mut value = json!({
        "id": track.sonust_id(),
        "isDir": false,
        "title": track.title,
        "album": album.map(|a| a.name.clone()).unwrap_or_default(),
        "albumId": format!("al-{}", track.album),
        "artist": album.map(|a| a.artist.clone()).unwrap_or_default(),
        "artistId": format!("ar-{}", track.album),
        "track": track.track_no,
        "year": album.map(|a| a.year).unwrap_or(0),
        "duration": fixture.config.audio_secs,
        "type": "music",
        "mediaType": "music",
        "suffix": match (track.broken, track.lossless) {
            (true, _) => "",
            (false, true) => "flac",
            (false, false) => "wav",
        },
        "contentType": match (track.broken, track.lossless) {
            (true, _) => "",
            (false, true) => "audio/flac",
            (false, false) => "audio/wav",
        },
        "size": if track.broken { 0 } else { 1_000_000 },
        "created": "2024-01-01T00:00:00Z",
    });
    if let Some(album) = album.filter(|a| !a.coverless) {
        value["coverArt"] = json!(album.sonust_id());
    }
    value
}

fn parse_query(query: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        out.insert(percent_decode(key), percent_decode(value));
    }
    out
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// MD5, for the `t`/`s` login the fixture also accepts.
fn md5_hex(text: &str) -> String {
    let mut out = String::new();
    for byte in md5::digest(text.as_bytes()) {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// A minimal MD5, so the fixture has no dependency of its own for the one
/// hash the protocol needs.
mod md5 {
    pub fn digest(input: &[u8]) -> [u8; 16] {
        const SHIFT: [u32; 64] = [
            7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20,
            5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
            6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
        ];
        const K: [u32; 64] = [
            0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
            0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
            0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
            0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
            0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
            0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
            0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
            0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
            0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
            0xeb86d391,
        ];
        let mut state: [u32; 4] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
        let mut message = input.to_vec();
        let bits = (input.len() as u64).wrapping_mul(8);
        message.push(0x80);
        while message.len() % 64 != 56 {
            message.push(0);
        }
        message.extend_from_slice(&bits.to_le_bytes());

        for chunk in message.chunks_exact(64) {
            let mut m = [0u32; 16];
            for (i, word) in m.iter_mut().enumerate() {
                *word = u32::from_le_bytes([
                    chunk[i * 4],
                    chunk[i * 4 + 1],
                    chunk[i * 4 + 2],
                    chunk[i * 4 + 3],
                ]);
            }
            let [mut a, mut b, mut c, mut d] = state;
            for i in 0..64 {
                let (f, g) = match i / 16 {
                    0 => ((b & c) | (!b & d), i),
                    1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                    2 => (b ^ c ^ d, (3 * i + 5) % 16),
                    _ => (c ^ (b | !d), (7 * i) % 16),
                };
                let f = f.wrapping_add(a).wrapping_add(K[i]).wrapping_add(m[g]);
                a = d;
                d = c;
                c = b;
                b = b.wrapping_add(f.rotate_left(SHIFT[i]));
            }
            state[0] = state[0].wrapping_add(a);
            state[1] = state[1].wrapping_add(b);
            state[2] = state[2].wrapping_add(c);
            state[3] = state[3].wrapping_add(d);
        }
        let mut out = [0u8; 16];
        for (i, word) in state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        out
    }
}

const ARTISTS: &[&str] = &[
    "坂本龍一",
    "Nils Frahm",
    "周杰伦",
    "Radiohead",
    "Björk",
    "陈绮贞",
    "Portishead",
    "Bon Iver",
];

const ALBUM_WORDS: &[&str] = &[
    "Slow", "Paper", "Golden", "Quiet", "Northern", "Velvet", "Hollow", "Amber", "Evening",
    "Winter", "旧", "远方", "晨", "夜",
];

const ALBUM_PLACES: &[&str] = &[
    "Harbor",
    "Chapel",
    "Factory",
    "Valley",
    "Garden",
    "Station",
    "Coast",
    "书店",
    "信号塔",
    "长街",
];

const TRACK_WORDS: &[&str] = &[
    "andata",
    "disintegration",
    "Says",
    "Near Light",
    "Svefn-g-englar",
    "Vordhosbn",
    "Sunson",
    "The Rip",
    "窗",
    "夜行",
    "回声",
    "站台",
];

const ORDINALS: &[&str] = &[
    "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// A query the fixture accepts: the right user and API key.
    fn signed(fixture: &Fixture, extra: &[(&str, &str)]) -> HashMap<String, String> {
        let mut query = HashMap::new();
        query.insert("u".to_owned(), fixture.config.user.clone());
        query.insert("apiKey".to_owned(), fixture.config.api_key.clone());
        for (key, value) in extra {
            query.insert((*key).to_owned(), (*value).to_owned());
        }
        query
    }

    fn body_of(response: &Response) -> Value {
        serde_json::from_slice(&response.body).unwrap_or(Value::Null)
    }

    #[test]
    fn the_library_is_generated_once_and_agrees_with_itself() {
        let fixture = Fixture::new(Config::default());
        assert_eq!(fixture.albums.len(), 24);
        assert_eq!(fixture.tracks.len(), 24 * 8);
        assert!(fixture.albums[1].coverless);
        assert_eq!(fixture.tracks.iter().filter(|t| t.broken).count(), 1);
    }

    #[test]
    fn a_refusal_travels_as_http_200_with_a_failed_status() {
        let fixture = Fixture::new(Config::default());
        let mut query = signed(&fixture, &[]);
        query.insert("apiKey".to_owned(), "not-the-key".to_owned());
        let response = rest("/rest/ping.view", &query, &fixture);
        assert_eq!(response.status, 200);
        let body = body_of(&response);
        assert_eq!(body["subsonic-response"]["status"], "failed");
        assert_eq!(body["subsonic-response"]["error"]["code"], 44);
    }

    #[test]
    fn the_right_api_key_pings_ok() {
        let fixture = Fixture::new(Config::default());
        let response = rest("/rest/ping.view", &signed(&fixture, &[]), &fixture);
        let body = body_of(&response);
        assert_eq!(body["subsonic-response"]["status"], "ok");
        assert_eq!(body["subsonic-response"]["type"], "sonust");
    }

    #[test]
    fn a_salted_token_is_checked_against_the_secret() {
        let fixture = Fixture::new(Config::default());
        let salt = "abc123";
        let secret = fixture.config.password.clone().unwrap();
        let good = md5_hex(&format!("{secret}{salt}"));
        let mut query = HashMap::new();
        query.insert("u".to_owned(), "admin".to_owned());
        query.insert("s".to_owned(), salt.to_owned());
        query.insert("t".to_owned(), good);
        assert!(refuse(&fixture, &query).is_none());

        query.insert("t".to_owned(), md5_hex("nope"));
        assert!(refuse(&fixture, &query).is_some());
    }

    #[test]
    fn no_credentials_at_all_is_a_missing_parameter() {
        let fixture = Fixture::new(Config::default());
        let response = rest("/rest/ping.view", &HashMap::new(), &fixture);
        let body = body_of(&response);
        assert_eq!(body["subsonic-response"]["error"]["code"], 10);
    }

    #[test]
    fn a_query_with_a_chinese_word_survives_the_round_trip() {
        let fixture = Fixture::new(Config::default());
        let encoded = parse_query("query=%E5%A4%9C&songCount=5");
        assert_eq!(encoded.get("query").map(String::as_str), Some("夜"));

        let mut query = signed(&fixture, &[]);
        query.insert("query".to_owned(), "夜".to_owned());
        let response = rest("/rest/search3.view", &query, &fixture);
        let body = body_of(&response);
        assert_eq!(body["subsonic-response"]["status"], "ok");
        assert!(!body["subsonic-response"]["searchResult3"]["song"].is_null());
    }

    #[test]
    fn a_single_result_arrives_as_an_object_and_several_as_a_list() {
        let fixture = Fixture::new(Config::default());
        let mut query = signed(&fixture, &[]);
        // "Slow Harbor" names exactly one album in the generated library.
        query.insert("query".to_owned(), "Slow Harbor".to_owned());
        let body = body_of(&rest("/rest/search3.view", &query, &fixture));
        let albums = &body["subsonic-response"]["searchResult3"]["album"];
        assert!(
            albums.is_object(),
            "one result comes as an object: {albums}"
        );

        query.insert("query".to_owned(), String::new());
        query.insert("albumCount".to_owned(), "5".to_owned());
        let body = body_of(&rest("/rest/search3.view", &query, &fixture));
        let albums = &body["subsonic-response"]["searchResult3"]["album"];
        assert_eq!(albums.as_array().map(Vec::len), Some(5));
    }

    #[test]
    fn an_album_list_is_paged_and_ordered_newest_first() {
        let fixture = Fixture::new(Config::default());
        let body = body_of(&rest(
            "/rest/getAlbumList2.view",
            &signed(&fixture, &[("type", "newest"), ("size", "3")]),
            &fixture,
        ));
        let albums = body["subsonic-response"]["albumList2"]["album"]
            .as_array()
            .unwrap();
        assert_eq!(albums.len(), 3);
        assert_eq!(albums[0]["id"], "al-24");
    }

    #[test]
    fn recent_playback_is_empty_on_a_fresh_server() {
        let fixture = Fixture::new(Config::default());
        let body = body_of(&rest(
            "/rest/getAlbumList2.view",
            &signed(&fixture, &[("type", "recent")]),
            &fixture,
        ));
        let albums = body["subsonic-response"]["albumList2"]["album"]
            .as_array()
            .unwrap();
        assert!(albums.is_empty());
    }

    #[test]
    fn the_coverless_album_answers_404_and_the_others_a_png() {
        let fixture = Fixture::new(Config::default());
        let missing = rest(
            "/rest/getCoverArt.view",
            &signed(&fixture, &[("id", "al-2"), ("size", "64")]),
            &fixture,
        );
        assert_eq!(missing.status, 404);

        let found = rest(
            "/rest/getCoverArt.view",
            &signed(&fixture, &[("id", "al-3"), ("size", "64")]),
            &fixture,
        );
        assert_eq!(found.status, 200);
        assert_eq!(found.content_type, "image/png");
        assert_eq!(&found.body[..4], &[0x89, b'P', b'N', b'G']);
    }

    #[test]
    fn an_album_carries_its_tracks() {
        let fixture = Fixture::new(Config::default());
        let body = body_of(&rest(
            "/rest/getAlbum.view",
            &signed(&fixture, &[("id", "al-3")]),
            &fixture,
        ));
        let album = &body["subsonic-response"]["album"];
        assert_eq!(album["name"], fixture.albums[2].name);
        assert_eq!(album["song"].as_array().map(Vec::len), Some(8));
        // The broken upload is listed, and says so.
        let broken = album["song"]
            .as_array()
            .unwrap()
            .iter()
            .find(|song| song["size"] == 0)
            .expect("one track of this album has no file");
        assert_eq!(broken["suffix"], "");
    }

    /// The two streams a fixture server answers with, both of `secs` seconds.
    fn audio(secs: u32) -> Audio {
        Audio {
            wav: media::wav(secs),
            flac: media::flac(secs),
        }
    }

    #[test]
    fn a_range_request_gets_a_206_with_the_bytes_asked_for() {
        let fixture = Fixture::new(Config::default());
        let audio = audio(2);
        let mut query = signed(&fixture, &[("id", "tr-1")]);
        query.insert("__range".to_owned(), "bytes=0-99".to_owned());
        let response = serve_stream(&fixture, &query, &audio, "");
        assert_eq!(response.status, 206);
        assert_eq!(response.body.len(), 100);
        let range = response
            .headers
            .iter()
            .find(|(key, _)| key == "Content-Range")
            .map(|(_, value)| value.clone())
            .unwrap();
        assert_eq!(range, format!("bytes 0-99/{}", audio.wav.len()));
    }

    #[test]
    fn a_server_without_a_mirror_answers_the_same_audio_when_asked_for_mp3() {
        // Sleeve always asks for the MP3 mirror. The fixture is a server with
        // no mirror: it answers with what it has and says what it is, and the
        // client takes the response as it comes rather than trusting the ask.
        let fixture = Fixture::new(Config::default());
        let audio = audio(1);
        let mut query = signed(&fixture, &[("id", "tr-1"), ("format", "mp3")]);
        query.insert("__range".to_owned(), "bytes=0-43".to_owned());
        let response = serve_stream(&fixture, &query, &audio, "");
        assert_eq!(response.status, 206);
        assert_eq!(response.content_type, "audio/wav");
        assert_eq!(&response.body[..4], b"RIFF");
    }

    #[test]
    fn a_range_field_in_the_head_seeks_within_the_track() {
        let fixture = Fixture::new(Config::default());
        let user = fixture.config.user.clone();
        let key = fixture.config.api_key.clone();
        let server = start("127.0.0.1:0", fixture).unwrap();
        let url = format!("/rest/stream.view?id=tr-1&u={user}&apiKey={key}");

        let mut stream = TcpStream::connect(server.addr()).unwrap();
        write!(
            stream,
            "GET {url} HTTP/1.1\r\nHost: fixture\r\nRange: bytes=100-199\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        server.stop();

        // The head ends at the blank line; what follows is the audio itself.
        let split = raw
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("a head and a body");
        let head = String::from_utf8_lossy(&raw[..split]).to_string();
        assert!(head.starts_with("HTTP/1.1 206 Partial Content"), "{head}");
        assert!(head.contains("Content-Range: bytes 100-199/"), "{head}");
        assert_eq!(raw.len() - (split + 4), 100);
    }

    #[test]
    fn a_broken_track_is_not_served_and_a_missing_one_neither() {
        let fixture = Fixture::new(Config::default());
        let broken = fixture.tracks.iter().find(|t| t.broken).unwrap().clone();
        let audio = audio(1);
        let response = serve_stream(
            &fixture,
            &signed(&fixture, &[("id", &broken.sonust_id())]),
            &audio,
            "",
        );
        assert_eq!(body_of(&response)["subsonic-response"]["error"]["code"], 70);

        let missing = serve_stream(
            &fixture,
            &signed(&fixture, &[("id", "tr-99999")]),
            &audio,
            "",
        );
        assert_eq!(body_of(&missing)["subsonic-response"]["error"]["code"], 70);
    }

    #[test]
    fn a_track_without_an_mp3_mirror_answers_with_the_lossless_original() {
        // A server that has no mirror for a track answers the request for one
        // with the file it has: FLAC. Sleeve has to play that too.
        let fixture = Fixture::new(Config::default());
        let lossless = fixture
            .tracks
            .iter()
            .find(|t| t.lossless)
            .expect("one album has no mirror")
            .clone();
        let audio = audio(1);
        let mut query = signed(
            &fixture,
            &[("id", &lossless.sonust_id()), ("format", "mp3")],
        );
        query.insert("__range".to_owned(), "bytes=0-41".to_owned());
        let response = serve_stream(&fixture, &query, &audio, "");
        assert_eq!(response.status, 206);
        assert_eq!(response.content_type, "audio/flac");
        assert_eq!(&response.body[..4], b"fLaC");

        // And a track of another album is still the WAV the fixture serves.
        let mut query = signed(&fixture, &[("id", "tr-1"), ("format", "mp3")]);
        query.insert("__range".to_owned(), "bytes=0-3".to_owned());
        let response = serve_stream(&fixture, &query, &audio, "");
        assert_eq!(response.content_type, "audio/wav");
    }

    #[test]
    fn an_unknown_endpoint_is_a_refusal_not_a_crash() {
        let fixture = Fixture::new(Config::default());
        let response = rest("/rest/nonsense.view", &signed(&fixture, &[]), &fixture);
        assert_eq!(body_of(&response)["subsonic-response"]["error"]["code"], 70);
    }
}
