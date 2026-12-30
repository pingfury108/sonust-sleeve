//! The app's state: the server connection, the library it loaded, the queue
//! and where playback is.
//!
//! Two rules hold the shape together:
//!
//! * **The queue's rules are `sleeve-core`'s.** Every button goes through the
//!   [`Queue`] reducer — what plays next, what wraps at the end, what an
//!   unplayable row does — and this module only carries out what the reducer
//!   decided (load this stream, pause, resume).
//! * **The player owns the clock.** Position and duration come from the
//!   decoder's events, never from a timer here; the screens draw what the
//!   player reported.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::future::Future;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use nsh_core::JsonValue;
use nsh_core::prelude::*;
use sleeve_core::scrobble::{self, Outbox};
use sleeve_core::{
    AlbumDetail, Edited, Library, Lyrics, Playlist, PlaylistDetail, Queue, Repeat, SearchResults,
    Track,
};
use sleeve_sonust::{Kind, Secret, ServerInfo, SonustError, Target};
use sleeve_store::{CONNECTION_KEY, Connection, Store, encode};

use crate::api::{Api, LIBRARY_TRIES, PING_TRIES, worth_another_try};
use crate::host;
use crate::icons::Icon;
use crate::media;
use crate::player::{PlayerEvent, PlayerHost};

/// The key the plays that have not reached the server are kept under, in the
/// host's encrypted store: a play is a record of what the listener listened
/// to, and it is kept beside the connection rather than in the open.
pub const SCROBBLES_KEY: &str = "scrobbles";

/// Runs `future` under an owner of the app's own, not the screen's.
///
/// nsh's `spawn` ties a task to the owner that made it — the component whose
/// handler called it — and ends the task when that component goes away. The
/// app's work must not: a connection started from the settings page has to
/// finish after the page closes, and the player's event loop has to keep
/// running after the album page it started from is gone.
pub(crate) fn app_task<T: 'static>(future: impl Future<Output = T> + 'static) -> Spawned<T> {
    Owner::detached().run(|| spawn(future))
}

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

/// Which screen is showing over the tabs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// The tabs themselves.
    Main,
    /// Settings: the server and the credential.
    Settings,
    /// The playing track, its time and its controls.
    NowPlaying,
    /// The queue.
    Queue,
    /// One album and its tracks.
    Album(String),
    /// One playlist and its tracks.
    Playlist(String),
    /// 新建歌单: the name, and the button that makes it.
    NewPlaylist,
}

/// How the connection stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    /// Nothing saved yet: the app has not been told where its music is.
    Unconfigured,
    /// Asking the server who it is and handing over the library.
    Connecting,
    /// Connected; the server's own name and version, for the settings page.
    Ready { server: String },
    /// The server refused the credentials.
    AuthRefused,
    /// The server could not be reached.
    Unreachable,
    /// Something else went wrong reading the library.
    Trouble,
}

impl ConnectionState {
    /// Whether the app has a library it can show.
    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }

    /// The one sentence a screen shows when something is wrong. It says what
    /// the listener can do, and never names a code, an address or a URL.
    pub fn sentence(&self) -> Option<&'static str> {
        match self {
            Self::Unconfigured => Some("还没有连接 Sonust"),
            Self::Connecting => None,
            Self::Ready { .. } => None,
            Self::AuthRefused => Some("登录信息已失效"),
            Self::Unreachable => Some("无法连接服务器"),
            Self::Trouble => Some("读取音乐库时出了点问题"),
        }
    }
}

/// What a search is doing.
#[derive(Debug, Clone, PartialEq)]
pub enum SearchState {
    /// Nothing asked yet.
    Idle,
    /// The query in flight.
    Loading(String),
    /// The results of `query`.
    Done {
        query: String,
        results: Rc<SearchResults>,
    },
    /// The search could not run.
    Failed(String),
}

/// One album page.
#[derive(Debug, Clone, PartialEq)]
pub enum AlbumState {
    /// Loading the album.
    Loading,
    /// The album and its tracks.
    Loaded(Rc<AlbumDetail>),
    /// It could not be loaded.
    Failed,
}

/// One playlist page.
#[derive(Debug, Clone, PartialEq)]
pub enum PlaylistState {
    /// Loading the playlist.
    Loading,
    /// The playlist and its tracks.
    Loaded(Rc<PlaylistDetail>),
    /// It could not be loaded.
    Failed,
}

/// What the now playing page's lyric sheet is doing.
#[derive(Debug, Clone, PartialEq)]
pub enum LyricsState {
    /// Nothing to show: no track, or a track the server has no words for.
    None,
    /// The sheet is on its way.
    Loading,
    /// The sheet, timed or plain.
    Loaded(Rc<Lyrics>),
}

/// Where playback is, as the player reported it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Playback {
    /// Seconds into the track.
    pub position: f32,
    /// The track's length in seconds, `0` until the player knows it.
    pub duration: f32,
    /// Whether the player is waiting for data.
    pub buffering: bool,
    /// Whether the player is sounding.
    pub sounding: bool,
}

/// What the settings page's test button said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestResult {
    /// The credentials work.
    Ok,
    /// The server refused them.
    Auth,
    /// The server did not answer.
    Unreachable,
}

/// What the hero and the mini player show: one track, its sleeve and its
/// length.
#[derive(Debug, Clone, PartialEq)]
pub struct Now {
    /// The track's id, for the stream URL and the cover.
    pub id: String,
    /// The album's cover, when the server listed one.
    pub cover_id: Option<String>,
    /// The mark on the sleeve when there is no artwork.
    pub mark: String,
    /// The track's title.
    pub title: String,
    /// The artist.
    pub artist: String,
    /// The album.
    pub album: String,
    /// Length in seconds: the player's, once it knows it.
    pub length_secs: f32,
    /// Seconds into the track.
    pub position_secs: f32,
    /// Whether playback is running.
    pub playing: bool,
}

impl Now {
    /// `artist · album`, the line under a title.
    pub fn sub(&self) -> String {
        if self.album.is_empty() {
            self.artist.clone()
        } else if self.artist.is_empty() {
            self.album.clone()
        } else {
            format!("{} · {}", self.artist, self.album)
        }
    }
}

/// The app's state.
#[derive(Clone)]
pub struct AppState {
    inner: Rc<Inner>,
}

struct Inner {
    store: Option<Store>,
    /// Where the server is and who we are to it.
    api: RefCell<Option<Rc<Api>>>,
    player: PlayerHost,

    tab: Signal<Tab>,
    route: Signal<Route>,
    group: Signal<LibraryGroup>,
    connection: Signal<ConnectionState>,
    library: Signal<Rc<Library>>,
    /// Whether the library is being read right now. The screens say so
    /// instead of showing an empty library as though the server had nothing:
    /// over a slow link the read takes tens of seconds, and 「曲库里还没有歌曲」
    /// would be a lie for all of it.
    library_reading: Signal<bool>,
    /// The library's songs as the 「歌曲」 list shows them: read by pinyin, so
    /// the Chinese titles sit among the Latin ones instead of after them. The
    /// server's own order stays in `library` — albums and playlists draw from
    /// that — and this is sorted once per load, not once per row.
    songs_ordered: Signal<Rc<Vec<Track>>>,
    search: Signal<SearchState>,
    album: Signal<AlbumState>,
    playlist: Signal<PlaylistState>,
    lyrics: Signal<LyricsState>,
    notice: Signal<Option<String>>,
    /// The tracks starred so far, as a set to ask about in a row: a star is
    /// one tap and must not wait for the library to be read again.
    starred: Signal<Rc<BTreeSet<String>>>,
    /// The lyric sheets already fetched, by track id: going back to a track
    /// does not ask the server again.
    lyrics_cache: RefCell<HashMap<String, Rc<Lyrics>>>,
    /// The track whose lyrics are being fetched or shown, so a track change
    /// does not fetch the same sheet twice.
    lyrics_for: RefCell<Option<String>>,
    /// The track whose play has been reported, so one listen is one scrobble.
    reported: RefCell<Option<String>>,
    /// The plays the server has not taken yet, kept across a restart.
    outbox: RefCell<Outbox>,

    queue: Signal<Queue>,
    started: Signal<bool>,
    playback: Signal<Playback>,
    /// Whether an Android host (Media3, in `apps/android`) is playing: the
    /// plan goes to it instead of to nsh's own `audio_player`. It is also the
    /// host that seals the credentials.
    host: Signal<bool>,
    /// The queue's revision: one more each time the play order changes, so
    /// the host is only sent a whole queue when it has to be.
    queue_rev: Cell<u64>,
    /// The revision the host was last sent (0: it was never sent one).
    host_rev: Cell<u64>,
    /// The id of the track whose stream is loaded, so a re-selection of the
    /// same track resumes instead of reloading.
    loaded: RefCell<Option<String>>,
    /// Where a restored queue was when the app was killed, to be seeked to the
    /// next time the host is handed the queue (so pressing play resumes where
    /// the listener stopped rather than at the top of the track).
    restore_seek: Cell<Option<u64>>,

    /// Which connection the app is on, as the server and the listener it
    /// knows it by: what tells a save that changed nothing from a save that
    /// moved to another library.
    identity: RefCell<Option<(String, String)>>,
    /// One more each time a connection is started or forgotten. A request
    /// that comes back from an older one is dropped rather than written over
    /// the library the app is on now.
    generation: Cell<u64>,

    // The settings form.
    form_server: Signal<String>,
    form_user: Signal<String>,
    form_key: Signal<String>,
    formpassword: Signal<String>,
    testing: Signal<bool>,
    test_result: Signal<Option<TestResult>>,
    /// Whether the "clear the saved connection" button is waiting for a second
    /// press, so one tap on a settings page cannot forget the server.
    confirming_clear: Signal<bool>,
    /// How many bytes of audio the host has on disk, once it said: the
    /// settings page's one line about the cache, and nowhere else.
    cache_bytes: Signal<Option<u64>>,
}

