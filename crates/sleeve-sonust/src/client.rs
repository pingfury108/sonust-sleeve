//! The client: a [`Target`] plus a way to fetch a URL.
//!
//! The transport is a trait so the same client can run over `cargo test`'s
//! fixture server ([`StdHttp`]) or over anything else that can read a URL.
//! The app's own UI does its fetching with the platform's network stack and
//! calls the free functions of [`crate::parse`] with the same URLs this
//! builds — one implementation of the protocol, two ways to reach it.

use sleeve_core::{Album, AlbumDetail, Lyrics, Playlist, PlaylistDetail, SearchResults, Track};

use crate::error::SonustError;
use crate::http;
use crate::parse::{self, ServerInfo};
use crate::target::Target;

/// Where a request's bytes come from.
pub trait Transport {
    /// The body of a `GET` for `url`.
    fn get(&self, url: &str) -> Result<Vec<u8>, SonustError>;
}

/// The built-in blocking transport over `std::net`: plain HTTP, for tests and
/// for a Sonust on a local network.
#[derive(Debug, Clone, Copy, Default)]
pub struct StdHttp;

impl Transport for StdHttp {
    fn get(&self, url: &str) -> Result<Vec<u8>, SonustError> {
        http::get(url)
    }
}

/// The album lists `getAlbumList2` knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlbumList {
    /// Newest first: the home page's "最近添加".
    Newest,
    /// Most recently played: the home page's "最近播放".
    Recent,
    /// By album name: the library's grid.
    Alphabetical,
    /// By artist, then album.
    ByArtist,
}

impl AlbumList {
    /// The name the protocol uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Newest => "newest",
            Self::Recent => "recent",
            Self::Alphabetical => "alphabeticalByName",
            Self::ByArtist => "alphabeticalByArtist",
        }
    }
}

/// A Sonust server, reached over `T`.
#[derive(Debug, Clone)]
pub struct Client<T: Transport> {
    target: Target,
    transport: T,
}

impl<T: Transport> Client<T> {
    /// A client for `target`.
    pub fn new(target: Target, transport: T) -> Self {
        Self { target, transport }
    }

    /// The server and credentials this client uses.
    pub fn target(&self) -> &Target {
        &self.target
    }

    /// `ping`: whether the credentials work and what the server is.
    pub fn ping(&self) -> Result<ServerInfo, SonustError> {
        self.get_json("ping", &[])
            .and_then(|body| parse::ping(&body))
    }

    /// One album list.
    pub fn album_list(
        &self,
        list: AlbumList,
        size: u32,
        offset: u32,
    ) -> Result<Vec<Album>, SonustError> {
        let size = size.to_string();
        let offset = offset.to_string();
        self.get_json(
            "getAlbumList2",
            &[
                ("type", list.as_str()),
                ("size", &size),
                ("offset", &offset),
            ],
        )
        .and_then(|body| parse::album_list(&body))
    }

    /// `search3`: an empty `query` lists everything the server has, up to the
    /// counts asked for, which is how the library fills its lists.
    pub fn search(
        &self,
        query: &str,
        songs: u32,
        albums: u32,
        artists: u32,
    ) -> Result<SearchResults, SonustError> {
        let songs = songs.to_string();
        let albums = albums.to_string();
        let artists = artists.to_string();
        self.get_json(
            "search3",
            &[
                ("query", query),
                ("songCount", &songs),
                ("albumCount", &albums),
                ("artistCount", &artists),
            ],
        )
        .and_then(|body| parse::search(&body))
    }

