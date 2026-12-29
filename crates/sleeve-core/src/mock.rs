//! The mock catalog M0A draws: the same shape a real Sonust library will
//! have, generated deterministically so screenshots and tests do not move
//! under us.
//!
//! Nothing here is fetched or authenticated: M0A runs with no credentials, no
//! network and no Sonust server. When `sleeve-sonust` lands, its responses
//! fill the same [`Catalog`] shape ([`crate::model`]) and the UI does not
//! change.

use crate::model::{Album, AlbumId, Artist, ArtistId, Track, TrackId};

/// How many rows the library list of M0A holds: enough that only a recycling
/// list renders it, which is the point of the screen.
pub const LIBRARY_ROWS: usize = 10_000;

/// Tracks per album in the generated library.
const TRACKS_PER_ALBUM: usize = 12;

/// One in this many library rows is not playable, so the queue's skip rule
/// is exercised against real UI data.
const UNPLAYABLE_EVERY: usize = 97;

/// Everything the M0A screens draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Catalog {
    /// The track the home hero shows: the last thing that played.
    pub hero: Track,
    /// Recently played albums, the home page's horizontal shelf.
    pub recent_albums: Vec<Album>,
    /// Recently added albums, the home page's rows.
    pub recently_added: Vec<Album>,
    /// The library, [`LIBRARY_ROWS`] rows for the virtualized list.
    pub library: Vec<Track>,
    /// Albums of the library, for the album grid of M1.
    pub albums: Vec<Album>,
    /// Artists of the library.
    pub artists: Vec<Artist>,
}

impl Catalog {
    /// The queue over the library: what the mini player of M0A drives.
    pub fn library_tracks(&self) -> Vec<Track> {
        self.library.clone()
    }
}

/// The M0A catalog.
pub fn catalog() -> Catalog {
    let library = library(LIBRARY_ROWS);
    let albums = albums_of(&library);
    let artists = artists_of(&library);

    let hero_album = album_of("Kid A", "Radiohead", 2000, 0);
    let hero = Track {
        id: TrackId(1),
        title: "Everything In Its Right Place".to_owned(),
        artist: "Radiohead".to_owned(),
        album: hero_album.title.clone(),
        album_id: hero_album.id,
        duration_secs: 249,
        playable: true,
    };

    let recent_albums = vec![
        hero_album.clone(),
        album_of("范特西", "周杰伦", 2001, 1),
        album_of("Grace", "Jeff Buckley", 1994, 2),
        album_of("OK Computer", "Radiohead", 1997, 3),
    ];
    let recently_added = vec![
        album_of("Blue", "Joni Mitchell", 1971, 4),
        album_of("Vespertine", "Björk", 2001, 5),
    ];

    Catalog {
        hero,
        recent_albums,
        recently_added,
        library,
        albums,
        artists,
    }
}

/// A curated album, its id derived from `seed`.
fn album_of(title: &str, artist: &str, year: u16, seed: u32) -> Album {
    Album {
        id: AlbumId(seed),
        title: title.to_owned(),
        artist: artist.to_owned(),
        year,
    }
}

/// `count` library rows, generated from fixed word lists.
fn library(count: usize) -> Vec<Track> {
    let mut seen: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    let mut tracks = Vec::with_capacity(count);
    for i in 0..count {
        let album_index = (i / TRACKS_PER_ALBUM) as u32;
        let album_title = album_title(album_index);
        let artist = ARTISTS[(album_index as usize * 7) % ARTISTS.len()];

        let base = format!(
            "{} {}",
            ADJECTIVES[i % ADJECTIVES.len()],
            NOUNS[(i / ADJECTIVES.len()) % NOUNS.len()]
        );
        let title = match seen.get_mut(&base) {
            Some(n) => {
                *n += 1;
                format!("{base} ({n})")
            }
            None => {
                seen.insert(base.clone(), 1);
                base
            }
        };

        tracks.push(Track {
            id: TrackId(i as u32 + 1),
            title,
            artist: artist.to_owned(),
            album: album_title,
            album_id: AlbumId(1_000 + album_index),
            // 2:15 to 5:34, spread by index rather than by a random generator.
            duration_secs: 135 + ((i * 37) % 200) as u32,
            playable: i % UNPLAYABLE_EVERY != UNPLAYABLE_EVERY - 1,
        });
    }
    tracks
}

fn album_title(index: u32) -> String {
    format!(
        "{} {}",
        ALBUM_WORDS[index as usize % ALBUM_WORDS.len()],
        ALBUM_PLACES[(index as usize / ALBUM_WORDS.len()) % ALBUM_PLACES.len()]
    )
}

