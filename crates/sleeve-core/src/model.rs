//! The domain model: what Sleeve knows about a music library.
//!
//! Deliberately free of anything the screen would show: no cover URLs, no
//! stream URLs, no bitrates. A server's identifiers are opaque strings
//! (`tr-12`, `al-3`, `ar-1` on Sonust) and are kept as they came from the
//! server; the transport crate turns them into URLs.

use std::fmt;

/// Identifier of a track: the server's, opaque to Sleeve.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct TrackId(pub String);

/// Identifier of an album.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct AlbumId(pub String);

/// Identifier of an artist.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ArtistId(pub String);

/// Identifier of a playlist.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct PlaylistId(pub String);

macro_rules! id {
    ($name:ident) => {
        impl $name {
            /// The identifier `text` names.
            pub fn new(text: impl Into<String>) -> Self {
                Self(text.into())
            }

            /// The identifier as the server wrote it.
            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// Whether the identifier is empty, which is no identifier.
            pub fn is_empty(&self) -> bool {
                self.0.is_empty()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<&str> for $name {
            fn from(text: &str) -> Self {
                Self(text.to_owned())
            }
        }

        impl From<String> for $name {
            fn from(text: String) -> Self {
                Self(text)
            }
        }
    };
}

id!(TrackId);
id!(AlbumId);
id!(ArtistId);
id!(PlaylistId);

/// One track of the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub id: TrackId,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: AlbumId,
    /// The server's identifier for this track's artwork, when it has any.
    /// An identifier, not a URL: the transport crate knows how to ask for it.
    pub cover_id: Option<String>,
    /// Length in whole seconds.
    pub duration_secs: u32,
    /// Whether the track can be played at all. A row the library lists but
    /// cannot play (a missing file, a broken upload) is skipped by the queue
    /// instead of stopping playback.
    pub playable: bool,
}

impl Track {
    /// The mark the sleeve shows when there is no artwork: the album's first
    /// character.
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
    /// The server's identifier for the album's artwork, when it has any.
    pub cover_id: Option<String>,
    /// How many tracks the album holds, as the server counts them.
    pub song_count: u32,
}

impl Album {
    /// The mark the sleeve shows when there is no artwork: the title's first
    /// character.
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

impl Artist {
    /// The mark the sleeve shows for an artist: the name's first character.
    pub fn mark(&self) -> String {
        mark_of(&self.name)
    }
}

/// The first character of `text`, for the sleeve's placeholder mark. Empty
/// text has no mark.
pub fn mark_of(text: &str) -> String {
    text.chars()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_carry_the_servers_own_strings() {
        let id = TrackId::new("tr-12");
        assert_eq!(id.as_str(), "tr-12");
        assert_eq!(id.to_string(), "tr-12");
        assert_eq!(TrackId::from("tr-12"), id);
        assert!(!id.is_empty());
        assert!(AlbumId::default().is_empty());
        assert_eq!(ArtistId::from("ar-1".to_owned()).as_str(), "ar-1");
    }

    #[test]
    fn a_mark_is_the_first_character_or_nothing() {
        assert_eq!(mark_of("封套"), "封");
        assert_eq!(mark_of("Kid A"), "K");
        assert_eq!(mark_of(""), "");
    }
}
