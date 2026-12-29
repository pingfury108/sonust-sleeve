//! The app's state: the catalog it draws, which tab is showing, and the
//! playback queue.
//!
//! The catalog is a plain `Rc` — it is static mock data that never changes
//! during M0A, and comparing ten thousand tracks on every write is not a price
//! worth paying. What changes lives in signals: the tab, and the queue the
//! reducer of `sleeve-core` drives.

use std::rc::Rc;

use nsh_core::prelude::*;
use sleeve_core::{Catalog, Queue, Track, mock};

use crate::icons::Icon;

/// The four destinations of the tab bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// 听: what plays next, and what played last.
    Listen,
    /// 曲库: the library.
    Library,
    /// 搜索: search.
    Search,
    /// 下载: downloads.
    Downloads,
}

impl Tab {
    /// Every tab, in the order of the bar.
    pub const ALL: [Tab; 4] = [Tab::Listen, Tab::Library, Tab::Search, Tab::Downloads];

    /// The tab's label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Listen => "听",
            Self::Library => "曲库",
            Self::Search => "搜索",
            Self::Downloads => "下载",
        }
    }

    /// The tab's icon.
    pub fn icon(self) -> Icon {
        match self {
            Self::Listen => Icon::Listen,
            Self::Library => Icon::Library,
            Self::Search => Icon::Search,
            Self::Downloads => Icon::Download,
        }
    }
}

/// The groups of the library page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryGroup {
    /// Albums, the grid.
    Albums,
    /// Artists, one row each.
    Artists,
    /// Playlists.
    Playlists,
    /// Songs, the library's track list.
    Songs,
}

impl LibraryGroup {
    /// Every group, in the order of the row.
    pub const ALL: [LibraryGroup; 4] = [
        LibraryGroup::Albums,
        LibraryGroup::Artists,
        LibraryGroup::Playlists,
        LibraryGroup::Songs,
    ];

    /// The group's label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Albums => "专辑",
            Self::Artists => "艺人",
            Self::Playlists => "歌单",
            Self::Songs => "歌曲",
        }
    }
}

/// What the hero and the mini player show: one track, its sleeve and its
/// length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Now {
    /// The mark on the sleeve.
    pub mark: String,
    /// The track's title.
    pub title: String,
    /// `artist · album`.
    pub sub: String,
    /// Length in seconds.
    pub length_secs: u32,
    /// Which of the sleeve's two shades this album takes.
    pub shaded: bool,
    /// Whether playback is running.
    pub playing: bool,
}

/// The app's state.
#[derive(Clone)]
pub struct AppState {
    /// The catalog being drawn (mock data in M0A).
    pub catalog: Rc<Catalog>,
    /// The tab showing.
    pub tab: Signal<Tab>,
    /// The library group showing.
    pub group: Signal<LibraryGroup>,
    /// The playback queue, over the library's rows.
    pub queue: Signal<Queue>,
    /// Whether anything has played: the mini player shows from then on.
    pub started: Signal<bool>,
}

impl AppState {
    /// The app's state, with the mock catalog and a stopped queue.
    pub fn new() -> Self {
        let catalog = Rc::new(mock::catalog());
        // The queue is compared with `Never`: a write always notifies, and no
        // write walks ten thousand tracks to find out whether anything moved.
        let queue = signal_with(Queue::new(catalog.library_tracks()), SignalEquals::Never);
        Self {
            catalog,
            tab: signal(Tab::Listen),
            group: signal(LibraryGroup::Songs),
            queue,
            started: signal(false),
        }
    }

    /// The track the hero and the mini player show: what is playing, or the
    /// last thing that played. Reading subscribes to the queue.
    pub fn now(&self) -> Now {
        self.queue.with(|queue| {
            let playing = queue.playing().then(|| queue.current()).flatten();
            let track: &Track = match playing {
                Some(track) => track,
                None => &self.catalog.hero,
            };
            Now {
                mark: track.mark(),
                title: track.title.clone(),
                sub: format!("{} · {}", track.artist, track.album),
                length_secs: track.duration_secs,
                shaded: track.album_id.0 % 2 == 0,
                playing: playing.is_some(),
            }
        })
    }

    /// Whether playback is running.
    pub fn playing(&self) -> bool {
        self.queue.with(|queue| queue.playing())
    }

    /// Whether the mini player shows: once something has played.
    pub fn mini_visible(&self) -> bool {
        self.started.get() || self.playing()
    }

    /// Pauses if playing, resumes if paused.
    pub fn toggle(&self) {
        self.queue.update(|queue| {
            queue.toggle();
        });
        self.mark_started();
    }

    /// The manual skip forward.
    pub fn next(&self) {
        self.queue.update(|queue| {
            queue.next();
        });
        self.mark_started();
    }

    /// Plays the library row at `index`.
    pub fn play_index(&self, index: usize) {
        self.queue.update(|queue| {
            queue.play_index(index);
        });
        self.mark_started();
    }

    fn mark_started(&self) {
        if self.queue.with_untracked(|queue| queue.playing()) && !self.started.get_untracked() {
            self.started.set(true);
        }
    }
}

/// `m:ss`, the way the design writes a length.
pub fn duration(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::element::Runtime;

    /// Signals belong to an engine's reactive graph: on the engine thread a
    /// runner enters it, and here the test does.
    fn with_runtime<T>(f: impl FnOnce() -> T) -> T {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        f()
    }

    #[test]
    fn a_duration_is_written_as_a_track_length() {
        assert_eq!(duration(0), "0:00");
        assert_eq!(duration(9), "0:09");
        assert_eq!(duration(249), "4:09");
        assert_eq!(duration(600), "10:00");
    }

    #[test]
    fn the_state_starts_on_the_listen_tab_with_a_stopped_queue() {
        with_runtime(|| {
            let state = AppState::new();
            assert_eq!(state.tab.get(), Tab::Listen);
            assert_eq!(state.group.get(), LibraryGroup::Songs);
            assert!(!state.playing());
            assert!(!state.mini_visible());
            // The hero shows the last thing that played until something plays.
            let now = state.now();
            assert_eq!(now.title, "Everything In Its Right Place");
            assert!(!now.playing);
        });
    }

    #[test]
    fn playing_a_library_row_shows_it_in_the_mini_player() {
        with_runtime(|| {
            let state = AppState::new();
            let row_three = state.catalog.library[3].clone();
            state.play_index(3);
            assert!(state.playing());
            assert!(state.mini_visible());
            let now = state.now();
            assert!(now.playing);
            assert_eq!(now.title, row_three.title);
            assert_eq!(now.mark, row_three.mark());
        });
    }

    #[test]
    fn pausing_keeps_the_mini_player() {
        with_runtime(|| {
            let state = AppState::new();
            state.play_index(3);
            state.toggle();
            assert!(!state.playing());
            assert!(state.mini_visible());
            // The hero goes back to "继续播放": nothing is playing.
            assert!(!state.now().playing);
        });
    }

    #[test]
    fn next_walks_the_library() {
        with_runtime(|| {
            let state = AppState::new();
            state.play_index(0);
            state.next();
            assert_eq!(state.now().title, state.catalog.library[1].title);
        });
    }
}