fn albums_of(library: &[Track]) -> Vec<Album> {
    let mut albums: Vec<Album> = Vec::new();
    for track in library {
        if albums.last().map(|a| a.id) != Some(track.album_id) {
            albums.push(Album {
                id: track.album_id,
                title: track.album.clone(),
                artist: track.artist.clone(),
                year: 1970 + (track.album_id.0 as u16 % 55),
            });
        }
    }
    albums
}

/// One row per artist, counting albums rather than tracks.
fn artists_of(library: &[Track]) -> Vec<Artist> {
    let mut artists: Vec<Artist> = Vec::new();
    let mut counted_album: Option<AlbumId> = None;
    for track in library {
        if counted_album == Some(track.album_id) {
            continue;
        }
        counted_album = Some(track.album_id);
        match artists.iter_mut().find(|a| a.name == track.artist) {
            Some(existing) => existing.album_count += 1,
            None => artists.push(Artist {
                id: ArtistId(artists.len() as u32 + 1),
                name: track.artist.clone(),
                album_count: 1,
            }),
        }
    }
    artists
}

const ARTISTS: &[&str] = &[
    "Radiohead",
    "Björk",
    "Jeff Buckley",
    "Joni Mitchell",
    "周杰伦",
    "陈绮贞",
    "Nils Frahm",
    "坂本龍一",
    "Portishead",
    "Fleet Foxes",
    "张悬",
    "Bon Iver",
];

const ADJECTIVES: &[&str] = &[
    "Silent",
    "Golden",
    "Quiet",
    "Northern",
    "Velvet",
    "Paper",
    "Midnight",
    "Amber",
    "Hollow",
    "Slow",
    "Silver",
    "Blue",
    "Steady",
    "Distant",
    "Low",
    "Bright",
    "安静的",
    "遥远的",
    "午后的",
    "旧的",
];

const NOUNS: &[&str] = &[
    "Harbor", "Lantern", "Rooftop", "Comet", "Ferry", "Orchard", "Brief", "Postcard", "Signal",
    "Valley", "Window", "Prelude", "Anchor", "Meadow", "Tram", "Bell", "站台", "河岸", "清晨",
    "回声",
];

const ALBUM_WORDS: &[&str] = &[
    "Slow", "Paper", "Golden", "Quiet", "Northern", "Velvet", "Hollow", "Amber", "Evening",
    "Winter", "旧", "远方", "晨", "夜",
];

const ALBUM_PLACES: &[&str] = &[
    "Harbor",
    "Chapel",
    "Factory",
    "Valley",
    "Garden",
    "Station",
    "Coast",
    "Prelude",
    "River",
    "Hotel",
    "书店",
    "信号塔",
    "长街",
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_library_is_ten_thousand_rows() {
        let catalog = catalog();
        assert_eq!(catalog.library.len(), LIBRARY_ROWS);
        assert_eq!(
            catalog.albums.len(),
            LIBRARY_ROWS.div_ceil(TRACKS_PER_ALBUM)
        );
    }

    #[test]
    fn library_ids_are_unique() {
        let catalog = catalog();
        let ids: HashSet<u32> = catalog.library.iter().map(|t| t.id.0).collect();
        assert_eq!(ids.len(), LIBRARY_ROWS);
    }

    #[test]
    fn the_generated_library_is_stable() {
        // The catalog is generated, not random: two calls agree, so a
        // screenshot of today matches tomorrow's.
        assert_eq!(catalog(), catalog());
    }

    #[test]
    fn some_rows_are_unplayable() {
        let catalog = catalog();
        let unplayable = catalog.library.iter().filter(|t| !t.playable).count();
        assert_eq!(unplayable, LIBRARY_ROWS / UNPLAYABLE_EVERY);
    }

    #[test]
    fn every_album_and_artist_has_a_mark() {
        let catalog = catalog();
        assert!(catalog.recent_albums.iter().all(|a| !a.mark().is_empty()));
        assert!(catalog.recently_added.iter().all(|a| !a.mark().is_empty()));
        assert!(catalog.albums.iter().all(|a| !a.mark().is_empty()));
        assert!(!catalog.hero.mark().is_empty());
    }

    #[test]
    fn the_catalog_has_a_handful_of_artists_not_ten_thousand() {
        let catalog = catalog();
        assert!(catalog.artists.len() <= ARTISTS.len());
        assert!(catalog.artists.iter().all(|a| a.album_count > 0));
    }
}
