//! The Android host, as the app sees it: the player and the encrypted store.
//!
//! Two builds of Sleeve reach a phone:
//!
//! * `apps/android` — the app itself: a thin Android host that embeds this
//!   nsh app and adds Media3's `ExoPlayer` in a foreground
//!   `MediaSessionService`. That service is what keeps the music going when
//!   the screen is off and the app is in the background, and it is where the
//!   credentials are sealed with an Android Keystore key ([`vault_load`],
//!   [`vault_save`], [`vault_clear`]).
//! * `nsh package --target android` — the plain nsh runtime, with nsh's own
//!   `audio_player` ([`crate::player`]). Nothing answers on the host channel
//!   there: the app falls back to that player, and to `sleeve-store`'s file
//!   for its credentials.
//!
//! The channel between this app and its Android host is nsh's host channel:
//! the app calls `player.hello` and `player.sync`, the host sends
//! `player.state`. Everything on it is JSON, versioned by [`PROTOCOL`].
//!
//! What crosses, and why:
//!
//! * The app sends the **plan** the `sleeve-core` reducer decided: the play
//!   order, where the cursor is, the repeat mode and whether it plays — with
//!   a stream URL and a cover URL per track, because the host has to be able
//!   to move on when the app is gone.
//! * The host sends what only the decoder knows: whether it sounds, where it
//!   is, how long the track is, and — after a media key, a lock screen
//!   control or the end of a track — which track it is on now. When the
//!   process was killed and the app opened again, what it answers is the
//!   queue the last process left, with `"restored": true`.
//! * The credentials and the playback queue travel through the host's
//!   encrypted store as opaque strings ([`vault_load`] and friends): the app
//!   decides what they mean, the host only seals them.
//!
//! Neither direction logs anything, and no credential crosses except inside
//! the stream and cover URLs the host loads itself.

use nsh_core::JsonValue;
use nsh_core::prelude::host_call;
use serde_json::json;
use sleeve_core::{AlbumId, Repeat, Track, TrackId};

/// The revision of this channel: a host of another one is not spoken to.
pub const PROTOCOL: i64 = 1;

/// The revision of the encrypted store's calls.
pub const VAULT_PROTOCOL: i64 = 1;

/// The value held under `key` in the host's encrypted store, when it holds
/// one. `None` where there is no host (the plain nsh runtime, a desktop), or
/// where the host could not open the record.
pub async fn vault_load(key: &str) -> Option<String> {
    let answer = host_call("vault.load", json!({ "v": VAULT_PROTOCOL, "key": key }))
        .await
        .ok()?;
    if answer.get("v").and_then(JsonValue::as_i64).unwrap_or(0) != VAULT_PROTOCOL {
        return None;
    }
    answer
        .get("value")
        .and_then(JsonValue::as_str)
        .map(str::to_owned)
}

/// Seals `value` into the host's encrypted store under `key`. Whether it was
/// kept; `false` everywhere there is no host.
pub async fn vault_save(key: &str, value: &str) -> bool {
    let answer = host_call(
        "vault.save",
        json!({ "v": VAULT_PROTOCOL, "key": key, "value": value }),
    )
    .await
    .ok();
    kept(answer.as_ref())
}

/// Forgets the value under `key`.
pub async fn vault_clear(key: &str) -> bool {
    let answer = host_call("vault.clear", json!({ "v": VAULT_PROTOCOL, "key": key }))
        .await
        .ok();
    kept(answer.as_ref())
}

/// Whether the host said it did what was asked.
fn kept(answer: Option<&JsonValue>) -> bool {
    answer.is_some_and(|answer| {
        answer.get("v").and_then(JsonValue::as_i64).unwrap_or(0) == VAULT_PROTOCOL
            && answer
                .get("ok")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false)
    })
}

/// The revision of the disk cache's calls.
pub const CACHE_PROTOCOL: i64 = 1;

/// How much audio the host has cached, in bytes and in entries. `None` where
/// there is no host to ask (the plain nsh runtime, a desktop).
pub async fn cache_stats() -> Option<CacheStats> {
    let answer = host_call("cache.stats", json!({ "v": CACHE_PROTOCOL }))
        .await
        .ok()?;
    stats_of(&answer)
}

/// Empties the host's disk cache. Whether it was emptied; `false` where there
/// is no host.
pub async fn cache_clear() -> bool {
    let answer = host_call("cache.clear", json!({ "v": CACHE_PROTOCOL }))
        .await
        .ok();
    answer.is_some_and(|answer| {
        answer.get("v").and_then(JsonValue::as_i64).unwrap_or(0) == CACHE_PROTOCOL
            && answer
                .get("ok")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false)
    })
}

/// What the host's cache holds: the audio already on the phone, which is what
/// makes a weak network or no network at all survivable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CacheStats {
    /// How many bytes of audio are on disk.
    pub bytes: u64,
    /// How many entries (tracks, or parts of tracks) they are in.
    pub entries: u64,
}