    /// One `search3` page: how many of each kind to ask for, and where each
    /// list starts. The offsets are what make a library larger than one page
    /// readable at all.
    pub fn search_page(
        &self,
        query: &str,
        page: crate::paging::Page,
    ) -> Result<SearchResults, SonustError> {
        let songs = page.songs.to_string();
        let albums = page.albums.to_string();
        let artists = page.artists.to_string();
        let song_offset = page.song_offset.to_string();
        let album_offset = page.album_offset.to_string();
        let artist_offset = page.artist_offset.to_string();
        self.get_json(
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
        .and_then(|body| parse::search(&body))
    }

    /// `search3` read page by page until the server runs out: the whole
    /// library, however many pages it takes.
    ///
    /// The rule for when to stop — an empty page, or a page that brought
    /// nothing new because the server does not take an offset — lives in
    /// [`crate::paging`], which the app's own client walks too.
    pub fn search_all(&self, query: &str) -> Result<SearchResults, SonustError> {
        crate::paging::walk(|page| self.search_page(query, page))
    }

    /// `getAlbum`: one album with its tracks.
    pub fn album(&self, album_id: &str) -> Result<AlbumDetail, SonustError> {
        self.get_json("getAlbum", &[("id", album_id)])
            .and_then(|body| parse::album(&body))
    }

    /// `getSong`: one track.
    pub fn song(&self, song_id: &str) -> Result<Track, SonustError> {
        self.get_json("getSong", &[("id", song_id)])
            .and_then(|body| parse::song(&body))
    }

    /// The URL of a track's audio: the MP3 mirror.
    pub fn stream_url(&self, song_id: &str) -> String {
        self.target.stream_url(song_id)
    }

    /// The key a track's audio is cached under on the phone; see
    /// [`Target::cache_key`].
    pub fn cache_key(&self, song_id: &str) -> String {
        self.target.cache_key(song_id)
    }

    /// The URL of a cover, scaled to `size`.
    pub fn cover_url(&self, cover_id: Option<&str>, size: u32) -> Option<String> {
        self.target.cover_url(cover_id, size)
    }

    /// `star`: marks a track as one the listener starred.
    pub fn star(&self, song_id: &str) -> Result<(), SonustError> {
        self.get_json("star", &[("id", song_id)])
            .and_then(|body| parse::ok(&body))
    }

    /// `unstar`: takes the star off a track.
    pub fn unstar(&self, song_id: &str) -> Result<(), SonustError> {
        self.get_json("unstar", &[("id", song_id)])
            .and_then(|body| parse::ok(&body))
    }

    /// `getStarred2`: the tracks the listener starred, as the server keeps
    /// them.
    pub fn starred(&self) -> Result<Vec<Track>, SonustError> {
        self.get_json("getStarred2", &[])
            .and_then(|body| parse::starred(&body))
    }

    /// `getPlaylists`: the playlists, without their tracks.
    pub fn playlists(&self) -> Result<Vec<Playlist>, SonustError> {
        self.get_json("getPlaylists", &[])
            .and_then(|body| parse::playlists(&body))
    }

    /// `getPlaylist`: one playlist with its tracks.
    pub fn playlist(&self, playlist_id: &str) -> Result<PlaylistDetail, SonustError> {
        self.get_json("getPlaylist", &[("id", playlist_id)])
            .and_then(|body| parse::playlist(&body))
    }

    /// `createPlaylist`: a new playlist, with `songs` in it when any are
    /// given.
    pub fn create_playlist(&self, name: &str, songs: &[&str]) -> Result<(), SonustError> {
        let ids = songs.join(",");
        let mut params: Vec<(&str, &str)> = vec![("name", name)];
        if !ids.is_empty() {
            params.push(("songId", &ids));
        }
        self.get_json("createPlaylist", &params)
            .and_then(|body| parse::ok(&body))
    }

    /// `updatePlaylist`: adds `add`, removes `remove`, and renames when a name
    /// is given. Everything it is asked to do, it does in one request.
    pub fn update_playlist(
        &self,
        playlist_id: &str,
        add: &[&str],
        remove: &[&str],
        name: Option<&str>,
    ) -> Result<(), SonustError> {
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
        self.get_json("updatePlaylist", &params)
            .and_then(|body| parse::ok(&body))
    }

    /// `deletePlaylist`: the playlist is gone.
    pub fn delete_playlist(&self, playlist_id: &str) -> Result<(), SonustError> {
        self.get_json("deletePlaylist", &[("id", playlist_id)])
            .and_then(|body| parse::ok(&body))
    }

    /// `getLyricsBySongId`: the timed or plain lyric sheets of a track.
    pub fn lyrics_by_song_id(&self, song_id: &str) -> Result<Lyrics, SonustError> {
        self.get_json("getLyricsBySongId", &[("id", song_id)])
            .and_then(|body| parse::lyrics_by_song_id(&body))
    }

    /// `getLyrics`: the plain-text lyrics of a song, by artist and title.
    pub fn lyrics(&self, artist: &str, title: &str) -> Result<Lyrics, SonustError> {
        self.get_json("getLyrics", &[("artist", artist), ("title", title)])
            .and_then(|body| parse::lyrics(&body))
    }

    /// `scrobble`: one play of a track, at the time it happened.
    ///
    /// `time_secs` is seconds since the Unix epoch: the protocol asks for the
    /// moment the play started, not the moment the client reports it, which is
    /// what makes a play reported a day late still land in the right place.
    pub fn scrobble(
        &self,
        song_id: &str,
        time_secs: u64,
        submission: bool,
    ) -> Result<(), SonustError> {
        let time = time_secs.to_string();
        let submission = if submission { "true" } else { "false" };
        self.get_json(
            "scrobble",
            &[("id", song_id), ("time", &time), ("submission", submission)],
        )
        .and_then(|body| parse::ok(&body))
    }

    fn get_json(&self, endpoint: &str, params: &[(&str, &str)]) -> Result<String, SonustError> {
        let url = self.target.api_url(endpoint, params);
        let body = self.transport.get(&url)?;
        Ok(String::from_utf8_lossy(&body).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Kind;
    use crate::target::Secret;

    /// A transport that answers every URL with the same body, for the tests
    /// that are about the protocol and not about the network.
    struct Fixed(String);

    impl Transport for Fixed {
        fn get(&self, _url: &str) -> Result<Vec<u8>, SonustError> {
            Ok(self.0.clone().into_bytes())
        }
    }

    /// A transport that fails: the server is not there.
    struct Down;

    impl Transport for Down {
        fn get(&self, _url: &str) -> Result<Vec<u8>, SonustError> {
            Err(SonustError::new(Kind::Unreachable, "connection refused"))
        }
    }

    fn target() -> Target {
        Target::new("http://h", "admin", Secret::ApiKey("k".to_owned()))
    }

    #[test]
    fn a_ping_reads_the_server_and_a_refusal_keeps_its_kind() {
        let ok = Client::new(
            target(),
            Fixed(
                r#"{"subsonic-response":{"status":"ok","version":"1.16.1","type":"sonust"}}"#
                    .to_owned(),
            ),
        );
        assert_eq!(ok.ping().unwrap().kind, "sonust");

        let refused = Client::new(
            target(),
            Fixed(r#"{"subsonic-response":{"status":"failed","error":{"code":44,"message":"invalid API key"}}}"#.to_owned()),
        );
        assert_eq!(refused.ping().unwrap_err().kind(), Kind::Auth);
    }

    #[test]
    fn an_unreachable_server_is_its_own_kind() {
        let client = Client::new(target(), Down);
        assert_eq!(client.ping().unwrap_err().kind(), Kind::Unreachable);
        assert_eq!(
            client
                .album_list(AlbumList::Newest, 5, 0)
                .unwrap_err()
                .kind(),
            Kind::Unreachable
        );
    }

    #[test]
    fn the_album_list_names_follow_the_protocol() {
        assert_eq!(AlbumList::Newest.as_str(), "newest");
        assert_eq!(AlbumList::Recent.as_str(), "recent");
        assert_eq!(AlbumList::Alphabetical.as_str(), "alphabeticalByName");
        assert_eq!(AlbumList::ByArtist.as_str(), "alphabeticalByArtist");
    }
}
