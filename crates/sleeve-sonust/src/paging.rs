//! Filling a whole library out of `search3`'s pages.
//!
//! A Sonust server answers `search3` a page at a time: `songCount` is how
//! many to send, `songOffset` where to start, and the counts are clamped at
//! 500. A library larger than that is several pages, and a client that asks
//! once quietly stops at the edge of the first one — which is how a listener
//! ends up with 「歌曲」 holding a fraction of the music they own.
//!
//! [`Pager`] is that rule and nothing else: it remembers where each list
//! stands, says what to ask for next, and files the answer. Whoever drives it
//! — the blocking [`crate::Client`] in `cargo test`, the app's own async one
//! on the phone — walks the same rule, so a server that ignores offsets stops
//! the same way in both.

use std::collections::HashSet;

use sleeve_core::{Album, Artist, SearchResults, Track};

use crate::SonustError;

/// The page size asked for: the most a Sonust server will answer at once.
pub const PAGE: u32 = 500;

/// How many pages one library is followed for, at the most.
///
/// A server that answers new items forever — a broken offset, a list that
/// grows under the client — must not keep the library loading all day. At one
/// page of 500 this is 32 000 entries per kind, and a server that pages
/// smaller than asked still gets 64 pages.
pub const MAX_PAGES: usize = 64;

/// One `search3` request: how many of each kind to ask for, and where each
/// list starts. A count of zero asks for nothing of that kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Page {
    /// How many songs to ask for.
    pub songs: u32,
    /// How many albums to ask for.
    pub albums: u32,
    /// How many artists to ask for.
    pub artists: u32,
    /// Where the songs list starts.
    pub song_offset: u32,
    /// Where the albums list starts.
    pub album_offset: u32,
    /// Where the artists list starts.
    pub artist_offset: u32,
}

/// Walks `search3`'s pages until every list is complete.
///
/// A list is complete when the server answers it with nothing, or when a page
/// brings nothing new: a server that does not know `songOffset` sends the
/// first page again and again, and a client that only stopped on an empty
/// page would ask forever. Both endings are the same code path here, and the
/// page cap is the last guard behind them.
#[derive(Debug, Default)]
pub struct Pager {
    song_offset: u32,
    album_offset: u32,
    artist_offset: u32,
    songs_done: bool,
    albums_done: bool,
    artists_done: bool,
    seen_songs: HashSet<String>,
    seen_albums: HashSet<String>,
    seen_artists: HashSet<String>,
    songs: Vec<Track>,
    albums: Vec<Album>,
    artists: Vec<Artist>,
    pages: usize,
}

impl Pager {
    /// A pager that has not asked for anything yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether every list has been read to its end.
    pub fn is_done(&self) -> bool {
        self.songs_done && self.albums_done && self.artists_done
    }

    /// How many pages were asked for so far.
    pub fn pages(&self) -> usize {
        self.pages
    }

    /// The next page to ask for, or `None` when there is nothing left to
    /// ask: every list is complete, or the cap is reached.
    pub fn next_page(&mut self) -> Option<Page> {
        if self.is_done() || self.pages >= MAX_PAGES {
            return None;
        }
        self.pages += 1;
        Some(Page {
            songs: if self.songs_done { 0 } else { PAGE },
            albums: if self.albums_done { 0 } else { PAGE },
            artists: if self.artists_done { 0 } else { PAGE },
            song_offset: self.song_offset,
            album_offset: self.album_offset,
            artist_offset: self.artist_offset,
        })
    }

    /// Files what the server answered to the page just asked for.
    pub fn take(&mut self, page: SearchResults) {
        file(
            &mut self.songs,
            &mut self.seen_songs,
            &mut self.song_offset,
            &mut self.songs_done,
            page.songs,
            |track| track.id.0.clone(),
        );
        file(
            &mut self.albums,
            &mut self.seen_albums,
            &mut self.album_offset,
            &mut self.albums_done,
            page.albums,
            |album| album.id.0.clone(),
        );
        file(
            &mut self.artists,
            &mut self.seen_artists,
            &mut self.artist_offset,
            &mut self.artists_done,
            page.artists,
            |artist| {
                // A server that sends no artist id still names the artist:
                // deduplicating on an empty id would fold every artist into
                // one and lose the list.
                if artist.id.0.is_empty() {
                    format!("name:{}", artist.name)
                } else {
                    artist.id.0.clone()
                }
            },
        );
    }

