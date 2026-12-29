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
use std::future::Future;
use std::rc::Rc;

use nsh_core::JsonValue;
use nsh_core::prelude::*;
use sleeve_core::{AlbumDetail, Library, Queue, Repeat, SearchResults, Track};
use sleeve_sonust::{Kind, Secret, ServerInfo, SonustError, Target};
use sleeve_store::{CONNECTION_KEY, Connection, Store, encode};

use crate::api::Api;
use crate::host;
use crate::icons::Icon;
use crate::media;
use crate::player::{PlayerEvent, PlayerHost};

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
    search: Signal<SearchState>,
    album: Signal<AlbumState>,
    notice: Signal<Option<String>>,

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
                search: signal(SearchState::Idle),
                album: signal(AlbumState::Loading),
                notice: signal(None),
                queue: signal_with(Queue::new(Vec::new()), SignalEquals::Never),
                started: signal(false),
                playback: signal(Playback::default()),
                host: signal(false),
                queue_rev: Cell::new(1),
                host_rev: Cell::new(0),
                loaded: RefCell::new(None),
                restore_seek: Cell::new(None),
                form_server: signal(String::new()),
                form_user: signal(String::new()),
                form_key: signal(String::new()),
                formpassword: signal(String::new()),
                testing: signal(false),
                test_result: signal(None),
                confirming_clear: signal(false),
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
        self.inner
            .formpassword
            .set(connection.password.clone());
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
        // exactly the way the host's playlist does.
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
        self.inner.host_rev.set(if snapshot.restored { 0 } else { rev });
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
        self.inner.route.set(route);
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

    /// Whether anything has played: the mini player shows from then on.
    pub fn mini_visible(&self) -> bool {
        self.inner.started.get() || self.playing()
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
        self.inner.connection.set(ConnectionState::Connecting);

        let state = self.clone();
        app_task(async move {
            match api.ping().await {
                Ok(info) => {
                    let server = describe(&info);
                    state
                        .inner
                        .connection
                        .set(ConnectionState::Ready { server });
                    state.load_library(api, info).await;
                }
                Err(error) => {
                    state.inner.connection.set(connection_state_of(&error));
                }
            }
        });
    }

    async fn load_library(&self, api: Rc<Api>, info: ServerInfo) {
        match api.library(&info).await {
            Ok(library) => {
                let songs = library.songs.len();
                let albums = library.albums.len();
                self.inner.library.set(Rc::new(library));
                self.inner.notice.set(None);
                let _ = (songs, albums);
            }
            Err(error) => {
                self.inner.connection.set(connection_state_of(&error));
            }
        }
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
        self.inner.library.set(Rc::new(Library::empty()));
        self.inner.search.set(SearchState::Idle);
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
            state.inner.album.set(next);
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
        let state = self.clone();
        app_task(async move {
            let info = api.ping().await.unwrap_or_default();
            state.load_library(api, info).await;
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

    /// One more revision of the queue: the next plan carries its tracks.
    fn bump_rev(&self) {
        self.inner.queue_rev.set(self.inner.queue_rev.get() + 1);
    }

    /// Carries out what the reducer just decided: load and start the track it
    /// moved to, resume the one already loaded, or stop.
    fn carry_out(&self) {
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
                    host::track_json(track, &url, art.as_deref())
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

        let Some(cursor) = state.cursor else {
            return;
        };
        // The host moved the queue: a media key, the lock screen, or the end
        // of a track, which is the host carrying out the plan the reducer
        // gave it. The queue follows to where it is — without deciding
        // anything, and without sending the host a plan back.
        self.inner.queue.update(|queue| {
            queue.follow(cursor, state.playing);
        });
        self.inner.started.set(true);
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
}