impl AppState {
    /// The app's state, its credentials read and its host asked, then
    /// connected when there is a server to connect to.
    pub fn new() -> Self {
        let store = data_dir().map(|dir| Store::new(dir.join("sleeve")));
        let state = Self {
            inner: Rc::new(Inner {
                store,
                api: RefCell::new(None),
                player: PlayerHost::new(),
                tab: signal(Tab::Listen),
                route: signal(Route::Main),
                group: signal(LibraryGroup::Songs),
                connection: signal(ConnectionState::Unconfigured),
                library: signal(Rc::new(Library::empty())),
                library_reading: signal(false),
                songs_ordered: signal(Rc::new(Vec::new())),
                search: signal(SearchState::Idle),
                album: signal(AlbumState::Loading),
                playlist: signal(PlaylistState::Loading),
                lyrics: signal(LyricsState::None),
                notice: signal(None),
                starred: signal(Rc::new(BTreeSet::new())),
                lyrics_cache: RefCell::new(HashMap::new()),
                lyrics_for: RefCell::new(None),
                reported: RefCell::new(None),
                outbox: RefCell::new(Outbox::new()),
                queue: signal_with(Queue::new(Vec::new()), SignalEquals::Never),
                started: signal(false),
                playback: signal(Playback::default()),
                host: signal(false),
                queue_rev: Cell::new(1),
                host_rev: Cell::new(0),
                loaded: RefCell::new(None),
                restore_seek: Cell::new(None),
                identity: RefCell::new(None),
                generation: Cell::new(0),
                form_server: signal(String::new()),
                form_user: signal(String::new()),
                form_key: signal(String::new()),
                formpassword: signal(String::new()),
                testing: signal(false),
                test_result: signal(None),
                confirming_clear: signal(false),
                cache_bytes: signal(None),
            }),
        };
        // The host is what holds the credentials and the queue, and it can
        // only be asked from a task. Without an engine there is no host, no
        // channel and no directory: that is a unit test, and it starts with
        // nothing in its hands.
        if nsh_core::element::try_os().is_some() {
            state.boot();
        }
        state
    }

    /// Startup, in the order the app needs it: ask the host who it is and what
    /// the music was doing, then read the credentials, then connect.
    fn boot(&self) {
        let state = self.clone();
        app_task(async move {
            let hello = host::hello().await;
            let host = hello.is_some();
            if let Some(hello) = hello {
                state.inner.host.set(true);
                if let Some(snapshot) = host::snapshot_of(&hello) {
                    state.restore(&snapshot);
                }
                // Plays that never reached the server are in the same store as
                // the connection, and are offered again once there is a server
                // to offer them to.
                if let Some(text) = host::vault_load(SCROBBLES_KEY).await {
                    *state.inner.outbox.borrow_mut() = Outbox::decode(&text);
                }
            }
            if let Some(connection) = state.load_connection(host).await {
                state.fill_form(&connection);
                state.connect(connection);
            }
        });
    }

    /// The credentials, wherever this build of the app keeps them.
    ///
    /// With an Android host they are in its encrypted store, sealed with a key
    /// the Android Keystore holds. A connection a build from before that store
    /// left in the app's private directory is moved into the store and the
    /// plaintext file deleted; a store that is empty, unreadable or corrupt
    /// falls back to the file, and a file that is not there either means the
    /// app is not configured yet.
    async fn load_connection(&self, host: bool) -> Option<Connection> {
        let legacy = self.inner.store.as_ref().and_then(Store::load);
        if !host {
            return legacy;
        }
        let sealed = host::vault_load(CONNECTION_KEY).await;
        let resolution = sleeve_store::resolve(sealed.as_deref(), legacy)?;
        if resolution.write_vault {
            host::vault_save(CONNECTION_KEY, &encode(&resolution.connection)).await;
        }
        if resolution.clear_file {
            self.forget_legacy_file();
        }
        Some(resolution.connection)
    }

    /// Deletes the plaintext file, when a build from before the encrypted
    /// store wrote one.
    fn forget_legacy_file(&self) {
        if let Some(store) = &self.inner.store {
            let _ = store.clear();
        }
    }

    /// Puts a connection into the settings form, so the settings page shows
    /// what the app is connected with.
    fn fill_form(&self, connection: &Connection) {
        self.inner.form_server.set(connection.server.clone());
        self.inner.form_user.set(connection.user.clone());
        self.inner.form_key.set(connection.api_key.clone());
        self.inner.formpassword.set(connection.password.clone());
    }

    /// What the settings form holds.
    fn form_connection(&self) -> Connection {
        Connection {
            server: self.inner.form_server.get_untracked().trim().to_owned(),
            user: self.inner.form_user.get_untracked().trim().to_owned(),
            api_key: self.inner.form_key.get_untracked(),
            password: self.inner.formpassword.get_untracked(),
        }
    }

    /// Starts the media session's transport handlers, which stay for the
    /// app's life: a headset button or a lock screen control reaches the same
    /// queue the screen does.
    pub fn listen_for_media_keys(&self) {
        let play = self.clone();
        media::action_handler(MediaSessionAction::Play, move || play.resume());
        let pause = self.clone();
        media::action_handler(MediaSessionAction::Pause, move || pause.pause());
        let stop = self.clone();
        media::action_handler(MediaSessionAction::Stop, move || stop.pause());
    }

    /// Hears the Android host's player (`apps/android`, Media3) for as long as
    /// the app runs: what it is playing, how far in, and which track it moved
    /// to when a media key or the end of a track moved it.
    ///
    /// The messages are registered by the app's root, whose owner lives as
    /// long as the screen does.
    pub fn listen_for_host_events(&self) {
        let state = self.clone();
        on_host_event("player.state", move |data| state.host_state(data));
    }

    /// Whether the Android host is playing instead of nsh's own player.
    pub fn has_host(&self) -> bool {
        self.inner.host.get()
    }

    /// Puts the screen back where the host's music is: the queue, the track
    /// and the position, as it was before the app was killed.
    fn restore(&self, snapshot: &host::Snapshot) {
        // The host's playlist is the play order, so the tracks come back in
        // it and the order is the identity: `next` and `previous` then walk
        // the way the host's playlist does.
        let order: Vec<usize> = (0..snapshot.tracks.len()).collect();
        let Some(queue) = Queue::restore(
            snapshot.tracks.clone(),
            order,
            snapshot.cursor,
            snapshot.repeat,
            snapshot.shuffle,
            snapshot.playing,
        ) else {
            return;
        };
        self.inner.queue.set(queue);
        let rev = snapshot.rev.max(self.inner.queue_rev.get());
        self.inner.queue_rev.set(rev);
        // A host that is playing this queue already holds it, and nothing is
        // sent to it until the listener changes something. A queue it only
        // remembered is not in a player: the next plan has to carry the items,
        // and the position the listener stopped at.
        self.inner
            .host_rev
            .set(if snapshot.restored { 0 } else { rev });
        if snapshot.restored && snapshot.position_ms > 0 {
            self.inner.restore_seek.set(Some(snapshot.position_ms));
        }
        self.inner.started.set(true);
        self.inner.playback.update(|playback| {
            playback.position = snapshot.position_ms as f32 / 1000.0;
            playback.buffering = false;
            playback.sounding = snapshot.playing;
            if snapshot.duration_ms > 0 {
                playback.duration = snapshot.duration_ms as f32 / 1000.0;
            }
        });
        // The screen has a track again: its words, and a play not yet counted.
        self.sync_lyrics();
        self.inner.reported.replace(None);
    }

    // ── reading state ─────────────────────────────────────────────────────

    /// The tab showing.
    pub fn tab(&self) -> Tab {
        self.inner.tab.get()
    }

    /// Shows `tab`, leaving any overlaid screen.
    pub fn set_tab(&self, tab: Tab) {
        self.inner.tab.set(tab);
        self.inner.route.set(Route::Main);
    }

    /// The screen over the tabs.
    pub fn route(&self) -> Route {
        self.inner.route.get()
    }

    /// Shows `route`.
    pub fn set_route(&self, route: Route) {
        let asking = route == Route::Settings;
        self.inner.route.set(route);
        if asking {
            // The cache line is about this moment, not about the start of the
            // process: ask again each time the page is opened.
            self.refresh_cache();
        }
    }

    // ── the host's disk cache ─────────────────────────────────────────────

    /// Asks the Android host how much audio is cached on disk. Nothing where
    /// there is no host (nsh's own player keeps no cache).
    pub fn refresh_cache(&self) {
        if nsh_core::element::try_os().is_none() {
            return;
        }
        let state = self.clone();
        app_task(async move {
            if let Some(stats) = host::cache_stats().await {
                state.inner.cache_bytes.set(Some(stats.bytes));
            }
        });
    }

    /// How many bytes of audio the host has cached, once it has said.
    pub fn cache_bytes(&self) -> Option<u64> {
        self.inner.cache_bytes.get()
    }

    /// Empties the host's cache: the next play fetches from the server again.
    pub fn clear_cache(&self) {
        if nsh_core::element::try_os().is_none() {
            return;
        }
        let state = self.clone();
        app_task(async move {
            if host::cache_clear().await {
                state.inner.cache_bytes.set(Some(0));
            }
        });
    }

    /// The library group showing.
    pub fn group(&self) -> LibraryGroup {
        self.inner.group.get()
    }

    /// Picks a library group.
    pub fn set_group(&self, group: LibraryGroup) {
        self.inner.group.set(group);
    }

    /// How the connection stands.
    pub fn connection(&self) -> ConnectionState {
        self.inner.connection.get()
    }

    /// The loaded library.
    pub fn library(&self) -> Rc<Library> {
        self.inner.library.get()
    }

    /// Whether the library is being read right now: the screens say so
    /// instead of showing an empty one as though the server had nothing.
    pub fn reading_library(&self) -> bool {
        self.inner.library_reading.get()
    }

    /// The library's songs in the order the 「歌曲」 list shows them: by
    /// pinyin, so a Chinese title is not exiled to the end of the page. The
    /// list is sorted once when the library loads; a search or an album page
    /// keeps the order the server gave it.
    pub fn songs_ordered(&self) -> Rc<Vec<Track>> {
        self.inner.songs_ordered.get()
    }

    /// What the search is doing.
    pub fn search(&self) -> SearchState {
        self.inner.search.get()
    }

    /// What the album page is doing.
    pub fn album_state(&self) -> AlbumState {
        self.inner.album.get()
    }

    /// A quiet line under the page head, when there is something to say.
    pub fn notice(&self) -> Option<String> {
        self.inner.notice.get()
    }

    /// Whether the mini player shows: something has played, and the queue
    /// still holds a track. An emptied queue takes the bar away rather than
    /// leaving an empty one behind.
    pub fn mini_visible(&self) -> bool {
        (self.inner.started.get() || self.playing())
            && self.inner.queue.with(|queue| queue.current().is_some())
    }