    /// Everything the pages held, in the order the server sent it.
    pub fn into_results(self) -> SearchResults {
        SearchResults {
            songs: self.songs,
            albums: self.albums,
            artists: self.artists,
        }
    }
}

/// Reads every page of `search3` through `fetch`.
///
/// A failure on the first page is the caller's error — there is no library to
/// show and the server is not answering. A failure later on ends the walk
/// with the pages already read: a library missing its last page is a better
/// answer than an empty screen, and the next refresh reads it again.
pub fn walk<F>(mut fetch: F) -> Result<SearchResults, SonustError>
where
    F: FnMut(Page) -> Result<SearchResults, SonustError>,
{
    let mut pager = Pager::new();
    while let Some(page) = pager.next_page() {
        match fetch(page) {
            Ok(answer) => pager.take(answer),
            Err(error) => {
                stop_or_fail(&pager, error)?;
                break;
            }
        }
    }
    Ok(pager.into_results())
}

/// Whether a page that could not be read stops the walk or fails it: see
/// [`walk`]. `pager` has already counted the page that failed.
pub fn stop_or_fail(pager: &Pager, error: SonustError) -> Result<(), SonustError> {
    if pager.pages() <= 1 {
        Err(error)
    } else {
        Ok(())
    }
}

/// Files one list's page: keeps what is new, moves the offset on, and says
/// whether the list is finished.
fn file<T>(
    items: &mut Vec<T>,
    seen: &mut HashSet<String>,
    offset: &mut u32,
    done: &mut bool,
    page: Vec<T>,
    id: impl Fn(&T) -> String,
) {
    if *done {
        return;
    }
    if page.is_empty() {
        // The server has nothing past where we are: the list ends here.
        *done = true;
        return;
    }
    let asked = page.len() as u32;
    let mut added = 0usize;
    for item in page {
        if seen.insert(id(&item)) {
            items.push(item);
            added += 1;
        }
    }
    // A page that brought nothing new: the server is sending the same page
    // again because it does not take an offset. Stopping here is what keeps
    // that from being an endless walk.
    if added == 0 {
        *done = true;
        return;
    }
    *offset = offset.saturating_add(asked);
}

#[cfg(test)]
mod tests {
    use super::*;
    use sleeve_core::{AlbumId, TrackId};

    fn track(id: u32) -> Track {
        Track {
            id: TrackId::new(format!("tr-{id}")),
            title: format!("Track {id}"),
            artist: "Artist".to_owned(),
            album: "Album".to_owned(),
            album_id: Default::default(),
            cover_id: None,
            duration_secs: 200,
            playable: true,
        }
    }

    fn album(id: u32) -> Album {
        Album {
            id: AlbumId::new(format!("al-{id}")),
            title: format!("Album {id}"),
            artist: "Artist".to_owned(),
            year: 2001,
            cover_id: None,
            song_count: 8,
        }
    }

    fn artist(id: u32) -> Artist {
        Artist {
            id: format!("ar-{id}").into(),
            name: format!("Artist {id}"),
            album_count: 1,
        }
    }

    /// A server holding `songs` tracks and `albums` albums, which answers the
    /// pages it is asked for and counts the requests.
    fn serve(pager: &mut Pager, songs: u32, albums: u32, ask: &mut Vec<Page>) {
        while let Some(page) = pager.next_page() {
            ask.push(page);
            pager.take(pages(page, songs, albums));
        }
    }

    fn pages(page: Page, songs: u32, albums: u32) -> SearchResults {
        let start = |offset: u32| offset as usize;
        SearchResults {
            songs: (start(page.song_offset)..start(page.song_offset) + page.songs as usize)
                .take_while(|index| *index < songs as usize)
                .map(|index| track(index as u32 + 1))
                .collect(),
            albums: (start(page.album_offset)..start(page.album_offset) + page.albums as usize)
                .take_while(|index| *index < albums as usize)
                .map(|index| album(index as u32 + 1))
                .collect(),
            artists: (start(page.artist_offset)..start(page.artist_offset) + page.artists as usize)
                .take_while(|index| *index < albums as usize)
                .map(|index| artist(index as u32 + 1))
                .collect(),
        }
    }

