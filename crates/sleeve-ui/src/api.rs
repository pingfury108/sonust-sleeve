//! Sonust over the wire.
//!
//! The protocol itself lives in `sleeve-sonust` and is tested there, on
//! `cargo test`, with no phone involved. What this module adds is the one
//! thing a phone needs and a test does not: a request that does not block the
//! screen, and a way to reach the server that the platform allows.
//!
//! There are two ways, chosen by the address the listener typed:
//!
//! * **`http://`** — `sleeve-sonust`'s own HTTP/1.1 client, on a blocking
//!   thread. Android's network security policy refuses plain HTTP on the
//!   platform's stack unless the app's manifest allows cleartext for every
//!   host it will ever talk to; a Sonust on a home network is usually plain
//!   HTTP at an address only the listener knows, so the decision is theirs,
//!   made per server in the settings, not a manifest for all of them.
//! * **`https://`** — nsh's `fetch`, which runs on the platform's network
//!   stack: the system's TLS, its proxy and its certificate store.

use std::rc::Rc;
use std::time::Instant;

use nsh_core::prelude::*;
use sleeve_core::{Album, AlbumDetail, Lyrics, Playlist, PlaylistDetail, SearchResults, Track};
use sleeve_sonust::{
    AlbumList, Client, Kind, Page, Pager, ServerInfo, SonustError, StdHttp, Target, parse,
    stop_or_fail,
};

/// How many times a read that did not come back is asked for before Sleeve
/// tells the screen the server cannot be reached.
///
/// Measured on a real server over a slow link: the first `search3` of a
/// session took 63 s where the next took 12 s, and a request over the
/// platform's own 60 s read timeout comes back as "no answer" even though the
/// server is there. One more ask is the difference between 「无法连接服务器」
/// and the library.
pub const LIBRARY_TRIES: usize = 2;

/// How many times `ping` is asked before the settings page is told the server
/// cannot be reached: the same slow path that outlasts one library read
/// outlasts one ping (measured: 14 s, then 3 s).
pub const PING_TRIES: usize = 2;

/// Whether a request that failed should be asked for again.
///
/// Only a failure that can clear up on its own: no answer, no route, an HTTP
/// status the protocol does not use. A refused credential, a broken protocol
/// answer or a missing field is the server speaking, and asking again is only
/// a longer wait for the same words.
pub fn worth_another_try(error: &SonustError, attempt: usize, tries: usize) -> bool {
    attempt < tries && matches!(error.kind(), Kind::Unreachable | Kind::Http)
}

/// What sits beside the library: the shelves, the playlists and the stars,
/// read once the library itself is on the screens ([`Api::beside_library`]).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct LibrarySide {
    /// The albums most recently added.
    pub newest: Vec<Album>,
    /// The albums the server remembers being played.
    pub recent: Vec<Album>,
    /// The playlists.
    pub playlists: Vec<Playlist>,
    /// The starred tracks.
    pub starred: Vec<Track>,
}

/// How the app reaches its server.
#[derive(Clone)]
enum Wire {
    /// A plain `http://` server: the crate's own client, on a blocking thread.
    Plain(Client<StdHttp>),
    /// An `https://` server: the platform's network stack.
    Platform(Rc<Target>),
}

/// A server to talk to.
#[derive(Clone)]
pub struct Api {
    target: Rc<Target>,
    wire: Wire,
}