/// Reads a `cache.stats` (or `cache.clear`) answer.
pub fn stats_of(answer: &JsonValue) -> Option<CacheStats> {
    if answer.get("v").and_then(JsonValue::as_i64).unwrap_or(0) != CACHE_PROTOCOL {
        return None;
    }
    Some(CacheStats {
        bytes: answer.get("bytes").and_then(JsonValue::as_u64).unwrap_or(0),
        entries: answer
            .get("entries")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0),
    })
}

/// One track of the plan: everything the host needs to play it and to show it
/// in the system's media controls, and everything the app needs to rebuild
/// its queue from the host after it was killed and launched again.
///
/// `ck` is the key the host's disk cache keeps this track's audio under. It
/// is made by [`sleeve_sonust::Target::cache_key`] — the track's id and the
/// format, with a hash of which library it came from — and is **not** derived
/// from `url`, which carries the credentials: a cache index full of stream
/// URLs would be the listener's API key written to disk in the clear.
pub fn track_json(track: &Track, url: &str, art: Option<&str>, ck: Option<&str>) -> JsonValue {
    json!({
        "id": track.id.0,
        "url": url,
        "art": art,
        "ck": ck,
        "title": track.title,
        "artist": track.artist,
        "album": track.album,
        "albumId": track.album_id.0,
        "cover": track.cover_id,
        "durationMs": track.duration_secs as u64 * 1000,
        "playable": track.playable,
    })
}

/// Reads back one track [`track_json`] wrote.
pub fn track_of(value: &JsonValue) -> Option<Track> {
    let text = |key: &str| value.get(key).and_then(JsonValue::as_str);
    let id = text("id")?;
    if id.is_empty() {
        return None;
    }
    Some(Track {
        id: TrackId::new(id),
        title: text("title").unwrap_or_default().to_owned(),
        artist: text("artist").unwrap_or_default().to_owned(),
        album: text("album").unwrap_or_default().to_owned(),
        album_id: AlbumId::new(text("albumId").unwrap_or_default()),
        cover_id: text("cover").map(str::to_owned),
        duration_secs: value
            .get("durationMs")
            .and_then(JsonValue::as_u64)
            .map(|ms| (ms / 1000) as u32)
            .unwrap_or(0),
        playable: value
            .get("playable")
            .and_then(JsonValue::as_bool)
            .unwrap_or(true),
    })
}

/// The plan: what the host should be playing, one revision at a time.
///
/// `items` is `None` when the queue itself did not change, so a pause or a
/// skip sends a few dozen bytes rather than a library's worth of tracks.
pub fn plan(
    rev: u64,
    items: Option<&[JsonValue]>,
    cursor: usize,
    repeat: Repeat,
    shuffle: bool,
    playing: bool,
    seek_ms: Option<u64>,
) -> JsonValue {
    let repeat = match repeat {
        Repeat::Off => "off",
        Repeat::All => "all",
        Repeat::One => "one",
    };
    let mut plan = json!({
        "v": PROTOCOL,
        "rev": rev,
        "cursor": cursor,
        "repeat": repeat,
        "shuffle": shuffle,
        "playing": playing,
    });
    if let Some(items) = items {
        plan["items"] = JsonValue::Array(items.to_vec());
    }
    if let Some(seek) = seek_ms {
        plan["seekMs"] = json!(seek);
    }
    plan
}

/// Tells the host to forget what it was playing.
pub fn cleared(rev: u64) -> JsonValue {
    json!({
        "v": PROTOCOL,
        "rev": rev,
        "clear": true,
        "cursor": 0,
        "repeat": "off",
        "playing": false,
    })
}

/// What the host reports while it plays.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HostState {
    /// Whether the decoder sounds.
    pub playing: bool,
    /// Which item of the plan's play order it is on; `None` when the host has
    /// no queue at all.
    pub cursor: Option<usize>,
    /// How far into the track, in milliseconds.
    pub position_ms: u64,
    /// How long the track is, in milliseconds; `0` until the host knows.
    pub duration_ms: u64,
    /// Whether it is waiting for data.
    pub buffering: bool,
}

/// Reads a `player.state` event.
pub fn state_of(data: &JsonValue) -> Option<HostState> {
    // A host of another protocol revision may put other things here; a
    // message of the wrong shape is one to ignore rather than guess at.
    if data.get("v").and_then(JsonValue::as_i64).unwrap_or(0) != PROTOCOL {
        return None;
    }
    let number = |key: &str| data.get(key).and_then(JsonValue::as_u64).unwrap_or(0);
    Some(HostState {
        playing: data
            .get("playing")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
        cursor: data
            .get("cursor")
            .and_then(JsonValue::as_i64)
            .filter(|cursor| *cursor >= 0)
            .map(|cursor| cursor as usize),
        position_ms: number("positionMs"),
        duration_ms: number("durationMs"),
        buffering: data
            .get("buffering")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
    })
}

