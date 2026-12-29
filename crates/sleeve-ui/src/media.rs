//! The system's media controls.
//!
//! nsh's media session is what the lock screen, the notification shade, a
//! headset's play button and a car's controls talk to. On Android it is a
//! `MediaSession` with a `MediaStyle` notification; on a desktop it is the
//! system's own now-playing panel. The app tells it what is playing and how
//! playback stands, and hears the transport keys back through
//! [`action_handler`].
//!
//! Every call here is guarded: a unit test drives [`crate::state::AppState`]
//! with no engine running, and outside an engine there is no media session to
//! tell (`try_os` is the documented probe for that). Nothing in this module
//! reaches a platform API without one.

use nsh_core::prelude::*;

/// Whether an engine is running, and so whether there is a platform to tell.
fn running() -> bool {
    nsh_core::element::try_os().is_some()
}

/// What is playing.
pub fn now_playing(title: &str, artist: &str, album: &str) {
    if !running() {
        return;
    }
    set_media_metadata(MediaMetadata::new(title).artist(artist).album(album));
}

/// What is playing, forgotten.
pub fn nothing_playing() {
    if !running() {
        return;
    }
    set_media_metadata(None);
}

/// Whether sound is coming out.
pub fn set_playing(playing: bool) {
    if !running() {
        return;
    }
    set_media_playback_state(if playing {
        MediaSessionPlaybackState::Playing
    } else {
        MediaSessionPlaybackState::Paused
    });
}

/// Hands a transport key to `handler` for as long as this owner lives.
pub fn action_handler(action: MediaSessionAction, handler: impl Fn() + 'static) {
    if !running() {
        return;
    }
    set_media_action_handler(action, handler);
}