impl Api {
    /// An API over `target`.
    pub fn new(target: Rc<Target>) -> Self {
        let plain = target
            .server()
            .get(..7)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("http://"));
        let wire = if plain {
            Wire::Plain(Client::new((*target).clone(), StdHttp))
        } else {
            Wire::Platform(Rc::clone(&target))
        };
        Self { target, wire }
    }

    /// Where a track's audio streams from: the MP3 mirror.
    pub fn stream_url(&self, song_id: &str) -> String {
        self.target.stream_url(song_id)
    }

    /// The key the audio is cached under on the phone: the track and the
    /// format, never the URL (which carries the credentials).
    pub fn cache_key(&self, song_id: &str) -> String {
        self.target.cache_key(song_id)
    }

    /// Where a cover is, scaled to `size`, when the server listed one.
    pub fn cover_url(&self, cover_id: Option<&str>, size: u32) -> Option<String> {
        self.target.cover_url(cover_id, size)
    }

    /// `ping`: whether the credentials work, and what the server is.
    pub async fn ping(&self) -> Result<ServerInfo, SonustError> {
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            return blocking(move || client.ping())
                .await
                .unwrap_or_else(|_| stopped());
        }
        let body = self.get("ping", &[]).await?;
        parse::ping(&body)
    }

    /// One album list.
    pub async fn album_list(
        &self,
        list: AlbumList,
        size: u32,
        offset: u32,
    ) -> Result<Vec<Album>, SonustError> {
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            return blocking(move || client.album_list(list, size, offset))
                .await
                .unwrap_or_else(|_| stopped());
        }
        let size = size.to_string();
        let offset = offset.to_string();
        let body = self
            .get(
                "getAlbumList2",
                &[
                    ("type", list.as_str()),
                    ("size", &size),
                    ("offset", &offset),
                ],
            )
            .await?;
        parse::album_list(&body)
    }

    /// `search3`. An empty `query` lists the whole library: this server treats
    /// it that way, and it is how a client fills its library view.
    pub async fn search(
        &self,
        query: &str,
        songs: u32,
        albums: u32,
        artists: u32,
    ) -> Result<SearchResults, SonustError> {
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            let query = query.to_owned();
            return blocking(move || client.search(&query, songs, albums, artists))
                .await
                .unwrap_or_else(|_| stopped());
        }
        let songs = songs.to_string();
        let albums = albums.to_string();
        let artists = artists.to_string();
        let body = self
            .get(
                "search3",
                &[
                    ("query", query),
                    ("songCount", &songs),
                    ("albumCount", &albums),
                    ("artistCount", &artists),
                ],
            )
            .await?;
        parse::search(&body)
    }

    /// One `search3` page: how many of each kind, and where each list starts.
    pub async fn search_page(&self, query: &str, page: Page) -> Result<SearchResults, SonustError> {
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            let query = query.to_owned();
            return blocking(move || client.search_page(&query, page))
                .await
                .unwrap_or_else(|_| stopped());
        }
        let songs = page.songs.to_string();
        let albums = page.albums.to_string();
        let artists = page.artists.to_string();
        let song_offset = page.song_offset.to_string();
        let album_offset = page.album_offset.to_string();
        let artist_offset = page.artist_offset.to_string();
        let body = self
            .get(
                "search3",
                &[
                    ("query", query),
                    ("songCount", &songs),
                    ("songOffset", &song_offset),
                    ("albumCount", &albums),
                    ("albumOffset", &album_offset),
                    ("artistCount", &artists),
                    ("artistOffset", &artist_offset),
                ],
            )
            .await?;
        parse::search(&body)
    }

    /// `search3` read page by page until the server runs out, so a library
    /// larger than one page comes back whole. The rule for turning the pages
    /// is [`Pager`]; a page that fails after the first ends the walk with the
    /// pages already read rather than emptying the screen.
    pub async fn search_all(&self, query: &str) -> Result<SearchResults, SonustError> {
        let mut pager = Pager::new();
        while let Some(page) = pager.next_page() {
            match self.search_page(query, page).await {
                Ok(answer) => {
                    log::info!(
                        "library: search3 page {} (offsets {}/{}/{}) -> {} songs, {} albums, {} artists",
                        pager.pages(),
                        page.song_offset,
                        page.album_offset,
                        page.artist_offset,
                        answer.songs.len(),
                        answer.albums.len(),
                        answer.artists.len()
                    );
                    pager.take(answer)
                }
                Err(error) => {
                    if let Err(error) = stop_or_fail(&pager, error) {
                        log::warn!(
                            "library: search3 page {} failed ({:?}: {})",
                            pager.pages(),
                            error.kind(),
                            error.detail()
                        );
                        return Err(error);
                    }
                    log::warn!(
                        "library: page {} could not be read; keeping the {} read so far",
                        pager.pages(),
                        pager.pages() - 1
                    );
                    break;
                }
            }
        }
        Ok(pager.into_results())
    }

    /// `getAlbum`: one album and its tracks.
    pub async fn album(&self, album_id: &str) -> Result<AlbumDetail, SonustError> {
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            let album_id = album_id.to_owned();
            return blocking(move || client.album(&album_id))
                .await
                .unwrap_or_else(|_| stopped());
        }
        let body = self.get("getAlbum", &[("id", album_id)]).await?;
        parse::album(&body)
    }

    /// The library proper: every page of `search3` — songs, albums and
    /// artists — walked until the server runs out.
    ///
    /// A server answers `search3` at most 500 at a time, and a library bigger
    /// than that is the whole point of the walk. This is the one part of the
    /// library Sleeve will not put on the screen without: the lists that sit
    /// beside it are [`Self::beside_library`].
    pub async fn library_core(&self) -> Result<SearchResults, SonustError> {
        self.search_all("").await
    }

    /// What sits beside the library: the two album shelves, the playlists and
    /// the starred tracks.
    ///
    /// `recent` is what the server remembers being played — a fresh library
    /// has none, and the home page then simply shows nothing there. All four
    /// are optional: a server that does not speak an endpoint, or one that is
    /// too slow to answer it this time, empties its list rather than keeping
    /// the library off the screen.
    pub async fn beside_library(&self) -> LibrarySide {
        LibrarySide {
            newest: self
                .album_list(AlbumList::Newest, 16, 0)
                .await
                .unwrap_or_default(),
            recent: self
                .album_list(AlbumList::Recent, 8, 0)
                .await
                .unwrap_or_default(),
            playlists: self.playlists().await.unwrap_or_default(),
            starred: self.starred().await.unwrap_or_default(),
        }
    }

    /// `star` / `unstar`: whether a track is one the listener starred.
    pub async fn star(&self, song_id: &str, on: bool) -> Result<(), SonustError> {
        let endpoint = if on { "star" } else { "unstar" };
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            let song_id = song_id.to_owned();
            return blocking(move || {
                if on {
                    client.star(&song_id)
                } else {
                    client.unstar(&song_id)
                }
            })
            .await
            .unwrap_or_else(|_| stopped());
        }
        let body = self.get(endpoint, &[("id", song_id)]).await?;
        parse::ok(&body)
    }

    /// `getStarred2`: the starred tracks.
    pub async fn starred(&self) -> Result<Vec<Track>, SonustError> {
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            return blocking(move || client.starred())
                .await
                .unwrap_or_else(|_| stopped());
        }
        let body = self.get("getStarred2", &[]).await?;
        parse::starred(&body)
    }

    /// `getPlaylists`: the playlists, without their tracks.
    pub async fn playlists(&self) -> Result<Vec<Playlist>, SonustError> {
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            return blocking(move || client.playlists())
                .await
                .unwrap_or_else(|_| stopped());
        }
        let body = self.get("getPlaylists", &[]).await?;
        parse::playlists(&body)
    }

    /// `getPlaylist`: one playlist with its tracks.
    pub async fn playlist(&self, playlist_id: &str) -> Result<PlaylistDetail, SonustError> {
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            let playlist_id = playlist_id.to_owned();
            return blocking(move || client.playlist(&playlist_id))
                .await
                .unwrap_or_else(|_| stopped());
        }
        let body = self.get("getPlaylist", &[("id", playlist_id)]).await?;
        parse::playlist(&body)
    }

    /// `createPlaylist`: a new playlist, with `songs` in it when any are given.
    pub async fn create_playlist(&self, name: &str, songs: &[&str]) -> Result<(), SonustError> {
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            let name = name.to_owned();
            let songs: Vec<String> = songs.iter().map(|id| (*id).to_owned()).collect();
            return blocking(move || {
                let ids: Vec<&str> = songs.iter().map(String::as_str).collect();
                client.create_playlist(&name, &ids)
            })
            .await
            .unwrap_or_else(|_| stopped());
        }
        let ids = songs.join(",");
        let mut params: Vec<(&str, &str)> = vec![("name", name)];
        if !ids.is_empty() {
            params.push(("songId", &ids));
        }
        let body = self.get("createPlaylist", &params).await?;
        parse::ok(&body)
    }

    /// `updatePlaylist`: adds `add`, removes `remove`, renames when given a
    /// name.
    pub async fn update_playlist(
        &self,
        playlist_id: &str,
        add: &[&str],
        remove: &[&str],
        name: Option<&str>,
    ) -> Result<(), SonustError> {
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            let playlist_id = playlist_id.to_owned();
            let add: Vec<String> = add.iter().map(|id| (*id).to_owned()).collect();
            let remove: Vec<String> = remove.iter().map(|id| (*id).to_owned()).collect();
            let name = name.map(str::to_owned);
            return blocking(move || {
                let add: Vec<&str> = add.iter().map(String::as_str).collect();
                let remove: Vec<&str> = remove.iter().map(String::as_str).collect();
                client.update_playlist(&playlist_id, &add, &remove, name.as_deref())
            })
            .await
            .unwrap_or_else(|_| stopped());
        }
        let add = add.join(",");
        let remove = remove.join(",");
        let mut params: Vec<(&str, &str)> = vec![("playlistId", playlist_id)];
        if !add.is_empty() {
            params.push(("songIdToAdd", &add));
        }
        if !remove.is_empty() {
            params.push(("songIndexToRemove", &remove));
        }
        if let Some(name) = name {
            params.push(("name", name));
        }
        let body = self.get("updatePlaylist", &params).await?;
        parse::ok(&body)
    }

    /// `deletePlaylist`: the playlist is gone.
    pub async fn delete_playlist(&self, playlist_id: &str) -> Result<(), SonustError> {
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            let playlist_id = playlist_id.to_owned();
            return blocking(move || client.delete_playlist(&playlist_id))
                .await
                .unwrap_or_else(|_| stopped());
        }
        let body = self.get("deletePlaylist", &[("id", playlist_id)]).await?;
        parse::ok(&body)
    }

    /// `getLyricsBySongId`, with `getLyrics` behind it: the timed sheet when
    /// the server has one, plain words when it has only those, and an empty
    /// sheet when it has neither.
    pub async fn lyrics(
        &self,
        song_id: &str,
        artist: &str,
        title: &str,
    ) -> Result<Lyrics, SonustError> {
        let sheet = self.lyrics_by_song_id(song_id).await?;
        if !sheet.is_empty() {
            return Ok(sheet);
        }
        // A server that has no structured lyrics may still hold plain ones,
        // and a track whose structured list is empty is the case to ask about.
        match self.lyrics_plain(artist, title).await {
            Ok(plain) => Ok(plain),
            Err(_) => Ok(Lyrics::default()),
        }
    }

    /// `getLyricsBySongId`.
    pub async fn lyrics_by_song_id(&self, song_id: &str) -> Result<Lyrics, SonustError> {
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            let song_id = song_id.to_owned();
            return blocking(move || client.lyrics_by_song_id(&song_id))
                .await
                .unwrap_or_else(|_| stopped());
        }
        let body = self.get("getLyricsBySongId", &[("id", song_id)]).await?;
        parse::lyrics_by_song_id(&body)
    }

    /// `getLyrics`: the older plain-text endpoint.
    async fn lyrics_plain(&self, artist: &str, title: &str) -> Result<Lyrics, SonustError> {
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            let artist = artist.to_owned();
            let title = title.to_owned();
            return blocking(move || client.lyrics(&artist, &title))
                .await
                .unwrap_or_else(|_| stopped());
        }
        let body = self
            .get("getLyrics", &[("artist", artist), ("title", title)])
            .await?;
        parse::lyrics(&body)
    }

    /// `scrobble`: one play of a track, at the time it happened.
    pub async fn scrobble(
        &self,
        song_id: &str,
        at_secs: u64,
        submission: bool,
    ) -> Result<(), SonustError> {
        if let Wire::Plain(client) = &self.wire {
            let client = client.clone();
            let song_id = song_id.to_owned();
            return blocking(move || client.scrobble(&song_id, at_secs, submission))
                .await
                .unwrap_or_else(|_| stopped());
        }
        let time = at_secs.to_string();
        let submission = if submission { "true" } else { "false" };
        let body = self
            .get(
                "scrobble",
                &[("id", song_id), ("time", &time), ("submission", submission)],
            )
            .await?;
        parse::ok(&body)
    }

    /// One `https://` request on the platform's stack.
    ///
    /// What went out, how long it took and how much came back are logged with
    /// the endpoint's name and never the URL, which carries the credential
    /// ([`Target::redact`] takes the secret out of anything the platform's own
    /// message might quote). Those lines are what makes a server that answers
    /// `ping` and then cannot hand over a library something to read rather
    /// than guess about.
    async fn get(&self, endpoint: &str, params: &[(&str, &str)]) -> Result<String, SonustError> {
        let Wire::Platform(target) = &self.wire else {
            return Err(SonustError::new(
                Kind::Unsupported,
                "not the platform's wire",
            ));
        };
        let url = target.api_url(endpoint, params);
        let started = Instant::now();
        match fetch(url).await {
            Ok(response) => {
                let status = response.status();
                let body = response.text();
                log::info!(
                    "net: {endpoint} {status} in {} ms, {} bytes",
                    started.elapsed().as_millis(),
                    response.body.len()
                );
                if !(200..300).contains(&status) {
                    return Err(SonustError::new(Kind::Http, format!("HTTP {status}")));
                }
                Ok(body)
            }
            // The platform's network stack failed: no route, no answer, a
            // dropped connection, a torn body. What it said goes to the log
            // without its credential; the app shows the listener one quiet
            // sentence either way.
            Err(message) => {
                log::warn!(
                    "net: {endpoint} failed after {} ms: {}",
                    started.elapsed().as_millis(),
                    target.redact(&message)
                );
                Err(SonustError::new(
                    Kind::Unreachable,
                    "the request did not finish",
                ))
            }
        }
    }
}

