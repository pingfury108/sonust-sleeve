//! The playback queue: one reducer over a list of tracks, with no playback
//! engine and no timer in it.
//!
//! The rules, all covered by the tests at the bottom of this file:
//!
//! * Only playable tracks are ever selected. A track with `playable == false`
//!   is stepped over, never played, never stops the queue.
//! * `next` and `previous` are manual skips: they ignore [`Repeat::One`], and
//!   at the queue's ends they wrap only when [`Repeat::All`] is on.
//! * `advance` is what happens when a track ends by itself: with
//!   [`Repeat::One`] the same track starts again, otherwise it is `next`.
//! * At the end of the queue with repeat off, playback stops (`Advance::Ended`)
//!   and the cursor stays on the last playable track, so the UI can still show
//!   what was playing.
//! * Shuffle reorders the play order, keeping the current track under the
//!   cursor. Its permutation comes from a seeded generator, so tests are
//!   deterministic.

use std::collections::VecDeque;

use crate::model::{Track, TrackId};

/// What happens at the end of the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    /// Stop after the last track.
    Off,
    /// Wrap around to the first track.
    All,
    /// Play the current track again when it ends.
    One,
}

impl Repeat {
    /// The next mode in the player's cycle: off, all, one, off.
    pub fn cycled(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

/// The outcome of a queue operation, so callers can tell a skip from a stop
/// without inspecting the queue afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Advance {
    /// This track is now selected and playing.
    Started(TrackId),
    /// The end of the queue was reached with repeat off; nothing plays.
    Ended,
    /// There is nothing playable in the queue at all.
    Stopped,
}

impl Advance {
    /// The track that started, if any.
    pub fn started(&self) -> Option<TrackId> {
        match self {
            Self::Started(id) => Some(id.clone()),
            Self::Ended | Self::Stopped => None,
        }
    }
}

/// What editing the queue did: the screen needs to tell "nothing moved" from
/// "the order changed" from "the track changed" and from "there is nothing
/// left", because each one is a different thing to tell the player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edited {
    /// Nothing moved: the same track, the same order.
    Unchanged,
    /// The play order changed; the track playing did not.
    Reordered,
    /// Playback is on this track now.
    Started(TrackId),
    /// The queue ran out: playback stopped on the last playable row.
    Ended,
    /// Nothing is left in the queue.
    Empty,
}

/// A playback queue: the tracks, the order they play in, and where playback
/// is.
#[derive(Debug, Clone, PartialEq)]
pub struct Queue {
    tracks: Vec<Track>,
    /// Positions of `tracks` in play order: `tracks[order[cursor]]` is the
    /// track playback is on.
    order: Vec<usize>,
    cursor: usize,
    repeat: Repeat,
    shuffle: bool,
    playing: bool,
    seed: u64,
}

impl Queue {
    /// A queue of `tracks` in their given order, stopped at the first track.
    pub fn new(tracks: Vec<Track>) -> Self {
        let order = (0..tracks.len()).collect();
        Self {
            tracks,
            order,
            cursor: 0,
            repeat: Repeat::Off,
            shuffle: false,
            playing: false,
            seed: DEFAULT_SEED,
        }
    }

