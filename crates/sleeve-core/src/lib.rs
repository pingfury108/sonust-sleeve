//! Sleeve's domain core: the shapes the app reasons about (tracks, albums,
//! artists, playlists, lyrics), one loaded library snapshot, and the playback
//! queue reducer.
//!
//! This crate has no UI and no `nsh` dependency on purpose: it is plain Rust,
//! testable with `cargo test` alone (its only dependency is the pinyin table
//! the song list sorts by), and it is what the UI crate (`crates/sleeve-ui`)
//! draws. Everything that needs the screen, the platform or the network stays
//! out of here.

pub mod library;
pub mod lyrics;
pub mod mock;
pub mod model;
pub mod playlist;
pub mod queue;
pub mod scrobble;
pub mod sort;

pub use library::{AlbumDetail, Library, SearchResults};
pub use lyrics::{LyricLine, Lyrics};
pub use model::{Album, AlbumId, Artist, ArtistId, PlaylistId, Track, TrackId};
pub use playlist::{Playlist, PlaylistChange, PlaylistDetail};
pub use queue::{Advance, Edited, Queue, Repeat};
pub use scrobble::{Outbox, Pending};
pub use sort::{songs_by_pinyin, title_key};