/// A blocking request whose thread did not come back: the engine is shutting
/// down, and nothing was heard from the server.
fn stopped<T>() -> Result<T, SonustError> {
    Err(SonustError::new(
        Kind::Unreachable,
        "the request did not finish",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_failure_that_can_clear_up_on_its_own_is_asked_for_again() {
        let no_answer = SonustError::new(Kind::Unreachable, "the request did not finish");
        let bad_status = SonustError::new(Kind::Http, "HTTP 502");
        let refused_key = SonustError::new(Kind::Auth, "bad key");
        let broken = SonustError::new(Kind::Protocol, "response is not JSON");
        assert!(worth_another_try(&no_answer, 1, LIBRARY_TRIES));
        assert!(worth_another_try(
            &broken_status_ok(&bad_status),
            1,
            LIBRARY_TRIES
        ));
        assert!(!worth_another_try(&refused_key, 1, LIBRARY_TRIES));
        assert!(!worth_another_try(&broken, 1, LIBRARY_TRIES));
        // The last try is the last: no third ask.
        assert!(!worth_another_try(&no_answer, LIBRARY_TRIES, LIBRARY_TRIES));
        assert!(!worth_another_try(&no_answer, 1, 1));
    }

    fn broken_status_ok(error: &SonustError) -> SonustError {
        error.clone()
    }
}
