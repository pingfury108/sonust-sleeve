//! Sonust over the platform's network stack.
//!
//! The protocol itself lives in `sleeve-sonust` and is tested there, on
//! `cargo test`, with no phone involved. What this module adds is the one
//! thing a phone needs and a test does not: a request that does not block the
//! screen. nsh's `fetch` runs on the engine's network stack — the system's on
//! Android, with its TLS and its certificate store — so the same code reaches
//! a plain-HTTP Sonust on a local network and an HTTPS proxy in front of one.

use std::rc::Rc;

use nsh_core::prelude::*;
use sleeve_core::{Album, AlbumDetail, Library, SearchResults};
use sleeve_sonust::{AlbumList, Kind, ServerInfo, SonustError, Target, parse};

/// A server to talk to.
#[derive(Clone)]
pub struct Api {
    target: Rc<Target>,
}

impl Api {
    /// An API over `target`.
    pub fn new(target: Rc<Target>) -> Self {
        Self { target }
    }

    /// Where a track's audio streams from.
    pub fn stream_url(&self, song_id: &str) -> String {
        self.target.stream_url(song_id)
    }

    /// Where a cover is, scaled to `size`, when the server listed one.
    pub fn cover_url(&self, cover_id: Option<&str>, size: u32) -> Option<String> {
        self.target.cover_url(cover_id, size)
    }

    /// `ping`: whether the credentials work, and what the server is.
    pub async fn ping(&self) -> Result<ServerInfo, SonustError> {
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

    /// `getAlbum`: one album and its tracks.
    pub async fn album(&self, album_id: &str) -> Result<AlbumDetail, SonustError> {
        let body = self.get("getAlbum", &[("id", album_id)]).await?;
        parse::album(&body)
    }

    /// Everything the app's screens draw, in three requests.
    ///
    /// `recent` is what the server remembers being played — a fresh library
    /// has none, and the home page then simply shows nothing there.
    pub async fn library(&self, info: &ServerInfo) -> Result<Library, SonustError> {
        let _ = info;
        let all = self.search("", 500, 500, 500).await?;
        let newest = self.album_list(AlbumList::Newest, 16, 0).await?;
        let recent = self.album_list(AlbumList::Recent, 8, 0).await?;
        Ok(Library {
            songs: all.songs,
            albums: if all.albums.is_empty() {
                newest.clone()
            } else {
                all.albums
            },
            artists: all.artists,
            recent,
            newest,
        })
    }

    async fn get(&self, endpoint: &str, params: &[(&str, &str)]) -> Result<String, SonustError> {
        let url = self.target.api_url(endpoint, params);
        match fetch(url).await {
            Ok(response) => Ok(response.text()),
            // The platform's network stack failed: no route, no answer, a
            // dropped connection. What it said is its own business; the app
            // shows the listener one quiet sentence either way.
            Err(_) => Err(SonustError::new(
                Kind::Unreachable,
                "the request did not finish",
            )),
        }
    }
}