    /// The seed the shuffle draws from ([`Queue::with_seed`]).
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        if self.shuffle {
            self.reshuffle();
        }
        self
    }

    /// How many tracks the queue holds.
    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    /// Whether the queue holds no tracks.
    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    /// Every track of the queue, in the library's order (not the play order).
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// The play order: indices into [`Queue::tracks`].
    pub fn order(&self) -> &[usize] {
        &self.order
    }

    /// Where playback is in [`Queue::order`].
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The end-of-queue mode.
    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    /// Whether the play order is shuffled.
    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    /// Whether playback is running.
    pub fn playing(&self) -> bool {
        self.playing
    }

    /// The track playback is on, if the queue holds one.
    pub fn current(&self) -> Option<&Track> {
        self.order.get(self.cursor).map(|i| &self.tracks[*i])
    }

    /// The id of [`Queue::current`].
    pub fn current_id(&self) -> Option<TrackId> {
        self.current().map(|t| t.id.clone())
    }

    /// Where the track at `index` (an index into [`Queue::tracks`]) sits in
    /// the play order.
    pub fn position_of(&self, index: usize) -> Option<usize> {
        self.order.iter().position(|i| *i == index)
    }

    /// Plays the track at `index` of [`Queue::tracks`]. An unplayable track is
    /// stepped over: playback goes to the next playable track instead, and
    /// with none of those after it, playback stops where it was — the cursor
    /// never comes to rest on a row that cannot play.
    pub fn play_index(&mut self, index: usize) -> Advance {
        let Some(position) = self.position_of(index) else {
            return Advance::Stopped;
        };
        if self.tracks[index].playable {
            return self.start(position);
        }
        let next = self.find_forward(position).or_else(|| {
            (self.repeat == Repeat::All)
                .then(|| self.first_playable())
                .flatten()
        });
        match next {
            Some(position) => self.start(position),
            None => {
                self.playing = false;
                Advance::Ended
            }
        }
    }

    /// The track at `index` of [`Queue::tracks`], playable or not.
    pub fn track_at(&self, index: usize) -> Option<&Track> {
        self.tracks.get(index)
    }

    /// Pauses playback where it is.
    pub fn pause(&mut self) {
        self.playing = false;
    }

    /// Stops playback and forgets the position, as leaving the queue does.
    pub fn stop(&mut self) {
        self.playing = false;
        self.cursor = 0;
    }

    /// Resumes playback. With nothing selected yet (or an unplayable track
    /// under the cursor) this starts the first playable track.
    pub fn resume(&mut self) -> Advance {
        if self.current().is_some_and(|t| t.playable) {
            self.playing = true;
            return match self.current_id() {
                Some(id) => Advance::Started(id),
                None => Advance::Stopped,
            };
        }
        match self.first_playable() {
            Some(position) => self.start(position),
            None => self.no_playable_track(),
        }
    }

    /// Pauses if playing, resumes if paused.
    pub fn toggle(&mut self) -> Advance {
        if self.playing {
            self.pause();
            match self.current_id() {
                Some(id) => Advance::Started(id),
                None => Advance::Stopped,
            }
        } else {
            self.resume()
        }
    }

    /// The manual skip forward.
    pub fn next(&mut self) -> Advance {
        match self.step_forward() {
            Some(position) => self.start(position),
            None => {
                // Repeat::Off at the end: stop, keeping the cursor where it is.
                self.playing = false;
                Advance::Ended
            }
        }
    }

    /// The manual skip back. At the start it restarts the first playable
    /// track, wrapping to the last one only with [`Repeat::All`] on.
    pub fn previous(&mut self) -> Advance {
        if let Some(position) = self.step_back() {
            return self.start(position);
        }
        match self.repeat {
            Repeat::All => match self.last_playable() {
                Some(position) => self.start(position),
                None => self.no_playable_track(),
            },
            // Repeat::Off and Repeat::One: the start of the queue again.
            Repeat::Off | Repeat::One => match self.first_playable() {
                Some(position) => self.start(position),
                None => self.no_playable_track(),
            },
        }
    }

    /// A track ended on its own: repeat-one replays it, otherwise this is
    /// [`Queue::next`].
    pub fn advance(&mut self) -> Advance {
        if self.repeat == Repeat::One && self.current().is_some_and(|track| track.playable) {
            self.playing = true;
            return match self.current_id() {
                Some(id) => Advance::Started(id),
                None => Advance::Stopped,
            };
        }
        self.next()
    }

    /// Turns shuffle on or off. Turning it on reorders the play order while
    /// keeping the current track under the cursor; turning it off restores
    /// the library's order and moves the cursor to the current track.
    pub fn set_shuffle(&mut self, on: bool) {
        if self.shuffle == on {
            return;
        }
        self.shuffle = on;
        if on {
            self.reshuffle();
        } else {
            let current = self.order.get(self.cursor).copied();
            self.order = (0..self.tracks.len()).collect();
            if let Some(index) = current {
                self.cursor = index;
            }
        }
    }

    /// Sets the end-of-queue mode.
    pub fn set_repeat(&mut self, repeat: Repeat) {
        self.repeat = repeat;
    }

    /// Steps `repeat` through its cycle: off, all, one, off.
    pub fn cycle_repeat(&mut self) -> Repeat {
        self.repeat = self.repeat.cycled();
        self.repeat
    }

    /// The queue a plan restores, for an app that is not the one that made
    /// it: `tracks` as the queue holds them, `order` their play order, where
    /// playback is, and how it stands.
    ///
    /// `None` unless `order` is a permutation of the tracks and `cursor` is a
    /// position in it: a plan from outside is checked before it is trusted,
    /// so a queue is never left in a state its own rules could not produce.
    pub fn restore(
        tracks: Vec<Track>,
        order: Vec<usize>,
        cursor: usize,
        repeat: Repeat,
        shuffle: bool,
        playing: bool,
    ) -> Option<Self> {
        let len = tracks.len();
        if order.len() != len || (len > 0 && cursor >= len) {
            return None;
        }
        let mut seen = vec![false; len];
        for index in &order {
            if *index >= len || seen[*index] {
                return None;
            }
            seen[*index] = true;
        }
        Some(Self {
            tracks,
            order,
            cursor: if len == 0 { 0 } else { cursor },
            repeat,
            shuffle,
            playing: playing && len > 0,
            seed: DEFAULT_SEED,
        })
    }

    /// Takes the row at `index` of [`Queue::tracks`] out of the queue.
    ///
    /// The queue's rules hold for an edit too: the cursor never rests on a row
    /// that cannot play, and taking the playing row out moves playback to the
    /// row that followed it — or ends the queue when there is none and repeat
    /// is off.
    pub fn remove(&mut self, index: usize) -> Edited {
        let Some(position) = self.position_of(index) else {
            return Edited::Unchanged;
        };
        let was_current = position == self.cursor;
        self.tracks.remove(index);
        self.order.remove(position);
        for slot in &mut self.order {
            if *slot > index {
                *slot -= 1;
            }
        }
        if self.tracks.is_empty() {
            self.cursor = 0;
            self.playing = false;
            return Edited::Empty;
        }
        if !was_current {
            // The row playing is still there: where the cursor is in the play
            // order moved only if the row taken out was before it.
            if position < self.cursor {
                self.cursor -= 1;
            }
            if self.playing && !self.playable_at(self.cursor) {
                // The row under the cursor cannot play (the host may have moved
                // it there): step over it the way the queue always does.
                return match self.step_forward().or_else(|| {
                    (self.repeat == Repeat::All)
                        .then(|| self.first_playable())
                        .flatten()
                }) {
                    Some(next) => match self.start(next) {
                        Advance::Started(id) => Edited::Started(id),
                        _ => Edited::Ended,
                    },
                    None => {
                        self.playing = false;
                        Edited::Ended
                    }
                };
            }
            return Edited::Unchanged;
        }
        // The playing row was the one taken out: the row that followed it is
        // under the cursor now.
        let next = self
            .order
            .get(position)
            .map(|_| position)
            .filter(|at| self.playable_at(*at))
            .or_else(|| self.find_forward(position))
            .or_else(|| {
                (self.repeat == Repeat::All)
                    .then(|| self.first_playable())
                    .flatten()
            });
        match next {
            Some(at) => match self.start(at) {
                Advance::Started(id) => Edited::Started(id),
                _ => Edited::Ended,
            },
            None => {
                // Nothing playable follows: the queue stops, and the cursor
                // stays on the last row that could have played.
                self.cursor = self
                    .last_playable()
                    .or_else(|| self.first_playable())
                    .unwrap_or(0);
                self.playing = false;
                Edited::Ended
            }
        }
    }

    /// Empties the queue.
    pub fn clear(&mut self) {
        self.tracks.clear();
        self.order.clear();
        self.cursor = 0;
        self.playing = false;
        self.shuffle = false;
    }

    /// Puts the row at `index` of [`Queue::tracks`] right after the track
    /// playing now, so it is the next one.
    ///
    /// Moving the row that is already next, or the one playing, changes
    /// nothing: the play order is a permutation and this is where it would
    /// put the row anyway.
    pub fn play_next(&mut self, index: usize) -> Edited {
        let Some(from) = self.position_of(index) else {
            return Edited::Unchanged;
        };
        if from == self.cursor || Some(from) == self.next_position() {
            return Edited::Unchanged;
        }
        self.order.remove(from);
        if from < self.cursor {
            self.cursor -= 1;
        }
        let at = (self.cursor + 1).min(self.order.len());
        self.order.insert(at, index);
        Edited::Reordered
    }

    /// Where the row after the cursor is in the play order, when there is one.
    fn next_position(&self) -> Option<usize> {
        (self.cursor + 1 < self.order.len()).then_some(self.cursor + 1)
    }

    /// Adds `track` at the end of the play order, and says where in
    /// [`Queue::tracks`] it landed.
    ///
    /// The track is not selected: a queue that was not playing stays stopped.
    pub fn enqueue(&mut self, track: Track) -> usize {
        let index = self.tracks.len();
        self.tracks.push(track);
        self.order.push(index);
        index
    }

    /// Adds `track` at the end of the play order, saying so the way the other
    /// edits do.
    pub fn add(&mut self, track: Track) -> Edited {
        self.enqueue(track);
        Edited::Reordered
    }

    /// Moves the cursor to `position` of the play order **without** applying
    /// the queue's own rules, and says whether it moved.
    ///
    /// This is for a playback host that already played what the queue's plan
    /// gave it — a media key, the lock screen, the end of a track — and is
    /// now reporting where it is. The rules stay here: a host does not get to
    /// choose a track, it is only followed to one (`position` out of range
    /// moves nothing).
    pub fn follow(&mut self, position: usize, playing: bool) -> bool {
        if position >= self.order.len() {
            return false;
        }
        let moved = self.cursor != position || self.playing != (playing && !self.tracks.is_empty());
        self.cursor = position;
        self.playing = playing && !self.tracks.is_empty();
        moved
    }

    /// Starts the row at `position` of the play order.
    fn start(&mut self, position: usize) -> Advance {
        self.cursor = position;
        self.playing = true;
        match self.current_id() {
            Some(id) => Advance::Started(id),
            None => Advance::Stopped,
        }
    }

    /// An empty or entirely unplayable queue.
    fn no_playable_track(&mut self) -> Advance {
        self.playing = false;
        Advance::Stopped
    }

    fn playable_at(&self, position: usize) -> bool {
        self.order
            .get(position)
            .is_some_and(|index| self.tracks[*index].playable)
    }

    /// The first playable position after `position`, without wrapping.
    fn find_forward(&self, position: usize) -> Option<usize> {
        (position + 1..self.order.len()).find(|p| self.playable_at(*p))
    }

    /// The last playable position before `position`, without wrapping.
    fn find_backward(&self, position: usize) -> Option<usize> {
        (0..position).rev().find(|p| self.playable_at(*p))
    }

    fn first_playable(&self) -> Option<usize> {
        (0..self.order.len()).find(|p| self.playable_at(*p))
    }

    fn last_playable(&self) -> Option<usize> {
        (0..self.order.len()).rev().find(|p| self.playable_at(*p))
    }

    /// Forward one step, wrapping only with [`Repeat::All`].
    fn step_forward(&self) -> Option<usize> {
        if let Some(position) = self.find_forward(self.cursor) {
            return Some(position);
        }
        if self.repeat == Repeat::All {
            return self.first_playable();
        }
        None
    }

    /// Back one step, without wrapping.
    fn step_back(&self) -> Option<usize> {
        self.find_backward(self.cursor)
    }

    /// A fresh shuffle of the play order, keeping the current track under the
    /// cursor.
    fn reshuffle(&mut self) {
        let len = self.order.len();
        if len == 0 {
            return;
        }
        let current = self.order.get(self.cursor).copied();
        let mut shuffled: Vec<usize> = (0..len).collect();
        let mut rng = Lcg::new(self.seed);
        rng.shuffle(&mut shuffled);
        if let Some(index) = current {
            let placed = shuffled
                .iter()
                .position(|i| *i == index)
                .expect("a permutation holds every index");
            let target = self.cursor.min(len - 1);
            shuffled.swap(placed, target);
            self.cursor = target;
        }
        self.order = shuffled;
    }
}

