//! The client: a [`Target`] plus a way to fetch a URL.
//!
//! The transport is a trait so the same client can run over `cargo test`'s
//! fixture server ([`StdHttp`]) or over anything else that can read a URL.
//! The app's own UI does its fetching with the platform's network stack and
//! calls the free functions of [`crate::parse`] with the same URLs this
//! builds — one implementation of the protocol, two ways to reach it.

use sleeve_core::{Album, AlbumDetail, SearchResults, Track};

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

    /// The URL of a track's audio.
    pub fn stream_url(&self, song_id: &str) -> String {
        self.target.stream_url(song_id)
    }

    /// The URL of a cover, scaled to `size`.
    pub fn cover_url(&self, cover_id: Option<&str>, size: u32) -> Option<String> {
        self.target.cover_url(cover_id, size)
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
