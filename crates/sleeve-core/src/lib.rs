//! Sleeve's domain core: the shapes the app reasons about (tracks, albums,
//! artists), one loaded library snapshot, and the playback queue reducer.
//!
//! This crate has no UI and no `nsh` dependency on purpose: it is plain Rust,
//! testable with `cargo test` alone, and it is what the UI crate
//! (`crates/sleeve-ui`) draws. Everything that needs the screen, the platform
//! or the network stays out of here.

pub mod library;
pub mod mock;
pub mod model;
pub mod queue;

pub use library::{AlbumDetail, Library, SearchResults};
pub use model::{Album, AlbumId, Artist, ArtistId, Track, TrackId};
pub use queue::{Advance, Queue, Repeat};
