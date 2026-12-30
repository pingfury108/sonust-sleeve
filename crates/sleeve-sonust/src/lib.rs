//! Sleeve's Sonust client: the OpenSubsonic protocol, and nothing else.
//!
//! No UI, no `nsh`, no threads: this crate builds the URLs, signs them,
//! parses the JSON into [`sleeve_core`]'s model and turns refusals into a
//! typed [`SonustError`]. That it is plain Rust is what lets the whole
//! protocol be tested with `cargo test` against a fixture server, on a laptop,
//! with no phone and no real server.
//!
//! What it deliberately holds:
//!
//! * **Credentials live in [`Target`]**, and the only place they become
//!   strings is [`Target::api_url`]. [`Target`]'s `Debug` redacts them, no
//!   error carries a URL, and nothing logs.
//! * **A refusal is an error even when HTTP said 200.** Sonust answers a bad
//!   API key with `200 OK` and `"status": "failed"`; [`parse::envelope`] is
//!   what turns that into [`SonustError`].
//! * **Two ways to reach the server, one protocol.** [`Client`] fetches over
//!   a [`Transport`] (`StdHttp` for tests and plain-HTTP servers); the app's
//!   UI fetches with the platform's own network stack (which brings TLS on
//!   Android) and calls the same [`parse`] functions and [`Target`] URLs.

pub mod client;
pub mod error;
pub mod http;
pub mod md5;
pub mod paging;
pub mod parse;
pub mod target;

pub use client::{AlbumList, Client, StdHttp, Transport};
pub use error::{Kind, SonustError};
pub use paging::{MAX_PAGES, PAGE, Page, Pager, stop_or_fail, walk};
pub use parse::{ServerInfo, album, album_list, ping, search, song};
pub use target::{Secret, Target, normalize_server};