    /// Whether playback is running.
    pub fn playing(&self) -> bool {
        self.inner.queue.with(|queue| queue.playing())
    }

    /// Where playback is.
    pub fn playback(&self) -> Playback {
        self.inner.playback.get()
    }

    /// The queue's state, for the queue screen.
    pub fn queue_snapshot(&self) -> Queue {
        self.inner.queue.with(|queue| queue.clone())
    }

    /// Whether shuffle is on.
    pub fn shuffle(&self) -> bool {
        self.inner.queue.with(|queue| queue.shuffle())
    }

    /// The end-of-queue mode.
    pub fn repeat(&self) -> Repeat {
        self.inner.queue.with(|queue| queue.repeat())
    }

    /// The cover URL for `cover_id`, at `size`, when the app is connected.
    pub fn cover_url(&self, cover_id: Option<&str>, size: u32) -> Option<String> {
        self.inner
            .api
            .borrow()
            .as_ref()
            .and_then(|api| api.cover_url(cover_id, size))
    }

    /// The track the hero and the mini player show: what is playing, or the
    /// last thing that played.
    pub fn now(&self) -> Option<Now> {
        let playback = self.inner.playback.get();
        self.inner.queue.with(|queue| {
            let track = queue.current()?;
            Some(Now {
                id: track.id.0.clone(),
                cover_id: track.cover_id.clone(),
                mark: track.mark(),
                title: track.title.clone(),
                artist: track.artist.clone(),
                album: track.album.clone(),
                length_secs: if playback.duration > 0.0 {
                    playback.duration
                } else {
                    track.duration_secs as f32
                },
                position_secs: playback.position,
                playing: queue.playing(),
            })
        })
    }

    // ── connecting ────────────────────────────────────────────────────────

    /// Connects to `connection`: pings, then hands over the library.
    ///
    /// Moving to another server empties the old library at once — the screens
    /// never show one server's music under another's name — and stops what
    /// was playing, because the queue holds that server's tracks and nothing
    /// the new one can serve. A save that only changed the credential for the
    /// same server and listener leaves the music alone.
    ///
    /// Every connection gets its own generation: a ping or a library read
    /// that comes back after the listener moved on is dropped instead of
    /// being written over the newer one.
    pub fn connect(&self, connection: Connection) {
        if !connection.is_complete() {
            self.inner.connection.set(ConnectionState::Unconfigured);
            return;
        }
        let secret = if connection.uses_api_key() {
            Secret::ApiKey(connection.api_key.trim().to_owned())
        } else {
            Secret::Password(connection.password.clone())
        };
        let target = Target::new(connection.server.trim(), connection.user.trim(), secret);
        let api = Rc::new(Api::new(Rc::new(target)));
        *self.inner.api.borrow_mut() = Some(Rc::clone(&api));

        let identity = (
            connection.server.trim().to_owned(),
            connection.user.trim().to_owned(),
        );
        let switched = match self.inner.identity.borrow().as_ref() {
            Some(previous) => *previous != identity,
            // Nothing was connected yet: this is the first start, and a queue
            // the host restored is that same server's music.
            None => false,
        };
        self.inner.identity.replace(Some(identity));
        let generation = self.inner.generation.get() + 1;
        self.inner.generation.set(generation);

        self.empty_library();
        if switched {
            self.forget_playback();
        }
        self.inner.connection.set(ConnectionState::Connecting);

        // Without an engine there is nothing to run the request on: that is a
        // unit test, and everything above it is what the test is asking
        // about. The app itself always has one.
        if nsh_core::element::try_os().is_none() {
            return;
        }
        let state = self.clone();
        app_task(async move {
            // The ping is small, but on a surprisingly slow path even it took 14 s
            // the first time (and 3 s the next); a try that does not come back
            // is asked for once more before the listener is told the server
            // cannot be reached.
            let mut attempt = 1;
            let info = loop {
                match api.ping().await {
                    Ok(info) => break Some(info),
                    Err(error) => {
                        if !worth_another_try(&error, attempt, PING_TRIES) {
                            if state.is_stale(generation) {
                                return;
                            }
                            log::warn!(
                                "connect: the ping did not answer ({:?}: {})",
                                error.kind(),
                                error.detail()
                            );
                            state.inner.connection.set(connection_state_of(&error));
                            break None;
                        }
                        log::warn!(
                            "connect: the ping did not answer (try {attempt} of {PING_TRIES}, \
                             {:?}); asking once more",
                            error.kind()
                        );
                        attempt += 1;
                    }
                }
            };
            let Some(info) = info else { return };
            if state.is_stale(generation) {
                return;
            }
            let server = describe(&info);
            state
                .inner
                .connection
                .set(ConnectionState::Ready { server });
            state.load_library(api, info, generation).await;
        });
    }

    /// Whether a request started under `generation` has been overtaken by a
    /// newer connection.
    fn is_stale(&self, generation: u64) -> bool {
        self.inner.generation.get() != generation
    }

    /// Puts the screens back to "nothing read yet" and leaves any page that
    /// showed part of the old library.
    fn empty_library(&self) {
        self.inner.library.set(Rc::new(Library::empty()));
        self.inner.library_reading.set(false);
        self.inner.songs_ordered.set(Rc::new(Vec::new()));
        self.inner.starred.set(Rc::new(BTreeSet::new()));
        self.inner.search.set(SearchState::Idle);
        self.inner.playlist.set(PlaylistState::Loading);
        self.inner.album.set(AlbumState::Loading);
        self.inner.lyrics.set(LyricsState::None);
        self.inner.lyrics_for.replace(None);
        self.inner.lyrics_cache.borrow_mut().clear();
        self.inner.route.set(Route::Main);
        self.inner.notice.set(None);
    }

    /// Stops the music and drops the queue: the tracks belong to the server
    /// the app has just left, and the new one cannot serve them.
    fn forget_playback(&self) {
        self.inner.queue.update(|queue| queue.clear());
        self.bump_rev();
        *self.inner.loaded.borrow_mut() = None;
        self.inner.restore_seek.set(None);
        self.inner.playback.set(Playback::default());
        self.carry_out();
    }

    /// Reads the library: `search3` page by page first, and the shelves, the
    /// playlists and the stars once it is on the screen.
    ///
    /// The two parts are read apart on purpose. Over a slow link the whole
    /// library took 80 s to come back while `search3` alone was 63 s of it,
    /// and a page that waited for all four extras would show 「曲库里还没有歌曲」
    /// for the difference. Every part is optional but the library itself: the
    /// extras empty their list rather than failing the read.
    ///
    /// A read that does not come back is asked for once more before the
    /// screen is told the server cannot be reached: the platform's read
    /// timeout is 60 s, and a server that answered `ping` can still miss it on
    /// the biggest page — the same server answered the next try.
    async fn load_library(&self, api: Rc<Api>, info: ServerInfo, generation: u64) {
        let _ = info;
        self.inner.library_reading.set(true);
        let mut attempt = 1;
        let core = loop {
            match api.library_core().await {
                Ok(core) => break core,
                Err(error) => {
                    if !worth_another_try(&error, attempt, LIBRARY_TRIES) {
                        if self.is_stale(generation) {
                            return;
                        }
                        log::warn!(
                            "library: could not be read ({:?}: {})",
                            error.kind(),
                            error.detail()
                        );
                        // Nothing of the old server stays on the screen
                        // behind it.
                        self.empty_library();
                        self.inner.connection.set(connection_state_of(&error));
                        return;
                    }
                    log::warn!(
                        "library: the read did not come back (try {attempt} of {LIBRARY_TRIES}, \
                         {:?}); asking once more",
                        error.kind()
                    );
                    attempt += 1;
                }
            }
        };
        if self.is_stale(generation) {
            return;
        }
        // The library itself, on the screens at once.
        let part = Library {
            songs: core.songs.clone(),
            albums: core.albums.clone(),
            artists: core.artists.clone(),
            recent: Vec::new(),
            newest: Vec::new(),
            playlists: Vec::new(),
            starred: Vec::new(),
        };
        self.apply_library(part, generation);

        let side = api.beside_library().await;
        if self.is_stale(generation) {
            return;
        }
        // A server that sends no album in `search3` still names albums in the
        // shelves: those are what the albums list has to show then.
        let library = Library {
            albums: if core.albums.is_empty() {
                side.newest.clone()
            } else {
                core.albums
            },
            songs: core.songs,
            artists: core.artists,
            recent: side.recent,
            newest: side.newest,
            playlists: side.playlists,
            starred: side.starred,
        };
        self.inner.library_reading.set(false);
        if self.apply_library(library, generation) {
            // The server is answering: plays that could not be reported
            // earlier are offered to it again.
            self.flush_outbox(api).await;
        }
    }

    /// Puts a library the server sent on the screens, unless a newer
    /// connection has taken over in the meantime. Says whether it was put
    /// there: a library that arrived late is dropped, not shown.
    fn apply_library(&self, library: Library, generation: u64) -> bool {
        if self.is_stale(generation) {
            log::info!("library: an answer from an earlier connection was dropped");
            return false;
        }
        log::info!(
            "library: {} songs, {} albums, {} artists",
            library.songs.len(),
            library.albums.len(),
            library.artists.len()
        );
        self.inner.starred.set(Rc::new(
            library
                .starred
                .iter()
                .map(|track| track.id.0.clone())
                .collect(),
        ));
        self.inner
            .songs_ordered
            .set(Rc::new(sleeve_core::songs_by_pinyin(&library.songs)));
        self.inner.library.set(Rc::new(library));
        self.inner.notice.set(None);
        true
    }

    /// Reads the settings form and connects with it, keeping it where this
    /// build of the app keeps credentials: the host's encrypted store when
    /// there is one, the private file otherwise.
    pub fn save_settings(&self) {
        let connection = self.form_connection();
        self.inner.route.set(Route::Main);
        if self.has_host() {
            // The host seals it with a key the Android Keystore holds and
            // never gives out; the app only ever sees the connection it typed.
            let state = self.clone();
            let stored = connection.clone();
            app_task(async move {
                host::vault_save(CONNECTION_KEY, &encode(&stored)).await;
                // A file an earlier build wrote is a credential in the open.
                state.forget_legacy_file();
            });
        } else if let Some(store) = &self.inner.store {
            let _ = store.save(&connection);
        }
        self.connect(connection);
    }

