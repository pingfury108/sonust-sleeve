//! Playlists: the server's lists of tracks, and what a listener can do to
//! them.

use crate::model::{PlaylistId, Track};

/// One playlist, as the server's list of them shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playlist {
    /// The server's identifier, opaque to Sleeve.
    pub id: PlaylistId,
    /// Its name.
    pub name: String,
    /// How many tracks it holds, as the server counts them.
    pub song_count: u32,
    /// The server's identifier for the playlist's artwork, when it has any.
    pub cover_id: Option<String>,
    /// Who made it, when the server says.
    pub owner: String,
}

impl Playlist {
    /// The mark the sleeve shows for a playlist with no artwork: the name's
    /// first character.
    pub fn mark(&self) -> String {
        crate::model::mark_of(&self.name)
    }
}

/// One playlist with its tracks, as its own page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistDetail {
    pub playlist: Playlist,
    pub tracks: Vec<Track>,
}

/// What a change to a playlist does, so the app knows whether the server has
/// to be asked again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaylistChange {
    /// Tracks were appended to it.
    Added,
    /// Tracks were taken out of it.
    Removed,
    /// The playlist itself is gone.
    Deleted,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playlist_mark_is_the_first_character_of_its_name() {
        let playlist = Playlist {
            id: PlaylistId::new("pl-1"),
            name: "夜里的歌".to_owned(),
            song_count: 3,
            cover_id: None,
            owner: "admin".to_owned(),
        };
        assert_eq!(playlist.mark(), "夜");
        let empty = Playlist {
            name: String::new(),
            ..playlist
        };
        assert_eq!(empty.mark(), "");
    }
}
