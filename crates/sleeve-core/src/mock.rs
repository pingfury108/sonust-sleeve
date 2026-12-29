//! A generated library: the fixture the core's tests and the UI's state tests
//! run against, so no test needs a server.
//!
//! Nothing here is fetched or authenticated. It has the same shape a real
//! Sonust library has — string identifiers, covers, a few unplayable rows —
//! and is generated deterministically, so a test that fails fails the same way
//! twice.

use crate::library::Library;
use crate::model::{Album, AlbumId, Artist, ArtistId, Track, TrackId};

/// How many rows the generated library holds: enough that only a recycling
/// list renders it, which is the point of the library screen.
pub const LIBRARY_ROWS: usize = 10_000;

/// Tracks per album in the generated library.
const TRACKS_PER_ALBUM: usize = 12;

/// One in this many library rows is not playable, so the queue's skip rule
/// is exercised against real UI data.
const UNPLAYABLE_EVERY: usize = 97;

/// The generated library.
pub fn library() -> Library {
    let songs = songs(LIBRARY_ROWS);
    let albums = albums_of(&songs);
    let artists = artists_of(&songs);

    let recent = albums.iter().take(4).cloned().collect();
    let newest = albums.iter().skip(4).take(2).cloned().collect();

    Library {
        songs,
        albums,
        artists,
        recent,
        newest,
        ..Library::empty()
    }
}

/// `count` library rows, generated from fixed word lists.
fn songs(count: usize) -> Vec<Track> {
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
            id: TrackId::new(format!("tr-{}", i + 1)),
            title,
            artist: artist.to_owned(),
            album: album_title,
            album_id: AlbumId::new(format!("al-{}", 1_000 + album_index)),
            cover_id: None,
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
        if albums.last().map(|a| &a.id) != Some(&track.album_id) {
            let seed = albums.len() as u16;
            albums.push(Album {
                id: track.album_id.clone(),
                title: track.album.clone(),
                artist: track.artist.clone(),
                year: 1970 + (seed * 3 % 55),
                cover_id: None,
                song_count: TRACKS_PER_ALBUM as u32,
            });
        }
    }
    albums
}

/// One row per artist, counting albums rather than tracks.
fn artists_of(library: &[Track]) -> Vec<Artist> {
    let mut artists: Vec<Artist> = Vec::new();
    let mut counted_album: Option<&AlbumId> = None;
    for track in library {
        if counted_album == Some(&track.album_id) {
            continue;
        }
        counted_album = Some(&track.album_id);
        match artists.iter_mut().find(|a| a.name == track.artist) {
            Some(existing) => existing.album_count += 1,
            None => artists.push(Artist {
                id: ArtistId::new(format!("ar-{}", artists.len() + 1)),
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
        let library = library();
        assert_eq!(library.songs.len(), LIBRARY_ROWS);
        assert_eq!(
            library.albums.len(),
            LIBRARY_ROWS.div_ceil(TRACKS_PER_ALBUM)
        );
    }

    #[test]
    fn library_ids_are_unique() {
        let library = library();
        let ids: HashSet<String> = library.songs.iter().map(|t| t.id.0.clone()).collect();
        assert_eq!(ids.len(), LIBRARY_ROWS);
    }

    #[test]
    fn the_generated_library_is_stable() {
        // The library is generated, not random: two calls agree, so a
        // screenshot of today matches tomorrow's.
        assert_eq!(library(), library());
    }

    #[test]
    fn some_rows_are_unplayable() {
        let library = library();
        let unplayable = library.songs.iter().filter(|t| !t.playable).count();
        assert_eq!(unplayable, LIBRARY_ROWS / UNPLAYABLE_EVERY);
    }

    #[test]
    fn every_album_and_artist_has_a_mark() {
        let library = library();
        assert!(library.recent.iter().all(|a| !a.mark().is_empty()));
        assert!(library.newest.iter().all(|a| !a.mark().is_empty()));
        assert!(library.albums.iter().all(|a| !a.mark().is_empty()));
        assert!(library.artists.iter().all(|a| !a.mark().is_empty()));
    }

    #[test]
    fn the_library_has_a_handful_of_artists_not_ten_thousand() {
        let library = library();
        assert!(library.artists.len() <= ARTISTS.len());
        assert!(library.artists.iter().all(|a| a.album_count > 0));
    }

    #[test]
    fn the_spotlight_falls_back_to_the_first_album() {
        let library = library();
        assert_eq!(library.spotlight(), library.recent.first());
    }
}