/// What the host was playing when the app asked: enough to put the screen
/// back where the music is, after the app was killed while the service kept
/// playing.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// The plan revision the host holds.
    pub rev: u64,
    /// The tracks, already in the play order.
    pub tracks: Vec<Track>,
    /// Where in that order it is.
    pub cursor: usize,
    /// The end-of-queue mode.
    pub repeat: Repeat,
    /// Whether shuffle was on when the plan was made.
    pub shuffle: bool,
    /// Whether it is playing.
    pub playing: bool,
    /// How long the plan is, in milliseconds.
    pub duration_ms: u64,
    /// How far into the plan, in milliseconds.
    pub position_ms: u64,
    /// Whether this is a queue the host remembered from a process the system
    /// killed (`true`), rather than one it is playing right now. A restored
    /// queue is a record, not a player: nothing sounds until the listener asks.
    pub restored: bool,
}

/// Reads the answer to `player.hello`, when the host has a queue.
pub fn snapshot_of(hello: &JsonValue) -> Option<Snapshot> {
    if hello.get("v").and_then(JsonValue::as_i64).unwrap_or(0) != PROTOCOL {
        return None;
    }
    let items = hello.get("items")?.as_array()?;
    if items.is_empty() {
        return None;
    }
    let tracks: Vec<Track> = items.iter().filter_map(track_of).collect();
    if tracks.len() != items.len() {
        return None;
    }
    let repeat = match hello.get("repeat").and_then(JsonValue::as_str) {
        Some("all") => Repeat::All,
        Some("one") => Repeat::One,
        _ => Repeat::Off,
    };
    let cursor = hello.get("cursor").and_then(JsonValue::as_u64).unwrap_or(0) as usize;
    Some(Snapshot {
        rev: hello.get("rev").and_then(JsonValue::as_u64).unwrap_or(1),
        tracks,
        cursor: cursor.min(items.len() - 1),
        repeat,
        shuffle: hello
            .get("shuffle")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
        playing: hello
            .get("playing")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
        duration_ms: hello
            .get("durationMs")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0),
        position_ms: hello
            .get("positionMs")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0),
        restored: hello
            .get("restored")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false),
    })
}

/// Asks the host whether it is there and what it is playing. `None` where
/// nothing embeds the app (a desktop, or the plain nsh runtime on a phone).
pub async fn hello() -> Option<JsonValue> {
    host_call("player.hello", json!({ "v": PROTOCOL }))
        .await
        .ok()
}