    #[test]
    fn a_library_smaller_than_a_page_is_one_ask_away() {
        let mut pager = Pager::new();
        let mut asked = Vec::new();
        serve(&mut pager, 206, 151, &mut asked);
        let all = pager.into_results();
        assert_eq!(all.songs.len(), 206);
        assert_eq!(all.albums.len(), 151);
        assert_eq!(all.artists.len(), 151);
        // The first page holds everything; one more ask says the server has
        // nothing past it, and then the walk stops.
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[1].song_offset, 206);
        assert_eq!(asked[1].songs, PAGE);
    }

    #[test]
    fn a_library_larger_than_a_page_is_read_whole() {
        let mut pager = Pager::new();
        let mut asked = Vec::new();
        serve(&mut pager, 1200, 700, &mut asked);
        let all = pager.into_results();
        assert_eq!(all.songs.len(), 1200);
        assert_eq!(all.albums.len(), 700);
        let ids: HashSet<&str> = all.songs.iter().map(|t| t.id.0.as_str()).collect();
        assert_eq!(ids.len(), 1200);
        // 500 + 500 + 200 + the empty page that ends it.
        assert_eq!(asked.len(), 4);
        assert_eq!(
            asked.iter().map(|p| p.song_offset).collect::<Vec<_>>(),
            vec![0, 500, 1000, 1200]
        );
    }

    #[test]
    fn a_server_that_ignores_the_offset_does_not_walk_forever() {
        let mut pager = Pager::new();
        let mut asked = 0;
        // Every page is the first page again, however far in it is asked for.
        while let Some(page) = pager.next_page() {
            asked += 1;
            pager.take(pages(
                Page {
                    song_offset: 0,
                    album_offset: 0,
                    artist_offset: 0,
                    ..page
                },
                900,
                900,
            ));
        }
        let all = pager.into_results();
        assert_eq!(asked, 2, "the second page brings nothing new and ends it");
        assert_eq!(all.songs.len(), 500, "what it did send is kept, once");
        assert_eq!(all.albums.len(), 500);
    }

    #[test]
    fn a_server_that_pages_smaller_than_asked_is_still_read_whole() {
        let mut pager = Pager::new();
        let mut asked = Vec::new();
        // A server with an internal cap of 100: it sends 100 for a 500 ask,
        // which must not look like the end of the list.
        while let Some(page) = pager.next_page() {
            asked.push(page);
            let start = page.song_offset as usize;
            let end = (start + 100).min(350);
            pager.take(SearchResults {
                songs: (start..end).map(|index| track(index as u32 + 1)).collect(),
                albums: Vec::new(),
                artists: Vec::new(),
            });
        }
        let all = pager.into_results();
        assert_eq!(all.songs.len(), 350);
        assert!(asked.len() <= MAX_PAGES);
    }

    #[test]
    fn an_empty_library_ends_after_one_page() {
        let mut pager = Pager::new();
        let mut asked = Vec::new();
        serve(&mut pager, 0, 0, &mut asked);
        assert!(pager.is_done());
        let all = pager.into_results();
        assert!(all.songs.is_empty());
        assert_eq!(asked.len(), 1);
    }

    #[test]
    fn a_server_that_never_ends_is_stopped_at_the_cap() {
        let mut pager = Pager::new();
        let mut pages_asked = 0;
        // A server that invents a new track for every offset, forever.
        while let Some(page) = pager.next_page() {
            pages_asked += 1;
            let start = page.song_offset;
            let end = start + PAGE;
            pager.take(SearchResults {
                songs: (start..end).map(track).collect(),
                albums: Vec::new(),
                artists: Vec::new(),
            });
        }
        assert_eq!(pages_asked, MAX_PAGES);
        assert_eq!(pager.into_results().songs.len(), MAX_PAGES * PAGE as usize);
    }
}
