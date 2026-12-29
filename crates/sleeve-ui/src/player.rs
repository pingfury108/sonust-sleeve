//! The sound: one nsh audio player, and the events it reports as it plays.
//!
//! nsh streams a source (`audio_player`) on the platform's own player — on
//! Android that is `android.media.MediaPlayer`, the system decoder, fed over
//! HTTP. It owns the real clock: the position this module reports every
//! quarter second is the decoder's, not a timer the UI invented.
//!
//! One player per track: a new source is a new player, and the old one is
//! closed at once so two streams never play over each other.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;

use nsh_core::audio::{AudioEvent, PlayerSettings};
use nsh_core::prelude::*;

/// What the player reports while it plays.
#[derive(Debug, Clone, PartialEq)]
pub enum PlayerEvent {
    /// The stream is open: how long it is, when the server said.
    Ready { duration_secs: f32 },
    /// The decoder is sounding.
    Playing,
    /// The decoder is paused.
    Paused,
    /// Where it is, every quarter second while playing and after a seek.
    Progress {
        position_secs: f32,
        duration_secs: f32,
    },
    /// It started or stopped waiting for data.
    Buffering(bool),
    /// It reached the end of the track.
    Ended,
    /// It could not play this source.
    Failed,
}

/// The app's one place of sound.
#[derive(Clone)]
pub struct PlayerHost {
    current: Rc<RefCell<Option<Rc<RefCell<AudioPlayer>>>>>,
    generation: Rc<Cell<u64>>,
}

impl Default for PlayerHost {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerHost {
    /// A host with nothing loaded.
    pub fn new() -> Self {
        Self {
            current: Rc::new(RefCell::new(None)),
            generation: Rc::new(Cell::new(0)),
        }
    }

    /// Loads `url` and starts playing it. `report` hears every event of this
    /// player; a player replaced by a later [`Self::play`] reports nothing
    /// more.
    pub fn play(&self, url: String, report: impl Fn(PlayerEvent) + 'static) {
        self.unload();

        let player = audio_player(&url, PlayerSettings::default());
        let generation = self.generation.get() + 1;
        self.generation.set(generation);

        let shared = Rc::new(RefCell::new(player));
        *self.current.borrow_mut() = Some(Rc::clone(&shared));
        let mine = Rc::clone(&self.generation);

        crate::state::app_task(async move {
            loop {
                let next = NextEvent {
                    player: Rc::clone(&shared),
                }
                .await;
                // A player that was replaced says nothing more, whatever it
                // still had queued.
                if mine.get() != generation {
                    break;
                }
                let Some(event) = next else { break };
                match event {
                    AudioEvent::Load { duration } => report(PlayerEvent::Ready {
                        duration_secs: secs(duration),
                    }),
                    AudioEvent::Playing => report(PlayerEvent::Playing),
                    AudioEvent::Paused => report(PlayerEvent::Paused),
                    AudioEvent::Progress { position, duration } => report(PlayerEvent::Progress {
                        position_secs: secs(Some(position)),
                        duration_secs: secs(duration),
                    }),
                    AudioEvent::Buffer { buffering } => report(PlayerEvent::Buffering(buffering)),
                    AudioEvent::Ended => report(PlayerEvent::Ended),
                    AudioEvent::Failed { .. } => report(PlayerEvent::Failed),
                    _ => {}
                }
            }
        });

        self.with_player(|player| player.play());
    }

    /// Pauses where it is.
    pub fn pause(&self) {
        self.with_player(|player| player.pause());
    }

    /// Resumes from where it paused.
    pub fn resume(&self) {
        self.with_player(|player| player.play());
    }

    /// Moves to `secs` into the track.
    pub fn seek(&self, secs: f32) {
        self.with_player(|player| player.seek(Duration::from_secs_f32(secs.max(0.0))));
    }

    /// Stops and forgets the current source.
    pub fn unload(&self) {
        let previous = self.current.borrow_mut().take();
        // Bumping the generation first means the old player's task, waking on
        // the close, stays quiet.
        self.generation.set(self.generation.get() + 1);
        if let Some(shared) = previous {
            if let Ok(player) = shared.try_borrow() {
                player.close();
            }
        }
    }

    /// Calls `f` on the loaded player, when there is one and it is not busy
    /// being polled.
    fn with_player(&self, f: impl FnOnce(&AudioPlayer)) {
        let current = self.current.borrow().clone();
        if let Some(shared) = current {
            if let Ok(player) = shared.try_borrow() {
                f(&player);
            }
        }
    }
}

/// `AudioPlayer::poll_next` as a future that borrows the player only while it
/// polls: the host can pause or seek between two events.
struct NextEvent {
    player: Rc<RefCell<AudioPlayer>>,
}

impl Future for NextEvent {
    type Output = Option<AudioEvent>;

    fn poll(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<Self::Output> {
        // The borrow ends with the call, so nothing the event handler does can
        // meet it.
        match self.player.try_borrow_mut() {
            Ok(mut player) => player.poll_next(cx),
            Err(_) => Poll::Pending,
        }
    }
}

/// Seconds as the UI counts them, `0` when the player has no length yet.
fn secs(duration: Option<Duration>) -> f32 {
    duration.map(|d| d.as_secs_f32()).unwrap_or(0.0)
}
