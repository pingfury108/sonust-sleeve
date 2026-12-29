//! The domain model: what Sleeve knows about a music library.
//!
//! Deliberately free of anything the screen would show: no cover URLs, no
//! stream URLs, no bitrates. Those are transport concerns, and M0A draws from
//! a mock catalog only.

/// Identifier of a track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TrackId(pub u32);

/// Identifier of an album.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AlbumId(pub u32);

/// Identifier of an artist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ArtistId(pub u32);

/// One track of the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub id: TrackId,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: AlbumId,
    /// Length in whole seconds.
    pub duration_secs: u32,
    /// Whether the track can be played at all. A row the library lists but
    /// cannot play (a missing file, a broken upload) is skipped by the queue
    /// instead of stopping playback.
    pub playable: bool,
}

impl Track {
    /// The mark the sleeve shows for this track's album: its first character.
    pub fn mark(&self) -> String {
        mark_of(&self.album)
    }
}

/// An album of the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Album {
    pub id: AlbumId,
    pub title: String,
    pub artist: String,
    pub year: u16,
}

impl Album {
    /// The mark the sleeve shows: the title's first character.
    pub fn mark(&self) -> String {
        mark_of(&self.title)
    }
}

/// An artist of the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artist {
    pub id: ArtistId,
    pub name: String,
    pub album_count: u32,
}

/// The first character of `text`, for the sleeve's placeholder mark. Empty
/// text has no mark.
pub fn mark_of(text: &str) -> String {
    text.chars()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_default()
}