    /// Forgets the saved connection: the next start is a first start.
    ///
    /// The encrypted store's record and the private file both go, so nothing
    /// that can open the server is left behind. Pressing it twice is fine.
    pub fn forget_connection(&self) {
        self.inner.confirming_clear.set(false);
        self.fill_form(&Connection::default());
        self.inner.api.borrow_mut().take();
        self.inner.identity.replace(None);
        // Anything still in flight was asked of a server the app no longer
        // has a connection to.
        self.inner.generation.set(self.inner.generation.get() + 1);
        self.inner.library.set(Rc::new(Library::empty()));
        self.inner.songs_ordered.set(Rc::new(Vec::new()));
        self.inner.starred.set(Rc::new(BTreeSet::new()));
        self.inner.search.set(SearchState::Idle);
        self.inner.lyrics.set(LyricsState::None);
        self.inner.lyrics_for.replace(None);
        self.inner.lyrics_cache.borrow_mut().clear();
        // The queue was that server's music and there is no server now.
        self.forget_playback();
        self.inner.connection.set(ConnectionState::Unconfigured);
        // The file first: it is the one that needs no channel.
        self.forget_legacy_file();
        // The vault takes a call, and a call needs an engine to run on.
        if self.has_host() && nsh_core::element::try_os().is_some() {
            app_task(async move {
                host::vault_clear(CONNECTION_KEY).await;
            });
        }
    }

    /// Whether the settings page is waiting for a second press of the clear
    /// button.
    pub fn confirming_clear(&self) -> bool {
        self.inner.confirming_clear.get()
    }

    /// The settings page's clear button: the first press asks, the second one
    /// forgets the connection.
    pub fn press_clear(&self) {
        if self.inner.confirming_clear.get() {
            self.forget_connection();
        } else {
            self.inner.confirming_clear.set(true);
        }
    }

    /// Tests the form's server and credentials without keeping them.
    pub fn test_connection(&self) {
        let connection = self.form_connection();
        if !connection.is_complete() {
            self.inner.test_result.set(Some(TestResult::Unreachable));
            return;
        }
        let secret = if connection.uses_api_key() {
            Secret::ApiKey(connection.api_key.trim().to_owned())
        } else {
            Secret::Password(connection.password.clone())
        };
        let api = Api::new(Rc::new(Target::new(
            connection.server.trim(),
            connection.user.trim(),
            secret,
        )));
        self.inner.testing.set(true);
        self.inner.test_result.set(None);
        let state = self.clone();
        app_task(async move {
            let result = match api.ping().await {
                Ok(_) => TestResult::Ok,
                Err(error) if error.is_auth() => TestResult::Auth,
                Err(_) => TestResult::Unreachable,
            };
            state.inner.testing.set(false);
            state.inner.test_result.set(Some(result));
        });
    }

    /// Whether the settings form names a different server or listener than
    /// the one the app is playing from: what separates a test of what is
    /// already connected from a test of something that is not saved yet.
    ///
    /// A successful test says the server answered — it does not connect the
    /// app, and the settings page must not let it look as though it had.
    pub fn test_would_switch(&self) -> bool {
        let form = (
            self.inner.form_server.get().trim().to_owned(),
            self.inner.form_user.get().trim().to_owned(),
        );
        match self.inner.identity.borrow().as_ref() {
            Some(current) => *current != form,
            None => true,
        }
    }

    /// The server the app is connected to, as an address without its scheme:
    /// the settings page says which one it is on.
    pub fn connected_host(&self) -> Option<String> {
        let identity = self.inner.identity.borrow();
        let (server, _) = identity.as_ref()?;
        Some(address_of(server))
    }

    // ── the settings form ─────────────────────────────────────────────────

    /// The server field's text.
    pub fn form_server(&self) -> String {
        self.inner.form_server.get()
    }

    /// The user field's text.
    pub fn form_user(&self) -> String {
        self.inner.form_user.get()
    }

    /// The API key field's text.
    pub fn form_key(&self) -> String {
        self.inner.form_key.get()
    }

    /// The password field's text.
    pub fn form_password(&self) -> String {
        self.inner.formpassword.get()
    }

    /// Writes the server field.
    pub fn set_server(&self, text: &str) {
        self.inner.form_server.set(text.to_owned());
    }

    /// Writes the user field.
    pub fn set_user(&self, text: &str) {
        self.inner.form_user.set(text.to_owned());
    }

    /// Writes the API key field.
    pub fn set_key(&self, text: &str) {
        self.inner.form_key.set(text.to_owned());
    }

    /// Writes the password field.
    pub fn set_password(&self, text: &str) {
        self.inner.formpassword.set(text.to_owned());
    }

    /// Whether a test is in flight.
    pub fn testing(&self) -> bool {
        self.inner.testing.get()
    }

    /// What the last test said.
    pub fn test_result(&self) -> Option<TestResult> {
        self.inner.test_result.get()
    }

    // ── browsing ──────────────────────────────────────────────────────────

    /// Whether `track_id` is one the listener starred.
    pub fn is_starred(&self, track_id: &str) -> bool {
        self.inner.starred.get().contains(track_id)
    }

    /// Stars or unstars `track`, on screen at once and at the server right
    /// after. A server that refuses is told so, and the star goes back.
    pub fn toggle_star(&self, track: &Track) {
        let id = track.id.0.clone();
        let on = !self.is_starred(&id);
        self.set_starred(&id, on);
        let Some(api) = self.inner.api.borrow().clone() else {
            self.set_starred(&id, !on);
            self.inner
                .notice
                .set(Some("收藏要先连上 Sonust".to_owned()));
            return;
        };
        let state = self.clone();
        app_task(async move {
            if api.star(&id, on).await.is_err() {
                state.set_starred(&id, !on);
                state
                    .inner
                    .notice
                    .set(Some("收藏没能同步到 Sonust".to_owned()));
            }
        });
    }

    /// Puts `track_id` in the starred set, or takes it out.
    fn set_starred(&self, track_id: &str, on: bool) {
        self.inner.starred.update(|starred| {
            let mut next = BTreeSet::clone(starred);
            if on {
                next.insert(track_id.to_owned());
            } else {
                next.remove(track_id);
            }
            *starred = Rc::new(next);
        });
    }

    /// What the playlist page is doing.
    pub fn playlist_state(&self) -> PlaylistState {
        self.inner.playlist.get()
    }

    /// Opens 新建歌单: the page that names a playlist and makes it.
    pub fn start_new_playlist(&self) {
        self.inner.route.set(Route::NewPlaylist);
    }

    /// Opens the playlist page for `playlist_id` and loads its tracks.
    pub fn open_playlist(&self, playlist_id: &str) {
        let Some(api) = self.inner.api.borrow().clone() else {
            return;
        };
        self.inner.playlist.set(PlaylistState::Loading);
        self.inner
            .route
            .set(Route::Playlist(playlist_id.to_owned()));
        let state = self.clone();
        let playlist_id = playlist_id.to_owned();
        app_task(async move {
            let next = match api.playlist(&playlist_id).await {
                Ok(detail) => PlaylistState::Loaded(Rc::new(detail)),
                Err(_) => PlaylistState::Failed,
            };
            // A playlist opened on one server must not land on another's
            // page, nor on a page the listener has already left.
            if state.inner.route.get() == Route::Playlist(playlist_id) {
                state.inner.playlist.set(next);
            }
        });
    }

    /// Reads the playlist list again, after one was made, changed or deleted.
    pub fn refresh_playlists(&self) {
        let Some(api) = self.inner.api.borrow().clone() else {
            return;
        };
        let state = self.clone();
        app_task(async move {
            if let Ok(playlists) = api.playlists().await {
                state.set_playlists(playlists);
            }
        });
    }

    /// Replaces the library's playlist list with `playlists`.
    fn set_playlists(&self, playlists: Vec<Playlist>) {
        self.inner.library.update(|library| {
            let mut next = (**library).clone();
            next.playlists = playlists;
            *library = Rc::new(next);
        });
    }

    /// Makes a playlist called `name`, with the track playing now in it when
    /// there is one: a new playlist with nothing in it is a chore.
    pub fn create_playlist(&self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let Some(api) = self.inner.api.borrow().clone() else {
            return;
        };
        let current = self.now().map(|now| now.id);
        let state = self.clone();
        let name = name.to_owned();
        app_task(async move {
            let songs: Vec<&str> = current.iter().map(String::as_str).collect();
            match api.create_playlist(&name, &songs).await {
                Ok(()) => {
                    log::info!("new playlist: the server made it ({} with it)", songs.len());
                    state.refresh_playlists();
                }
                Err(error) => {
                    log::warn!("new playlist: the server refused ({:?})", error.kind());
                    state.inner.notice.set(Some("歌单没能建起来".to_owned()));
                }
            }
        });
    }

    /// Adds the track playing now to a playlist, and reads the playlist again.
    pub fn add_now_playing_to(&self, playlist_id: &str) {
        let Some(now) = self.now() else {
            self.inner.notice.set(Some("现在没有在播放的歌".to_owned()));
            return;
        };
        let Some(api) = self.inner.api.borrow().clone() else {
            return;
        };
        let state = self.clone();
        let playlist_id = playlist_id.to_owned();
        let id = now.id;
        app_task(async move {
            match api
                .update_playlist(&playlist_id, &[id.as_str()], &[], None)
                .await
            {
                Ok(()) => state.reload_playlist(&api, &playlist_id).await,
                Err(_) => state.inner.notice.set(Some("没能加到歌单里".to_owned())),
            }
        });
    }

    /// Takes the track at `index` of the open playlist out of it.
    pub fn remove_from_playlist(&self, playlist_id: &str, index: usize) {
        let Some(api) = self.inner.api.borrow().clone() else {
            return;
        };
        let state = self.clone();
        let playlist_id = playlist_id.to_owned();
        let index = index.to_string();
        app_task(async move {
            match api
                .update_playlist(&playlist_id, &[], &[index.as_str()], None)
                .await
            {
                Ok(()) => {
                    state.reload_playlist(&api, &playlist_id).await;
                    state.refresh_playlists();
                }
                Err(_) => state.inner.notice.set(Some("没能从歌单里删掉".to_owned())),
            }
        });
    }

