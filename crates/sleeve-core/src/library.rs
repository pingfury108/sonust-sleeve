//! One loaded snapshot of a server's library: what the screens draw.
//!
//! The library is a plain value, not a live connection: `sleeve-sonust`
//! fetches the pieces, the UI puts them together here, and every screen reads
//! the same snapshot. Keeping it a value means the queue, the album page and
//! the search results can be reasoned about — and tested — without a server.

use crate::model::{Album, Artist, Track};
use crate::playlist::Playlist;

/// Everything the app drew from the server at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Library {
    /// Every track the server lists, in its own order.
    pub songs: Vec<Track>,
    /// The albums of the library.
    pub albums: Vec<Album>,
    /// The artists of the library.
    pub artists: Vec<Artist>,
    /// Recently played albums: the home page's shelf.
    pub recent: Vec<Album>,
    /// Recently added albums: the home page's rows.
    pub newest: Vec<Album>,
    /// The playlists the user made on the server.
    pub playlists: Vec<Playlist>,
    /// The tracks the user starred, as the server keeps them.
    pub starred: Vec<Track>,
}

/// What one search asked of the server came back with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchResults {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub songs: Vec<Track>,
}

impl SearchResults {
    /// Whether nothing at all matched.
    pub fn is_empty(&self) -> bool {
        self.artists.is_empty() && self.albums.is_empty() && self.songs.is_empty()
    }

    /// How many things matched, counted the way the results page lists them.
    pub fn len(&self) -> usize {
        self.artists.len() + self.albums.len() + self.songs.len()
    }
}

/// One album with its tracks, as the album page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumDetail {
    pub album: Album,
    pub tracks: Vec<Track>,
}

impl Library {
    /// A library with nothing in it.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Whether the server gave us nothing at all.
    pub fn is_empty(&self) -> bool {
        self.songs.is_empty() && self.albums.is_empty() && self.artists.is_empty()
    }

    /// The album the home page's hero falls back to before anything plays:
    /// the last played album, else the newest one, else the first album.
    pub fn spotlight(&self) -> Option<&Album> {
        self.recent
            .first()
            .or_else(|| self.newest.first())
            .or_else(|| self.albums.first())
    }

    /// The tracks of `album_id`, in the library's order.
    pub fn album_tracks(&self, album_id: &str) -> Vec<Track> {
        self.songs
            .iter()
            .filter(|track| track.album_id.as_str() == album_id)
            .cloned()
            .collect()
    }

    /// Whether the server lists `track_id` as starred.
    pub fn is_starred(&self, track_id: &str) -> bool {
        self.starred
            .iter()
            .any(|track| track.id.as_str() == track_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AlbumId, TrackId};

    fn album(id: &str) -> Album {
        Album {
            id: AlbumId::new(id),
            title: format!("Album {id}"),
            artist: "Artist".to_owned(),
            year: 2001,
            cover_id: Some(id.to_owned()),
            song_count: 2,
        }
    }

    fn song(id: &str, album: &str) -> Track {
        Track {
            id: TrackId::new(id),
            title: format!("Song {id}"),
            artist: "Artist".to_owned(),
            album: format!("Album {album}"),
            album_id: AlbumId::new(album),
            cover_id: Some(id.to_owned()),
            duration_secs: 200,
            playable: true,
        }
    }

    #[test]
    fn an_empty_library_has_no_spotlight() {
        let library = Library::empty();
        assert!(library.is_empty());
        assert_eq!(library.spotlight(), None);
        assert!(library.album_tracks("al-1").is_empty());
    }

    #[test]
    fn the_spotlight_prefers_recent_then_newest_then_alphabetical() {
        let mut library = Library {
            albums: vec![album("al-1")],
            ..Library::empty()
        };
        assert_eq!(library.spotlight().unwrap().id.as_str(), "al-1");

        library.newest = vec![album("al-2")];
        assert_eq!(library.spotlight().unwrap().id.as_str(), "al-2");

        library.recent = vec![album("al-3")];
        assert_eq!(library.spotlight().unwrap().id.as_str(), "al-3");
    }

    #[test]
    fn album_tracks_keeps_the_librarys_order() {
        let library = Library {
            songs: vec![
                song("tr-1", "al-1"),
                song("tr-2", "al-2"),
                song("tr-3", "al-1"),
            ],
            ..Library::empty()
        };
        let ids: Vec<String> = library
            .album_tracks("al-1")
            .iter()
            .map(|t| t.id.0.clone())
            .collect();
        assert_eq!(ids, vec!["tr-1".to_owned(), "tr-3".to_owned()]);
    }
}