/// Hands the host one revision of the plan.
pub async fn sync(plan: JsonValue) {
    // A host that went away (`Unavailable`) or refused the call needs nothing
    // from us here: the app falls back to nsh's own player, and the screen
    // keeps drawing what the reducer decided.
    let _ = host_call("player.sync", plan).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> Track {
        Track {
            id: TrackId::new(id),
            title: format!("Title {id}"),
            artist: "Artist".to_owned(),
            album: "Album".to_owned(),
            album_id: AlbumId::new("al-1"),
            cover_id: Some("al-1".to_owned()),
            duration_secs: 249,
            playable: true,
        }
    }

    #[test]
    fn a_cache_answer_is_read_only_at_this_revision() {
        let stats = stats_of(&json!({ "v": CACHE_PROTOCOL, "bytes": 9_005_564, "entries": 2 }))
            .expect("a cache answer");
        assert_eq!(stats.bytes, 9_005_564);
        assert_eq!(stats.entries, 2);

        // An empty cache says so with zeros, not with silence.
        let empty = stats_of(&json!({ "v": CACHE_PROTOCOL, "bytes": 0, "entries": 0 })).unwrap();
        assert_eq!(empty, CacheStats::default());

        // A host of another revision is not read.
        assert!(stats_of(&json!({ "v": 2, "bytes": 1 })).is_none());
    }

    #[test]
    fn a_track_makes_the_round_trip_through_the_host() {
        let original = track("tr-7");
        let json = track_json(
            &original,
            "http://10.0.0.2:4533/rest/stream.view?id=tr-7",
            Some("http://10.0.0.2:4533/rest/getCoverArt.view?id=al-1"),
            Some("sleeve:v1:0123456789abcdef:tr-7:mp3"),
        );
        assert_eq!(json["url"], "http://10.0.0.2:4533/rest/stream.view?id=tr-7");
        assert_eq!(json["durationMs"], 249_000);
        // The cache key is its own field and carries nothing from the URL.
        assert_eq!(json["ck"], "sleeve:v1:0123456789abcdef:tr-7:mp3");
        assert_eq!(track_of(&json).as_ref(), Some(&original));

        // A row with no id is no track. A track that was persisted and came
        // back has no cache key: the app rebuilds it from the connection.
        assert_eq!(track_of(&json!({ "title": "no id" })), None);
        assert_eq!(
            track_of(&track_json(&original, "", None, None)).as_ref(),
            Some(&original)
        );
    }

    #[test]
    fn a_plan_sends_its_items_only_when_the_queue_changed() {
        let items = vec![track_json(&track("tr-1"), "http://h/s?id=1", None, None)];
        let full = plan(4, Some(&items), 0, Repeat::All, true, true, None);
        assert_eq!(full["v"], PROTOCOL);
        assert_eq!(full["rev"], 4);
        assert_eq!(full["repeat"], "all");
        assert_eq!(full["playing"], true);
        assert_eq!(full["items"].as_array().map(Vec::len), Some(1));
        assert!(full.get("seekMs").is_none());

        // The same queue, paused: no items, a few bytes.
        let paused = plan(4, None, 2, Repeat::One, false, false, None);
        assert!(paused.get("items").is_none());
        assert_eq!(paused["cursor"], 2);
        assert_eq!(paused["repeat"], "one");
        assert_eq!(paused["playing"], false);

        let seeking = plan(4, None, 2, Repeat::Off, false, true, Some(61_000));
        assert_eq!(seeking["seekMs"], 61_000);
    }

    #[test]
    fn a_state_event_from_another_revision_is_ignored() {
        assert_eq!(state_of(&json!({ "v": 2, "playing": true })), None);
        assert_eq!(state_of(&json!("not an object")), None);

        let state = state_of(&json!({
            "v": PROTOCOL, "playing": true, "cursor": 3,
            "positionMs": 61_500, "durationMs": 249_000, "buffering": false
        }))
        .expect("a state of this revision");
        assert!(state.playing);
        assert_eq!(state.cursor, Some(3));
        assert_eq!(state.position_ms, 61_500);
        assert_eq!(state.duration_ms, 249_000);
        assert!(!state.buffering);

        // A host with nothing loaded says so with a cursor of -1.
        let idle = state_of(&json!({ "v": PROTOCOL, "cursor": -1 })).unwrap();
        assert_eq!(idle.cursor, None);
        assert!(!idle.playing);
    }

    #[test]
    fn a_hello_with_a_queue_rebuilds_the_screen_where_the_music_is() {
        let hello = json!({
            "v": PROTOCOL,
            "rev": 9,
            "items": [
                track_json(&track("tr-2"), "http://h/s?id=2", None, None),
                track_json(&track("tr-5"), "http://h/s?id=5", None, None),
            ],
            "cursor": 1,
            "repeat": "one",
            "shuffle": true,
            "playing": true,
            "positionMs": 12_000,
            "durationMs": 249_000,
        });
        let snapshot = snapshot_of(&hello).expect("a snapshot");
        assert_eq!(snapshot.rev, 9);
        assert_eq!(snapshot.tracks, vec![track("tr-2"), track("tr-5")]);
        assert_eq!(snapshot.cursor, 1);
        assert_eq!(snapshot.repeat, Repeat::One);
        assert!(snapshot.shuffle);
        assert!(snapshot.playing);
        assert_eq!(snapshot.position_ms, 12_000);
        assert!(!snapshot.restored, "a live player's queue is not a record");

        // Nothing loaded: no snapshot to restore, and a hello from another
        // revision is not read at all.
        assert_eq!(snapshot_of(&json!({ "v": PROTOCOL, "items": [] })), None);
        assert_eq!(snapshot_of(&json!({ "v": PROTOCOL })), None);
        assert_eq!(snapshot_of(&json!({ "v": 2, "items": [] })), None);
    }

    #[test]
    fn a_queue_the_host_remembered_says_it_is_a_record_not_a_player() {
        let hello = json!({
            "v": PROTOCOL,
            "rev": 4,
            "items": [
                // A persisted item has no stream URL: the app rebuilds it from
                // the connection, so no credential is ever written down.
                json!({ "id": "tr-3", "title": "Said", "artist": "Björk",
                        "album": "Hollow Chapel", "albumId": "al-3",
                        "cover": "al-3", "durationMs": 30_000, "playable": true }),
            ],
            "cursor": 0,
            "repeat": "off",
            "shuffle": false,
            "playing": false,
            "restored": true,
            "positionMs": 8_500,
            "durationMs": 30_000,
        });
        let snapshot = snapshot_of(&hello).expect("a snapshot");
        assert!(snapshot.restored);
        assert!(!snapshot.playing, "a record does not sound");
        assert_eq!(snapshot.tracks.len(), 1);
        assert_eq!(snapshot.tracks[0].title, "Said");
        assert_eq!(snapshot.position_ms, 8_500);
    }
}