    /// Deletes a playlist and goes back to the library.
    pub fn delete_playlist(&self, playlist_id: &str) {
        let Some(api) = self.inner.api.borrow().clone() else {
            return;
        };
        let state = self.clone();
        let playlist_id = playlist_id.to_owned();
        app_task(async move {
            match api.delete_playlist(&playlist_id).await {
                Ok(()) => {
                    state.inner.route.set(Route::Main);
                    state.inner.group.set(LibraryGroup::Playlists);
                    state.refresh_playlists();
                }
                Err(_) => state.inner.notice.set(Some("歌单没能删掉".to_owned())),
            }
        });
    }

    /// Reads the open playlist again.
    async fn reload_playlist(&self, api: &Api, playlist_id: &str) {
        if let Ok(detail) = api.playlist(playlist_id).await {
            self.inner
                .playlist
                .set(PlaylistState::Loaded(Rc::new(detail)));
        }
    }

    /// The playlist the open page is showing, once it has arrived.
    pub fn playlist_current(&self) -> Option<Rc<PlaylistDetail>> {
        match self.inner.playlist.get() {
            PlaylistState::Loaded(detail) => Some(detail),
            _ => None,
        }
    }

    /// The open playlist's tracks, each with its place in it: what the
    /// playlist page's rows are drawn from.
    pub fn playlist_tracks(&self) -> Vec<(usize, Track)> {
        self.playlist_current()
            .map(|detail| {
                detail
                    .tracks
                    .iter()
                    .cloned()
                    .enumerate()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    }

    /// The open playlist's name, while it is open.
    pub fn playlist_name(&self) -> String {
        self.playlist_current()
            .map(|detail| detail.playlist.name.clone())
            .unwrap_or_default()
    }

    /// Plays the open playlist from `from` (its first track when `None`).
    pub fn play_playlist(&self, from: Option<usize>) {
        let Some(detail) = self.playlist_current() else {
            return;
        };
        let tracks = detail.tracks.clone();
        if tracks.is_empty() {
            return;
        }
        self.play_tracks(tracks, from.unwrap_or(0));
    }

    // ── lyrics ────────────────────────────────────────────────────────────

    /// What the now playing page's lyric sheet is doing.
    pub fn lyrics(&self) -> LyricsState {
        self.inner.lyrics.get()
    }

    /// Which line of a timed sheet is playing, at the position the player
    /// reported. `None` for a plain sheet: plain words never highlight.
    pub fn lyric_line(&self) -> Option<usize> {
        let position_ms = (self.inner.playback.get().position.max(0.0) * 1000.0) as u64;
        match self.inner.lyrics.get() {
            LyricsState::Loaded(lyrics) => lyrics.line_at(position_ms),
            _ => None,
        }
    }

    /// Jumps to the line at `index` of a timed sheet.
    pub fn seek_to_line(&self, index: usize) {
        let LyricsState::Loaded(lyrics) = self.inner.lyrics.get() else {
            return;
        };
        let Some(ms) = lyrics.lines.get(index).and_then(|line| line.at_ms) else {
            return;
        };
        let length = self.now().map(|now| now.length_secs).unwrap_or(0.0);
        if length <= 0.0 {
            return;
        }
        self.seek_ratio((ms as f32 / 1000.0) / length);
    }

    /// Makes sure the lyric sheet of the track playing now is loaded — once
    /// per track, and out of the cache when it has been seen before.
    fn sync_lyrics(&self) {
        let Some(current) = self.inner.queue.with(|queue| queue.current().cloned()) else {
            self.inner.lyrics_for.replace(None);
            self.inner.lyrics.set(LyricsState::None);
            return;
        };
        if self.inner.lyrics_for.borrow().as_deref() == Some(current.id.as_str()) {
            return;
        }
        self.inner.lyrics_for.replace(Some(current.id.0.clone()));
        if let Some(cached) = self.inner.lyrics_cache.borrow().get(current.id.as_str()) {
            self.inner
                .lyrics
                .set(LyricsState::Loaded(Rc::clone(cached)));
            return;
        }
        let Some(api) = self.inner.api.borrow().clone() else {
            self.inner.lyrics.set(LyricsState::None);
            return;
        };
        // A lyric sheet is fetched on the engine's own task; without an engine
        // (a unit test) there is nothing to fetch it on.
        if nsh_core::element::try_os().is_none() {
            self.inner.lyrics.set(LyricsState::None);
            return;
        }
        self.inner.lyrics.set(LyricsState::Loading);
        let state = self.clone();
        let id = current.id.0.clone();
        let artist = current.artist.clone();
        let title = current.title.clone();
        app_task(async move {
            let sheet = api.lyrics(&id, &artist, &title).await.unwrap_or_default();
            let sheet = Rc::new(sheet);
            state
                .inner
                .lyrics_cache
                .borrow_mut()
                .insert(id.clone(), Rc::clone(&sheet));
            // A slower answer for an older track must not replace the sheet of
            // the one that is playing now.
            if state.inner.lyrics_for.borrow().as_deref() == Some(id.as_str()) {
                state.inner.lyrics.set(if sheet.is_empty() {
                    LyricsState::None
                } else {
                    LyricsState::Loaded(sheet)
                });
            }
        });
    }

    // ── play counts ───────────────────────────────────────────────────────

    /// Reports the play of the current track once the listener has heard
    /// enough of it, and offers anything that failed to the server again.
    fn note_playback(&self) {
        let Some(now) = self.now() else {
            return;
        };
        let threshold = scrobble::due_after(now.length_secs);
        let mut reported = self.inner.reported.borrow_mut();
        if now.position_secs < threshold {
            // Back at the top of the track: a replay of the same track counts
            // as a play of its own.
            if reported.is_some() {
                *reported = None;
            }
            return;
        }
        if !now.playing || reported.as_deref() == Some(now.id.as_str()) {
            return;
        }
        *reported = Some(now.id.clone());
        drop(reported);
        self.report_play(&now.id);
    }

    /// Hands one play to the server; a play that does not get there waits in
    /// the outbox instead of being retried in a loop.
    fn report_play(&self, track_id: &str) {
        let at = now_secs();
        let Some(api) = self.inner.api.borrow().clone() else {
            self.remember_play(track_id, at);
            return;
        };
        let state = self.clone();
        let id = track_id.to_owned();
        app_task(async move {
            match api.scrobble(&id, at, true).await {
                Ok(()) => {
                    // The server is answering: whatever was waiting goes now.
                    state.flush_outbox(api).await;
                }
                Err(_) => state.remember_play(&id, at),
            }
        });
    }

    /// Puts a play that did not reach the server in the outbox, and writes the
    /// outbox down where it survives a restart.
    fn remember_play(&self, track_id: &str, at_secs: u64) {
        self.inner.outbox.borrow_mut().push(track_id, at_secs);
        self.save_outbox();
    }

    /// Offers every play the outbox is due to report, once.
    async fn flush_outbox(&self, api: Rc<Api>) {
        let due = {
            let now = now_secs();
            self.inner.outbox.borrow().due(now)
        };
        if due.is_empty() {
            return;
        }
        let now = now_secs();
        for play in due {
            match api.scrobble(&play.track_id, play.at_secs, true).await {
                Ok(()) => self
                    .inner
                    .outbox
                    .borrow_mut()
                    .settle(&play.track_id, play.at_secs),
                Err(_) => {
                    self.inner
                        .outbox
                        .borrow_mut()
                        .mark_failed(&play.track_id, play.at_secs, now)
                }
            }
        }
        self.save_outbox();
    }

    /// Writes the outbox into the host's encrypted store.
    fn save_outbox(&self) {
        if !self.has_host() || nsh_core::element::try_os().is_none() {
            return;
        }
        let text = self.inner.outbox.borrow().encode();
        app_task(async move {
            host::vault_save(SCROBBLES_KEY, &text).await;
        });
    }

    // ── editing the queue ─────────────────────────────────────────────────

    /// The track playing now, when the queue has one.
    pub fn queue_current(&self) -> Option<Track> {
        self.inner.queue.with(|queue| queue.current().cloned())
    }

    /// The tracks after the one playing, each with its position in the play
    /// order: what the queue screen lists as 接下来.
    pub fn queue_upcoming(&self) -> Vec<(usize, Track)> {
        let snapshot = self.queue_snapshot();
        let cursor = snapshot.cursor();
        snapshot
            .order()
            .iter()
            .enumerate()
            .filter(|(position, _)| *position > cursor)
            .filter_map(|(position, index)| {
                snapshot
                    .tracks()
                    .get(*index)
                    .cloned()
                    .map(|track| (position, track))
            })
            .collect()
    }

    /// Where the track with `track_id` sits in the play order, when the queue
    /// still holds it.
    ///
    /// The queue screen's rows are known by their track, not by a number it
    /// read once: the number a row had when it was drawn is not the number it
    /// has after the row above it was taken out. Asking here, when the button
    /// is pressed, is what keeps the rows honest.
    fn queue_position_of(&self, track_id: &str) -> Option<usize> {
        let snapshot = self.queue_snapshot();
        snapshot
            .order()
            .iter()
            .enumerate()
            .find(|(_, index)| {
                snapshot
                    .tracks()
                    .get(**index)
                    .is_some_and(|track| track.id.0 == track_id)
            })
            .map(|(position, _)| position)
    }

    /// Takes the track at `position` of the play order out of the queue.
    pub fn queue_remove_at(&self, position: usize) {
        let mut edited = false;
        self.inner.queue.update(|queue| {
            if let Some(index) = queue.order().get(position).copied() {
                queue.remove(index);
                edited = true;
            }
        });
        if edited {
            self.bump_rev();
            self.carry_out();
        }
    }

    /// Takes `track_id` out of the queue.
    pub fn queue_remove_track(&self, track_id: &str) {
        if let Some(position) = self.queue_position_of(track_id) {
            self.queue_remove_at(position);
        }
    }

    /// Empties the queue.
    pub fn queue_clear(&self) {
        self.inner.queue.update(|queue| queue.clear());
        self.bump_rev();
        self.carry_out();
    }

    /// Makes the track at `position` of the play order the next one.
    pub fn queue_play_next(&self, position: usize) {
        let mut edited = false;
        self.inner.queue.update(|queue| {
            if let Some(index) = queue.order().get(position).copied() {
                edited = queue.play_next(index) != Edited::Unchanged;
            }
        });
        if edited {
            self.bump_rev();
            self.carry_out();
        }
    }

    /// Makes `track_id` the next track after the one playing.
    pub fn queue_play_next_track(&self, track_id: &str) {
        if let Some(position) = self.queue_position_of(track_id) {
            self.queue_play_next(position);
        }
    }

    /// Adds `track` to the end of the queue.
    pub fn enqueue(&self, track: &Track) {
        self.inner.queue.update(|queue| {
            queue.add(track.clone());
        });
        self.bump_rev();
        self.carry_out();
    }

    /// Opens the album page for `album_id` and loads its tracks.
    pub fn open_album(&self, album_id: &str) {
        let Some(api) = self.inner.api.borrow().clone() else {
            return;
        };
        self.inner.album.set(AlbumState::Loading);
        self.inner.route.set(Route::Album(album_id.to_owned()));
        let state = self.clone();
        let album_id = album_id.to_owned();
        app_task(async move {
            let next = match api.album(&album_id).await {
                Ok(detail) => AlbumState::Loaded(Rc::new(detail)),
                Err(_) => AlbumState::Failed,
            };
            // The page it was asked for, or nothing: an album of the server
            // the listener just left must not land on the new one's screen.
            if state.inner.route.get() == Route::Album(album_id) {
                state.inner.album.set(next);
            }
        });
    }

    /// Runs a search for `query`.
    pub fn search_for(&self, query: &str) {
        let Some(api) = self.inner.api.borrow().clone() else {
            return;
        };
        let query = query.trim().to_owned();
        if query.is_empty() {
            self.inner.search.set(SearchState::Idle);
            return;
        }
        self.inner.search.set(SearchState::Loading(query.clone()));
        let state = self.clone();
        app_task(async move {
            let next = match api.search(&query, 60, 30, 20).await {
                Ok(results) => SearchState::Done {
                    query: query.clone(),
                    results: Rc::new(results),
                },
                Err(_) => SearchState::Failed(query.clone()),
            };
            // A slower answer to an older query must not replace a newer one.
            if let SearchState::Loading(current) = state.search() {
                if current == query {
                    state.inner.search.set(next);
                }
            }
        });
    }

    /// Loads the library again.
    pub fn refresh(&self) {
        let Some(api) = self.inner.api.borrow().clone() else {
            return;
        };
        let generation = self.inner.generation.get();
        let state = self.clone();
        app_task(async move {
            let info = api.ping().await.unwrap_or_default();
            state.load_library(api, info, generation).await;
        });
    }

    // ── playing ───────────────────────────────────────────────────────────

    /// Plays `tracks[index]`, replacing the queue with `tracks`.
    pub fn play_tracks(&self, tracks: Vec<Track>, index: usize) {
        if tracks.is_empty() {
            return;
        }
        self.inner.queue.set(Queue::new(tracks));
        self.bump_rev();
        self.inner.queue.update(|queue| {
            queue.play_index(index);
        });
        self.carry_out();
    }

    /// Plays an album from its first track, optionally shuffled.
    pub fn play_album(&self, detail: &AlbumDetail, shuffle: bool, from: Option<usize>) {
        let tracks = detail.tracks.clone();
        if tracks.is_empty() {
            return;
        }
        self.inner.queue.set(Queue::new(tracks));
        self.bump_rev();
        self.inner.queue.update(|queue| {
            if shuffle {
                queue.set_shuffle(true);
            }
            match from {
                Some(index) => {
                    queue.play_index(index);
                }
                None => {
                    queue.resume();
                }
            }
        });
        self.carry_out();
    }

    /// Pauses if playing, resumes if paused.
    pub fn toggle(&self) {
        if self.playing() {
            self.pause();
        } else {
            self.resume();
        }
    }

    /// Resumes where it was, or starts the queue's current track.
    pub fn resume(&self) {
        let playing_before = self.playing();
        self.inner.queue.update(|queue| {
            queue.resume();
        });
        let _ = playing_before;
        self.carry_out();
    }

    /// Pauses where it is.
    pub fn pause(&self) {
        self.inner.queue.update(|queue| {
            queue.pause();
        });
        if self.has_host() {
            // The host owns the sound: it is told, not switched off here.
            self.carry_out();
            return;
        }
        self.inner.player.pause();
        media::set_playing(false);
    }

    /// The manual skip forward.
    pub fn next(&self) {
        self.inner.queue.update(|queue| {
            queue.next();
        });
        self.carry_out();
    }

    /// The manual skip back.
    pub fn previous(&self) {
        self.inner.queue.update(|queue| {
            queue.previous();
        });
        self.carry_out();
    }

    /// Turns shuffle on or off.
    pub fn toggle_shuffle(&self) {
        self.inner.queue.update(|queue| {
            let on = !queue.shuffle();
            queue.set_shuffle(on);
        });
        if self.has_host() {
            // The order is the queue's: a host playing it is sent the new one.
            self.bump_rev();
            self.carry_out();
        }
    }

    /// Steps the end-of-queue mode: off, all, one.
    pub fn cycle_repeat(&self) {
        self.inner.queue.update(|queue| {
            queue.cycle_repeat();
        });
        if self.has_host() {
            // Where the queue ends is the reducer's rule; the host is only
            // told which mode it is in.
            self.carry_out();
        }
    }

    /// Seeks to `ratio` (0 to 1) of the current track.
    pub fn seek_ratio(&self, ratio: f32) {
        let playback = self.inner.playback.get_untracked();
        let duration = {
            let from_player = playback.duration;
            if from_player > 0.0 {
                from_player
            } else {
                self.now().map(|now| now.length_secs).unwrap_or(0.0)
            }
        };
        if duration <= 0.0 {
            return;
        }
        let to = (ratio.clamp(0.0, 1.0) * duration).max(0.0);
        if self.has_host() {
            self.host_plan(Some((to * 1000.0).round() as u64));
        } else {
            self.inner.player.seek(to);
        }
        self.inner.playback.update(|playback| {
            playback.position = to;
        });
    }

    /// Jumps to the track at `position` of the play order (the queue screen).
    pub fn jump_to(&self, position: usize) {
        self.inner.queue.update(|queue| {
            let index = queue.order().get(position).copied();
            if let Some(index) = index {
                queue.play_index(index);
            }
        });
        self.carry_out();
    }

    /// Moves the queue to the track with `track_id`, the way a row of the
    /// queue screen asks for it.
    pub fn jump_to_track(&self, track_id: &str) {
        if let Some(position) = self.queue_position_of(track_id) {
            self.jump_to(position);
        }
    }

    /// One more revision of the queue: the next plan carries its tracks.
    fn bump_rev(&self) {
        self.inner.queue_rev.set(self.inner.queue_rev.get() + 1);
    }

    /// Carries out what the reducer just decided: load and start the track it
    /// moved to, resume the one already loaded, or stop.
    fn carry_out(&self) {
        // What the screen shows beside the transport follows the track.
        self.sync_lyrics();
        // A track that just started has not been listened to yet.
        self.inner.reported.replace(None);
        if self.has_host() {
            self.host_plan(None);
            return;
        }
        let (playing, current) = self
            .inner
            .queue
            .with(|queue| (queue.playing(), queue.current().cloned()));
        let Some(track) = current else {
            // Nothing to play at all: the system's media controls say so too.
            media::nothing_playing();
            media::set_playing(false);
            return;
        };
        if !playing {
            self.inner.player.pause();
            media::set_playing(false);
            return;
        }
        self.inner.started.set(true);

        let loaded = self.inner.loaded.borrow().clone();
        if loaded.as_deref() == Some(track.id.as_str()) {
            // The same stream: resume it rather than opening it again.
            self.inner.player.resume();
        } else {
            let Some(api) = self.inner.api.borrow().clone() else {
                self.inner
                    .notice
                    .set(Some("这一首要联网才能播放".to_owned()));
                return;
            };
            let url = api.stream_url(track.id.as_str());
            *self.inner.loaded.borrow_mut() = Some(track.id.0.clone());
            self.inner.playback.set(Playback {
                position: 0.0,
                duration: track.duration_secs as f32,
                buffering: true,
                sounding: false,
            });
            media::now_playing(&track.title, &track.artist, &track.album);
            let state = self.clone();
            self.inner.player.play(url, move |event| state.heard(event));
        }
        media::set_playing(true);
    }

    // ── the Android host's player ─────────────────────────────────────────

    /// Hands the Android host what the reducer decided: the play order and
    /// where it is, the end-of-queue mode, whether it plays — and the queue
    /// itself when that is what changed.
    ///
    /// `seek_ms` asks the host to move inside the current track instead.
    fn host_plan(&self, seek_ms: Option<u64>) {
        let (playing, cursor, repeat, shuffle, order, tracks) = self.inner.queue.with(|queue| {
            (
                queue.playing(),
                queue.cursor(),
                queue.repeat(),
                queue.shuffle(),
                queue.order().to_vec(),
                queue.tracks().to_vec(),
            )
        });

        // Nothing left to play: the host is told to forget the queue rather
        // than left holding one the app no longer has.
        if tracks.is_empty() {
            let rev = self.inner.queue_rev.get();
            self.inner.host_rev.set(rev);
            self.send_plan(host::cleared(rev));
            return;
        }

        let rev = self.inner.queue_rev.get();
        let changed = self.inner.host_rev.get() != rev;
        let items: Option<Vec<JsonValue>> = changed.then(|| {
            let api = self.inner.api.borrow().clone();
            order
                .iter()
                .map(|index| {
                    let track = &tracks[*index];
                    let url = api
                        .as_ref()
                        .map(|api| api.stream_url(track.id.as_str()))
                        .unwrap_or_default();
                    let art = api
                        .as_ref()
                        .and_then(|api| api.cover_url(track.cover_id.as_deref(), 512));
                    // The disk cache's key for this track: from the track and
                    // the format, never from the URL that carries the key.
                    let ck = api.as_ref().map(|api| api.cache_key(track.id.as_str()));
                    host::track_json(track, &url, art.as_deref(), ck.as_deref())
                })
                .collect()
        });
        if changed {
            self.inner.host_rev.set(rev);
        }

        // A queue the host only remembered comes with the position the
        // listener stopped at: the first plan that hands it the items also
        // seeks there, so pressing play resumes rather than starts over.
        let seek_ms = seek_ms.or_else(|| {
            changed
                .then(|| self.inner.restore_seek.take())
                .unwrap_or(None)
        });

        let plan = host::plan(
            rev,
            items.as_deref(),
            cursor,
            repeat,
            shuffle,
            playing,
            seek_ms,
        );
        if playing {
            // Anything the host is playing shows in the mini player from now
            // on, as it does with nsh's own player.
            self.inner.started.set(true);
        }
        self.send_plan(plan);
    }

    /// Sends one plan to the host, off the screen's own thread of work.
    fn send_plan(&self, plan: JsonValue) {
        app_task(async move {
            host::sync(plan).await;
        });
    }

    /// What the Android host's player reported.
    fn host_state(&self, data: &JsonValue) {
        let Some(state) = host::state_of(data) else {
            return;
        };
        // The clock is the decoder's; the screens draw what it said.
        self.inner.playback.update(|playback| {
            playback.position = state.position_ms as f32 / 1000.0;
            playback.buffering = state.buffering;
            playback.sounding = state.playing;
            if state.duration_ms > 0 {
                playback.duration = state.duration_ms as f32 / 1000.0;
            }
        });

        let mut moved = false;
        if let Some(cursor) = state.cursor {
            // The host moved the queue: a media key, the lock screen, or the end
            // of a track, which is the host carrying out the plan the reducer
            // gave it. The queue follows to where it is — without deciding
            // anything, and without sending the host a plan back.
            self.inner.queue.update(|queue| {
                moved = queue.follow(cursor, state.playing);
            });
            self.inner.started.set(true);
        }
        if moved {
            // A new track: its lyrics are not the ones on screen, and the
            // position in this message is still the old track's.
            self.sync_lyrics();
            self.inner.reported.replace(None);
            return;
        }
        self.note_playback();
    }

    /// What the player reported.
    fn heard(&self, event: PlayerEvent) {
        match event {
            PlayerEvent::Ready { duration_secs } => {
                self.inner.playback.update(|playback| {
                    if duration_secs > 0.0 {
                        playback.duration = duration_secs;
                    }
                    playback.buffering = false;
                });
            }
            PlayerEvent::Playing => {
                self.inner.playback.update(|playback| {
                    playback.sounding = true;
                    playback.buffering = false;
                });
                media::set_playing(true);
            }
            PlayerEvent::Paused => {
                self.inner.playback.update(|playback| {
                    playback.sounding = false;
                });
            }
            PlayerEvent::Progress {
                position_secs,
                duration_secs,
            } => {
                self.inner.playback.update(|playback| {
                    playback.position = position_secs;
                    if duration_secs > 0.0 {
                        playback.duration = duration_secs;
                    }
                });
                self.note_playback();
            }
            PlayerEvent::Buffering(buffering) => {
                self.inner.playback.update(|playback| {
                    playback.buffering = buffering;
                });
            }
            PlayerEvent::Ended => {
                // The track ended by itself: the reducer decides what that
                // means for the queue (repeat one replays it, otherwise on).
                self.inner.queue.update(|queue| {
                    queue.advance();
                });
                self.carry_out();
            }
            PlayerEvent::Failed => {
                // This stream cannot be played: step over it, the way the
                // queue steps over a row it cannot play.
                *self.inner.loaded.borrow_mut() = None;
                self.inner.queue.update(|queue| {
                    queue.next();
                });
                let playing = self.inner.queue.with(|queue| queue.playing());
                if playing {
                    self.carry_out();
                } else {
                    self.inner.notice.set(Some("这一首暂时播放不了".to_owned()));
                    self.inner.playback.update(|playback| {
                        playback.sounding = false;
                        playback.buffering = false;
                    });
                    media::set_playing(false);
                }
            }
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

/// How a server introduces itself, for the settings page: its own name and
/// version, never an address.
fn describe(info: &ServerInfo) -> String {
    let name = if info.kind.is_empty() {
        "Sonust".to_owned()
    } else {
        let mut chars = info.kind.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => "Sonust".to_owned(),
        }
    };
    if info.server_version.is_empty() {
        name
    } else {
        format!("{name} {}", info.server_version)
    }
}

/// A server address as the settings page names it: the listener's own
/// `host:port`, without the scheme they did not have to think about. Only
/// the settings page ever shows it — no other screen names an address.
fn address_of(server: &str) -> String {
    let trimmed = server.trim().trim_end_matches('/');
    for scheme in ["https://", "http://"] {
        if trimmed.len() >= scheme.len() && trimmed[..scheme.len()].eq_ignore_ascii_case(scheme) {
            return trimmed[scheme.len()..].to_owned();
        }
    }
    trimmed.to_owned()
}

/// Which of the quiet sentences a failed request earns.
fn connection_state_of(error: &SonustError) -> ConnectionState {
    match error.kind() {
        Kind::Auth => ConnectionState::AuthRefused,
        Kind::Unreachable | Kind::Unsupported => ConnectionState::Unreachable,
        Kind::Protocol | Kind::Http => ConnectionState::Unreachable,
        _ => ConnectionState::Trouble,
    }
}

/// `m:ss`, the way the design writes a length.
pub fn duration(secs: f32) -> String {
    let secs = if secs.is_finite() && secs > 0.0 {
        secs as u32
    } else {
        0
    };
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// Now, in seconds since the Unix epoch: what a scrobble is timestamped with.
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::element::Runtime;
    use sleeve_core::mock;

    /// Signals belong to an engine's reactive graph: on the engine thread a
    /// runner enters it, and here the test does.
    fn with_runtime<T>(f: impl FnOnce() -> T) -> T {
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        f()
    }

    #[test]
    fn a_duration_is_written_as_a_track_length() {
        assert_eq!(duration(0.0), "0:00");
        assert_eq!(duration(9.4), "0:09");
        assert_eq!(duration(249.0), "4:09");
        assert_eq!(duration(600.6), "10:00");
        assert_eq!(duration(f32::NAN), "0:00");
        assert_eq!(duration(-5.0), "0:00");
    }

    #[test]
    fn the_state_starts_on_the_listen_tab_with_nothing_connected() {
        with_runtime(|| {
            let state = AppState::new();
            assert_eq!(state.tab(), Tab::Listen);
            assert_eq!(state.group(), LibraryGroup::Songs);
            assert_eq!(state.route(), Route::Main);
            assert_eq!(state.connection(), ConnectionState::Unconfigured);
            assert!(!state.playing());
            assert!(!state.mini_visible());
            assert_eq!(state.now(), None);
            assert!(state.library().is_empty());
        });
    }

    #[test]
    fn every_failure_has_one_quiet_sentence_and_no_address() {
        for state in [
            ConnectionState::Unconfigured,
            ConnectionState::AuthRefused,
            ConnectionState::Unreachable,
            ConnectionState::Trouble,
        ] {
            let sentence = state.sentence().expect("a sentence");
            assert!(!sentence.contains("http"), "{sentence}");
            assert!(!sentence.contains(':'), "no error codes: {sentence}");
            assert!(!sentence.chars().any(|c| c.is_ascii_digit()), "{sentence}");
        }
        assert_eq!(
            ConnectionState::Ready {
                server: "Sonust".to_owned()
            }
            .sentence(),
            None
        );
        assert_eq!(ConnectionState::Connecting.sentence(), None);
        assert!(
            ConnectionState::Ready {
                server: String::new()
            }
            .is_connected()
        );
    }

    #[test]
    fn a_refused_login_and_a_silent_server_read_differently() {
        assert_eq!(
            connection_state_of(&SonustError::from_code(44, "invalid API key")),
            ConnectionState::AuthRefused
        );
        assert_eq!(
            connection_state_of(&SonustError::new(Kind::Unreachable, "")),
            ConnectionState::Unreachable
        );
        assert_eq!(
            connection_state_of(&SonustError::from_code(70, "gone")),
            ConnectionState::Trouble
        );
    }

    #[test]
    fn a_server_introduces_itself_by_name_and_version() {
        let info = ServerInfo {
            version: "1.16.1".to_owned(),
            kind: "sonust".to_owned(),
            server_version: "0.1.0".to_owned(),
            open_subsonic: true,
        };
        assert_eq!(describe(&info), "Sonust 0.1.0");
        let bare = ServerInfo::default();
        assert_eq!(describe(&bare), "Sonust");
    }

    #[test]
    fn playing_a_row_starts_the_queue_and_shows_it_in_the_mini_player() {
        with_runtime(|| {
            let state = AppState::new();
            let library = mock::library();
            let row_three = library.songs[3].clone();
            state.play_tracks(library.songs.clone(), 3);

            assert!(state.playing());
            assert!(state.mini_visible());
            let now = state.now().expect("something is playing");
            assert!(now.playing);
            assert_eq!(now.title, row_three.title);
            assert_eq!(now.mark, row_three.mark());
            // Nothing is loaded (no server in a test), so nothing sounds and a
            // quiet line says the stream needs a connection.
            assert!(!state.playback().sounding);
            assert_eq!(state.notice().as_deref(), Some("这一首要联网才能播放"));
        });
    }

    #[test]
    fn pausing_keeps_the_mini_player_and_the_track() {
        with_runtime(|| {
            let state = AppState::new();
            let library = mock::library();
            state.play_tracks(library.songs.clone(), 0);
            state.pause();

            assert!(!state.playing());
            assert!(state.mini_visible());
            let now = state.now().expect("the track stays");
            assert!(!now.playing);
        });
    }

    #[test]
    fn clearing_the_queue_takes_the_mini_player_away_too() {
        with_runtime(|| {
            let state = AppState::new();
            let library = mock::library();
            state.play_tracks(library.songs.clone(), 0);
            assert!(state.mini_visible());
            assert_eq!(state.queue_upcoming().len(), library.songs.len() - 1);

            state.queue_clear();

            assert_eq!(state.queue_snapshot().len(), 0);
            assert_eq!(state.now(), None);
            assert!(state.queue_upcoming().is_empty());
            // An emptied queue leaves no empty bar behind.
            assert!(!state.mini_visible());
        });
    }

    #[test]
    fn a_queue_row_asks_by_track_and_not_by_the_number_it_was_drawn_with() {
        with_runtime(|| {
            let state = AppState::new();
            let library = mock::library();
            state.play_tracks(library.songs.clone(), 0);
            let second = library.songs[1].id.0.clone();
            let fourth = library.songs[3].id.0.clone();
            let fifth = library.songs[4].id.0.clone();

            // Take the second track out: every row after it moves up one, so a
            // row that had kept the number it was drawn with would act on its
            // neighbour.
            state.queue_remove_track(&second);
            assert_eq!(state.queue_snapshot().len(), library.songs.len() - 1);
            assert!(state.queue_upcoming().iter().all(|(_, t)| t.id.0 != second));

            state.queue_play_next_track(&fourth);
            let upcoming = state.queue_upcoming();
            assert_eq!(upcoming[0].1.id.0, fourth, "the fourth is next now");

            state.jump_to_track(&fifth);
            assert_eq!(state.now().map(|now| now.id), Some(fifth));
        });
    }

    #[test]
    fn next_and_previous_walk_the_queue_the_reducer_built() {
        with_runtime(|| {
            let state = AppState::new();
            let library = mock::library();
            state.play_tracks(library.songs.clone(), 0);
            state.next();
            assert_eq!(state.now().unwrap().title, library.songs[1].title);
            state.next();
            assert_eq!(state.now().unwrap().title, library.songs[2].title);
            state.previous();
            assert_eq!(state.now().unwrap().title, library.songs[1].title);
        });
    }

    #[test]
    fn shuffle_and_repeat_are_the_reducers_own_state() {
        with_runtime(|| {
            let state = AppState::new();
            let library = mock::library();
            state.play_tracks(library.songs.clone(), 0);
            state.toggle_shuffle();
            assert!(state.shuffle());
            // The track playing stays playing.
            assert_eq!(state.now().unwrap().title, library.songs[0].title);
            state.toggle_shuffle();
            assert!(!state.shuffle());

            assert_eq!(state.repeat(), Repeat::Off);
            state.cycle_repeat();
            assert_eq!(state.repeat(), Repeat::All);
            state.cycle_repeat();
            assert_eq!(state.repeat(), Repeat::One);
        });
    }

    #[test]
    fn choosing_a_library_group_and_an_album_route() {
        with_runtime(|| {
            let state = AppState::new();
            state.set_group(LibraryGroup::Albums);
            assert_eq!(state.group(), LibraryGroup::Albums);
            // Without a connection there is nothing to fetch, and the album
            // page is never opened: the grid that opens it is not shown.
            state.open_album("al-1");
            assert_eq!(state.route(), Route::Main);
            assert_eq!(state.album_state(), AlbumState::Loading);
        });
    }

    #[test]
    fn a_connection_missing_a_credential_is_not_a_connection() {
        with_runtime(|| {
            let state = AppState::new();
            state.set_server("http://10.0.0.2:4533");
            state.set_user("admin");
            state.save_settings();
            assert_eq!(state.connection(), ConnectionState::Unconfigured);
        });
    }

    /// A queue as the Android host reports it: `restored` says whether it is
    /// the live player or a record of one the system killed.
    fn snapshot(restored: bool) -> host::Snapshot {
        host::Snapshot {
            rev: 7,
            tracks: mock::library().songs.into_iter().take(3).collect(),
            cursor: 1,
            repeat: Repeat::One,
            shuffle: true,
            playing: !restored,
            duration_ms: 30_000,
            position_ms: 12_500,
            restored,
        }
    }

    #[test]
    fn a_queue_the_host_remembered_comes_back_stopped_where_it_stopped() {
        with_runtime(|| {
            let state = AppState::new();
            let expected = snapshot(true);
            state.restore(&expected);

            // The queue, the track under the cursor and the mode all came back.
            assert!(state.mini_visible());
            assert!(!state.playing(), "a remembered queue is not sounding");
            let now = state.now().expect("a track to show");
            assert_eq!(now.title, expected.tracks[1].title);
            assert!(!now.playing);
            assert_eq!(state.queue_snapshot().len(), 3);
            assert!(state.shuffle());
            assert_eq!(state.repeat(), Repeat::One);
            assert_eq!(state.playback().position, 12.5);

            // The host holds no player for this queue: the next plan has to
            // carry the items, and the position to resume at.
            assert_eq!(state.inner.host_rev.get(), 0);
            assert_eq!(state.inner.restore_seek.get(), Some(12_500));
        });
    }

    #[test]
    fn a_queue_the_host_is_playing_is_not_sent_back_to_it() {
        with_runtime(|| {
            let state = AppState::new();
            state.restore(&snapshot(false));

            // The host is playing it: it already has the queue, and there is
            // nothing to seek.
            assert!(state.inner.host_rev.get() > 0);
            assert_eq!(state.inner.restore_seek.get(), None);
            assert!(state.playback().sounding);
        });
    }

    #[test]
    fn the_clear_button_asks_once_and_then_forgets_the_connection() {
        with_runtime(|| {
            let state = AppState::new();
            state.set_server("http://10.0.0.2:4533");
            state.set_user("admin");
            state.set_key("a-key");

            state.press_clear();
            assert!(state.confirming_clear(), "one tap only asks");
            assert_eq!(state.form_server(), "http://10.0.0.2:4533");

            state.press_clear();
            assert!(!state.confirming_clear());
            assert_eq!(state.form_server(), "");
            assert_eq!(state.form_user(), "");
            assert_eq!(state.form_key(), "");
            assert_eq!(state.connection(), ConnectionState::Unconfigured);
        });
    }

    // ── moving to another server ──────────────────────────────────────────

    fn connection(server: &str, key: &str) -> Connection {
        Connection {
            server: server.to_owned(),
            user: "admin".to_owned(),
            api_key: key.to_owned(),
            password: String::new(),
        }
    }

    #[test]
    fn moving_to_another_server_takes_the_old_library_and_the_old_queue_away() {
        with_runtime(|| {
            let state = AppState::new();
            // The first connection is where the app starts: nothing to undo.
            state.connect(connection("http://10.0.0.1:4533", "one"));
            let library = mock::library();
            state.apply_library(library.clone(), state.inner.generation.get());
            state.set_starred(&library.songs[0].id.0, true);
            state.enqueue(&library.songs[0]);

            assert!(!state.library().is_empty());
            assert!(!state.songs_ordered().is_empty());
            assert!(state.is_starred(&library.songs[0].id.0));
            assert_eq!(state.queue_snapshot().len(), 1);
            assert!(state.now().is_some());

            // Another server: the screens have nothing from the first one,
            // on the very call that starts the connection — not when the new
            // one answers.
            state.connect(connection("https://music.example", "two"));
            assert!(state.library().is_empty());
            assert!(state.songs_ordered().is_empty());
            assert!(!state.is_starred(&library.songs[0].id.0), "stars of it too");
            assert_eq!(state.now(), None);
            assert_eq!(state.queue_snapshot().len(), 0);
            assert!(!state.mini_visible(), "no empty bar behind the old one");
            assert_eq!(state.connection(), ConnectionState::Connecting);
            assert_eq!(state.connected_host().as_deref(), Some("music.example"));
        });
    }

    #[test]
    fn a_new_credential_for_the_same_server_leaves_the_queue_alone() {
        with_runtime(|| {
            let state = AppState::new();
            state.connect(connection("http://10.0.0.1:4533", "one"));
            let library = mock::library();
            state.enqueue(&library.songs[0]);
            assert_eq!(state.queue_snapshot().len(), 1);

            // Same server, same listener, a new key: the queue is that
            // server's music still, so it is not thrown away.
            state.connect(connection("http://10.0.0.1:4533", "two"));
            assert_eq!(state.queue_snapshot().len(), 1);
            assert_eq!(
                state.now().map(|now| now.id),
                Some(library.songs[0].id.0.clone())
            );
            assert!(state.library().is_empty(), "read again for the new key");
        });
    }

    #[test]
    fn a_library_that_arrives_after_the_listener_moved_on_is_dropped() {
        with_runtime(|| {
            let state = AppState::new();
            state.connect(connection("http://10.0.0.1:4533", "one"));
            let old = state.inner.generation.get();
            state.connect(connection("https://music.example", "two"));
            let new = state.inner.generation.get();
            assert_ne!(old, new);
            assert!(state.is_stale(old));
            assert!(!state.is_stale(new));

            // The first server's library turns up late: it is not put on the
            // screens of the server the listener is on now.
            assert!(!state.apply_library(mock::library(), old));
            assert!(state.library().is_empty());
            assert!(state.songs_ordered().is_empty());

            // The connection the app is on now still lands.
            assert!(state.apply_library(mock::library(), new));
            assert!(!state.library().is_empty());
            assert!(!state.songs_ordered().is_empty());
        });
    }

    #[test]
    fn a_test_of_an_unsaved_server_says_it_has_not_switched() {
        with_runtime(|| {
            let state = AppState::new();
            state.set_server("http://10.0.0.1:4533");
            state.set_user("admin");
            state.set_key("one");
            state.connect(state.form_connection());
            assert!(!state.test_would_switch(), "the form is what is saved");

            // The listener types another server, tests it, and has not saved:
            // the app is still on the first one, and the page has to say so.
            state.set_server("https://music.example");
            assert!(state.test_would_switch());
            assert_eq!(state.connected_host().as_deref(), Some("10.0.0.1:4533"));

            // Another listener on the same server is a different library too.
            state.set_server("http://10.0.0.1:4533");
            state.set_user("someone-else");
            assert!(state.test_would_switch());
        });
    }

    #[test]
    fn an_address_is_named_without_its_scheme() {
        assert_eq!(address_of("http://10.0.0.1:4533"), "10.0.0.1:4533");
        assert_eq!(address_of("https://music.example/"), "music.example");
        assert_eq!(address_of("HTTPS://Music.Example"), "Music.Example");
        assert_eq!(address_of("music.example"), "music.example");
        assert_eq!(address_of("  http://a.b  "), "a.b");
    }

    #[test]
    fn forgetting_the_connection_takes_its_queue_away_too() {
        with_runtime(|| {
            let state = AppState::new();
            state.connect(connection("http://10.0.0.1:4533", "one"));
            let library = mock::library();
            state.enqueue(&library.songs[0]);
            assert!(state.now().is_some());

            state.forget_connection();
            assert_eq!(state.now(), None);
            assert_eq!(state.queue_snapshot().len(), 0);
            assert!(!state.mini_visible());
            assert_eq!(state.connected_host(), None);
        });
    }
}