/// The shuffle's default seed: fixed, so a shuffle is reproducible.
const DEFAULT_SEED: u64 = 0x5EED_1EAF;

/// A small linear congruential generator. The queue needs a permutation, not
/// cryptographic randomness, and the core crate stays dependency-free.
struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn next_u32(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as u32
    }

    /// Fisher–Yates.
    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = (self.next_u32() as usize) % (i + 1);
            items.swap(i, j);
        }
    }
}

/// The queue's play order, as a list of track ids: what the queue screen of
/// M1 will draw.
pub fn up_next(queue: &Queue) -> VecDeque<TrackId> {
    queue
        .order()
        .iter()
        .skip(queue.cursor() + 1)
        .map(|index| queue.tracks()[*index].id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AlbumId, Track, TrackId};

    fn track(id: u32, playable: bool) -> Track {
        Track {
            id: TrackId::new(format!("tr-{id}")),
            title: format!("Track {id}"),
            artist: "Artist".to_owned(),
            album: "Album".to_owned(),
            album_id: AlbumId::new("al-1"),
            cover_id: None,
            duration_secs: 180,
            playable,
        }
    }

    /// A track id, short enough to write in an assertion.
    fn id(id: u32) -> TrackId {
        TrackId::new(format!("tr-{id}"))
    }

    fn ids(queue: &Queue) -> Vec<String> {
        queue.tracks().iter().map(|t| t.id.0.clone()).collect()
    }

    /// The tracks in the order they will play, as ids.
    fn order_ids(queue: &Queue) -> Vec<String> {
        queue
            .order()
            .iter()
            .map(|index| queue.tracks()[*index].id.0.clone())
            .collect()
    }

    fn playing(queue: &Queue) -> Option<u32> {
        queue
            .current_id()
            .and_then(|id| id.0.strip_prefix("tr-")?.parse().ok())
    }

    #[test]
    fn a_new_queue_is_stopped_on_the_first_track() {
        let queue = Queue::new((0..3).map(|i| track(i, true)).collect());
        assert_eq!(queue.len(), 3);
        assert_eq!(playing(&queue), Some(0));
        assert!(!queue.playing());
        assert_eq!(queue.repeat(), Repeat::Off);
        assert!(!queue.shuffle());
    }

    #[test]
    fn a_plan_is_restored_only_when_its_order_is_a_real_one() {
        let tracks: Vec<Track> = (0..3).map(|i| track(i, true)).collect();

        let restored = Queue::restore(tracks.clone(), vec![2, 0, 1], 1, Repeat::All, true, true)
            .expect("a permutation of the tracks");
        assert_eq!(restored.order(), &[2, 0, 1]);
        assert_eq!(restored.cursor(), 1);
        assert_eq!(playing(&restored), Some(0));
        assert_eq!(restored.repeat(), Repeat::All);
        assert!(restored.shuffle());
        assert!(restored.playing());
        assert_eq!(ids(&restored), vec!["tr-0", "tr-1", "tr-2"]);

        // Not a permutation: a track twice, a track missing, a row no queue has.
        assert!(
            Queue::restore(tracks.clone(), vec![0, 0, 1], 0, Repeat::Off, false, true).is_none()
        );
        assert!(Queue::restore(tracks.clone(), vec![0, 1], 0, Repeat::Off, false, true).is_none());
        assert!(
            Queue::restore(tracks.clone(), vec![0, 1, 9], 0, Repeat::Off, false, true).is_none()
        );
        // A cursor outside the play order.
        assert!(
            Queue::restore(tracks.clone(), vec![0, 1, 2], 3, Repeat::Off, false, true).is_none()
        );
        // An empty queue is restored, stopped, with no cursor to speak of.
        let empty =
            Queue::restore(Vec::new(), Vec::new(), 0, Repeat::Off, false, true).expect("empty");
        assert!(!empty.playing());
        assert_eq!(empty.current(), None);
    }

    #[test]
    fn a_restored_queue_plays_on_by_its_own_rules() {
        let tracks: Vec<Track> = (0..3).map(|i| track(i, true)).collect();
        let mut queue = Queue::restore(tracks, vec![2, 0, 1], 1, Repeat::Off, false, true).unwrap();
        // The cursor was on `tr-0` (position 1 of the play order); next is the
        // row after it in that same order.
        assert_eq!(queue.next(), Advance::Started(id(1)));
        assert_eq!(queue.next(), Advance::Ended);
        assert!(!queue.playing());
    }

    #[test]
    fn following_a_host_is_not_the_queue_deciding() {
        let mut queue = Queue::new((0..4).map(|i| track(i, true)).collect());
        queue.play_index(0);

        // A host that moved to position 3 (a media key, a track ending).
        assert!(queue.follow(3, true));
        assert_eq!(playing(&queue), Some(3));
        assert!(queue.playing());

        // Position 1 holds an unplayable row: following it does not skip it
        // (the host already made that call), while `play_index` would have.
        let mut with_broken: Vec<Track> = (0..4).map(|i| track(i, true)).collect();
        with_broken[1].playable = false;
        let mut queue = Queue::new(with_broken);
        assert!(queue.follow(1, false));
        assert_eq!(playing(&queue), Some(1));
        assert!(!queue.playing());
        assert!(
            !queue.follow(9, true),
            "a position outside the order moves nothing"
        );
        assert_eq!(playing(&queue), Some(1));
    }

    #[test]
    fn resume_starts_the_first_playable_track() {
        let mut queue = Queue::new(vec![track(0, false), track(1, true), track(2, true)]);
        assert_eq!(queue.resume(), Advance::Started(id(1)));
        assert_eq!(playing(&queue), Some(1));
        assert!(queue.playing());
    }

    #[test]
    fn toggle_pauses_and_resumes_where_it_was() {
        let mut queue = Queue::new(vec![track(0, true), track(1, true)]);
        queue.play_index(1);
        assert!(queue.playing());

        queue.toggle();
        assert!(!queue.playing());
        assert_eq!(playing(&queue), Some(1));

        queue.toggle();
        assert!(queue.playing());
        assert_eq!(playing(&queue), Some(1));
    }

    #[test]
    fn next_walks_the_queue_and_stops_at_the_end_without_repeat() {
        let mut queue = Queue::new((0..3).map(|i| track(i, true)).collect());
        assert_eq!(queue.next(), Advance::Started(id(1)));
        assert_eq!(queue.next(), Advance::Started(id(2)));
        // The end, repeat off: stopped, cursor stays on the last track.
        assert_eq!(queue.next(), Advance::Ended);
        assert!(!queue.playing());
        assert_eq!(playing(&queue), Some(2));
    }

    #[test]
    fn repeat_all_wraps_at_both_ends() {
        let mut queue = Queue::new((0..3).map(|i| track(i, true)).collect());
        queue.set_repeat(Repeat::All);
        queue.play_index(2);
        assert_eq!(queue.next(), Advance::Started(id(0)));
        assert_eq!(queue.previous(), Advance::Started(id(2)));
    }

    #[test]
    fn previous_at_the_start_restarts_the_first_track_without_repeat() {
        let mut queue = Queue::new((0..3).map(|i| track(i, true)).collect());
        queue.play_index(0);
        assert_eq!(queue.previous(), Advance::Started(id(0)));
        assert_eq!(playing(&queue), Some(0));
    }

    #[test]
    fn previous_walks_back() {
        let mut queue = Queue::new((0..4).map(|i| track(i, true)).collect());
        queue.play_index(3);
        assert_eq!(queue.previous(), Advance::Started(id(2)));
        assert_eq!(queue.previous(), Advance::Started(id(1)));
    }

    #[test]
    fn repeat_one_replays_on_advance_but_not_on_a_manual_skip() {
        let mut queue = Queue::new((0..3).map(|i| track(i, true)).collect());
        queue.set_repeat(Repeat::One);
        queue.play_index(1);

        // A track ended: the same track again.
        assert_eq!(queue.advance(), Advance::Started(id(1)));
        assert_eq!(playing(&queue), Some(1));

        // The listener asked for the next track: it moves on.
        assert_eq!(queue.next(), Advance::Started(id(2)));
        assert_eq!(playing(&queue), Some(2));
        assert!(queue.playing());
    }

    #[test]
    fn cycling_repeat_goes_off_all_one_off() {
        let mut queue = Queue::new(vec![track(0, true)]);
        assert_eq!(queue.cycle_repeat(), Repeat::All);
        assert_eq!(queue.cycle_repeat(), Repeat::One);
        assert_eq!(queue.cycle_repeat(), Repeat::Off);
    }

    #[test]
    fn unplayable_tracks_are_skipped_when_advancing() {
        let mut queue = Queue::new(vec![
            track(0, true),
            track(1, false),
            track(2, false),
            track(3, true),
        ]);
        assert_eq!(queue.next(), Advance::Started(id(3)));
        // Nothing playable after 3, repeat off.
        assert_eq!(queue.next(), Advance::Ended);
        // And back: the unplayable rows are stepped over again.
        assert_eq!(queue.previous(), Advance::Started(id(0)));
    }

    #[test]
    fn an_unplayable_track_is_never_selected() {
        let mut queue = Queue::new(vec![track(0, true), track(1, false), track(2, true)]);
        assert_eq!(queue.play_index(1), Advance::Started(id(2)));
        assert_eq!(playing(&queue), Some(2));
    }

    #[test]
    fn an_unplayable_last_track_ends_the_queue() {
        let mut queue = Queue::new(vec![track(0, true), track(1, false)]);
        assert_eq!(queue.play_index(1), Advance::Ended);
        assert!(!queue.playing());
        assert_eq!(playing(&queue), Some(0));
    }

    #[test]
    fn an_empty_queue_has_nothing_to_play() {
        let mut queue = Queue::new(Vec::new());
        assert!(queue.is_empty());
        assert_eq!(queue.current(), None);
        assert_eq!(queue.resume(), Advance::Stopped);
        assert_eq!(queue.next(), Advance::Ended);
        assert_eq!(queue.play_index(0), Advance::Stopped);
        assert!(!queue.playing());
    }

    #[test]
    fn a_queue_of_only_unplayable_tracks_stops() {
        let mut queue = Queue::new(vec![track(0, false), track(1, false)]);
        assert_eq!(queue.resume(), Advance::Stopped);
        assert_eq!(queue.next(), Advance::Ended);
        assert_eq!(queue.play_index(0), Advance::Ended);
        assert!(!queue.playing());
    }

    #[test]
    fn shuffle_keeps_the_current_track_and_reaches_every_row() {
        let mut queue = Queue::new((0..12).map(|i| track(i, true)).collect()).with_seed(7);
        queue.play_index(5);
        queue.set_shuffle(true);

        // The row playing stays playing.
        assert_eq!(playing(&queue), Some(5));
        assert!(queue.shuffle());
        // The play order is a permutation of every row.
        let mut order = queue.order().to_vec();
        order.sort_unstable();
        assert_eq!(order, (0..12).collect::<Vec<_>>());
        assert_ne!(queue.order(), (0..12).collect::<Vec<_>>());
    }

    #[test]
    fn shuffle_is_deterministic_for_a_seed() {
        let build = || {
            let mut queue = Queue::new((0..20).map(|i| track(i, true)).collect()).with_seed(42);
            queue.set_shuffle(true);
            queue.order().to_vec()
        };
        assert_eq!(build(), build());
    }

    #[test]
    fn turning_shuffle_off_restores_the_library_order() {
        let mut queue = Queue::new((0..8).map(|i| track(i, true)).collect()).with_seed(3);
        queue.play_index(4);
        queue.set_shuffle(true);
        queue.set_shuffle(false);

        assert_eq!(queue.order(), &(0..8).collect::<Vec<_>>()[..]);
        assert_eq!(playing(&queue), Some(4));
    }

    #[test]
    fn playing_a_track_by_index_while_shuffled_keeps_the_row() {
        let mut queue = Queue::new((0..6).map(|i| track(i, true)).collect()).with_seed(9);
        queue.set_shuffle(true);
        assert_eq!(queue.play_index(2), Advance::Started(id(2)));
        assert_eq!(playing(&queue), Some(2));
    }

    #[test]
    fn up_next_lists_the_rows_after_the_cursor() {
        let mut queue = Queue::new((0..4).map(|i| track(i, true)).collect());
        queue.play_index(1);
        let next: Vec<String> = up_next(&queue).iter().map(|id| id.0.clone()).collect();
        assert_eq!(next, vec!["tr-2".to_owned(), "tr-3".to_owned()]);
    }

    #[test]
    fn the_mark_of_a_track_is_its_album_s_first_character() {
        let track = Track {
            title: "Track".to_owned(),
            album: "封套".to_owned(),
            ..track(0, true)
        };
        assert_eq!(track.mark(), "封");
        assert_eq!(ids(&Queue::new(vec![track])), vec!["tr-0".to_owned()]);
    }

    #[test]
    fn removing_another_row_leaves_the_playing_track_where_it_was() {
        let mut queue = Queue::new((0..4).map(|i| track(i, true)).collect());
        queue.play_index(2);

        // A row behind the cursor: nothing about playback changes.
        assert_eq!(queue.remove(0), Edited::Unchanged);
        assert_eq!(ids(&queue), vec!["tr-1", "tr-2", "tr-3"]);
        assert_eq!(playing(&queue), Some(2));
        assert!(queue.playing());

        // A row after it: same track, same state.
        assert_eq!(queue.remove(2), Edited::Unchanged);
        assert_eq!(ids(&queue), vec!["tr-1", "tr-2"]);
        assert_eq!(playing(&queue), Some(2));

        // The row taken out twice is not there to take out again.
        assert_eq!(queue.remove(9), Edited::Unchanged);
        assert_eq!(queue.len(), 2);
    }

    #[test]
    fn removing_the_playing_row_moves_on_to_the_one_that_followed() {
        let mut queue = Queue::new((0..3).map(|i| track(i, true)).collect());
        queue.play_index(1);
        assert_eq!(queue.remove(1), Edited::Started(id(2)));
        assert_eq!(playing(&queue), Some(2));
        assert!(queue.playing());
        assert_eq!(queue.len(), 2);

        // The last row went: the queue ends, stopped on what is left.
        assert_eq!(queue.remove(1), Edited::Ended);
        assert!(!queue.playing());
        assert_eq!(ids(&queue), vec!["tr-0"]);
        assert_eq!(playing(&queue), Some(0));

        // And the one before it: nothing playable is left at all.
        assert_eq!(queue.remove(0), Edited::Empty);
        assert!(queue.is_empty());
        assert_eq!(queue.current(), None);
        assert!(!queue.playing());
    }

    #[test]
    fn removing_the_playing_row_steps_over_a_row_that_cannot_play() {
        let mut queue = Queue::new(vec![
            track(0, true),
            track(1, true),
            track(2, false),
            track(3, true),
        ]);
        queue.play_index(1);
        assert_eq!(queue.remove(1), Edited::Started(id(3)), "tr-2 cannot play");
        assert_eq!(playing(&queue), Some(3));
    }

    #[test]
    fn removing_the_playing_row_wraps_only_with_repeat_all() {
        let mut queue = Queue::new((0..3).map(|i| track(i, true)).collect());
        queue.play_index(2);
        assert_eq!(queue.remove(2), Edited::Ended, "repeat is off");
        assert!(!queue.playing());

        let mut queue = Queue::new((0..3).map(|i| track(i, true)).collect());
        queue.set_repeat(Repeat::All);
        queue.play_index(0);
        assert_eq!(queue.remove(0), Edited::Started(id(1)));
        // And the end of a wrapped queue comes back to the start.
        let mut queue = Queue::new((0..2).map(|i| track(i, true)).collect());
        queue.set_repeat(Repeat::All);
        queue.play_index(1);
        assert_eq!(queue.remove(1), Edited::Started(id(0)));
    }

    #[test]
    fn clearing_empties_the_queue_and_stops_it() {
        let mut queue = Queue::new((0..3).map(|i| track(i, true)).collect());
        queue.play_index(1);
        queue.set_repeat(Repeat::All);
        queue.set_shuffle(true);
        queue.clear();

        assert!(queue.is_empty());
        assert!(!queue.playing());
        assert_eq!(queue.current(), None);
        assert_eq!(queue.cursor(), 0);
        assert_eq!(queue.repeat(), Repeat::All, "the mode is not the queue");
        assert!(!queue.shuffle(), "nothing left to shuffle");
        assert_eq!(queue.resume(), Advance::Stopped);
    }

    #[test]
    fn playing_a_row_next_moves_it_right_after_the_playing_one() {
        let mut queue = Queue::new((0..4).map(|i| track(i, true)).collect());
        queue.play_index(0);
        assert_eq!(queue.play_next(3), Edited::Reordered);
        assert_eq!(
            order_ids(&queue),
            vec!["tr-0", "tr-3", "tr-1", "tr-2"],
            "tr-3 is next"
        );
        assert_eq!(playing(&queue), Some(0), "the track playing did not change");

        // The very next track does not move, and neither does the playing row.
        let before = order_ids(&queue);
        assert_eq!(queue.play_next(3), Edited::Unchanged);
        assert_eq!(queue.play_next(0), Edited::Unchanged);
        assert_eq!(order_ids(&queue), before);
    }

    #[test]
    fn playing_a_row_next_from_behind_the_cursor_keeps_the_track_playing() {
        let mut queue = Queue::new((0..4).map(|i| track(i, true)).collect());
        queue.play_index(2);
        assert_eq!(queue.play_next(0), Edited::Reordered);
        assert_eq!(order_ids(&queue), vec!["tr-1", "tr-2", "tr-0", "tr-3"]);
        assert_eq!(playing(&queue), Some(2));
        assert_eq!(
            queue.next(),
            Advance::Started(id(0)),
            "and it is the next one"
        );
    }

    #[test]
    fn a_track_added_to_the_queue_comes_last_and_plays_in_turn() {
        let mut queue = Queue::new(vec![track(0, true), track(1, true)]);
        queue.play_index(0);
        let at = queue.enqueue(track(2, true));
        assert_eq!(at, 2);
        assert_eq!(ids(&queue), vec!["tr-0", "tr-1", "tr-2"]);
        assert_eq!(playing(&queue), Some(0));

        assert_eq!(queue.next(), Advance::Started(id(1)));
        assert_eq!(queue.next(), Advance::Started(id(2)));
        assert_eq!(queue.next(), Advance::Ended);
    }

    #[test]
    fn a_track_added_to_an_empty_queue_does_not_start_it() {
        let mut queue = Queue::new(Vec::new());
        let at = queue.enqueue(track(0, true));
        assert_eq!(at, 0);
        assert_eq!(playing(&queue), Some(0));
        assert!(!queue.playing(), "added is not played");
        assert_eq!(queue.resume(), Advance::Started(id(0)));
    }

    #[test]
    fn an_added_track_that_cannot_play_is_stepped_over_like_any_other() {
        let mut queue = Queue::new(vec![track(0, true)]);
        queue.play_index(0);
        queue.enqueue(track(1, false));
        queue.enqueue(track(2, true));
        assert_eq!(queue.next(), Advance::Started(id(2)));
    }

    #[test]
    fn editing_a_shuffled_queue_keeps_every_row_exactly_once() {
        let mut queue = Queue::new((0..6).map(|i| track(i, true)).collect()).with_seed(11);
        queue.play_index(2);
        queue.set_shuffle(true);
        let playing_now = playing(&queue);
        queue.remove(4);
        queue.play_next(1);
        queue.enqueue(track(9, true));

        let mut order = queue.order().to_vec();
        order.sort_unstable();
        assert_eq!(order, (0..queue.len()).collect::<Vec<_>>());
        assert_eq!(playing(&queue), playing_now, "the same row plays on");
        assert_eq!(queue.len(), 6);
    }
}
