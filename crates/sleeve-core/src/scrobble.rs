//! Play counts: when a track has been listened to, and what becomes of a play
//! the server never heard about.
//!
//! Two rules, and the rest is bookkeeping:
//!
//! * **A play counts at half the track, or four minutes of a long one** — the
//!   convention every scrobbling client uses, so a skip after eight seconds is
//!   not a play and an hour-long mix does not have to be heard to the end.
//! * **A play the server did not accept is kept, not retried forever.** It
//!   waits in an outbox that survives the app being closed, is offered again
//!   when there is a reason to think the server is back (a later play went
//!   through, the app connected again), and is dropped after a few tries so a
//!   server that will never take it stops costing anything.

/// How far into a track a play counts as listened to, in seconds: half of it,
/// and never more than four minutes.
pub fn due_after(duration_secs: f32) -> f32 {
    (duration_secs / 2.0).clamp(1.0, 240.0)
}

/// Whether `position_secs` of a track of `duration_secs` is far enough in to be
/// played.
pub fn due(position_secs: f32, duration_secs: f32) -> bool {
    position_secs.is_finite() && position_secs >= due_after(duration_secs)
}

/// How many times one play is offered to the server before it is given up on.
/// A play is worth reporting; it is not worth retrying until the battery is
/// flat.
pub const MAX_ATTEMPTS: u32 = 3;

/// How long a failed play waits before it is offered again, in seconds. The
/// wait grows with every attempt.
pub const RETRY_AFTER_SECS: u64 = 60;

/// One play that has not reached the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    /// The track's identifier, as the server gave it.
    pub track_id: String,
    /// When the play happened, in seconds since the Unix epoch: the server is
    /// told this time, not the moment it finally hears about it.
    pub at_secs: u64,
    /// How many times this play has been offered already.
    pub attempts: u32,
    /// When it was last offered, in seconds since the Unix epoch.
    pub last_try: u64,
}

/// The plays the server has not been told about yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outbox {
    items: Vec<Pending>,
}

/// How many plays an outbox holds before it starts forgetting the oldest: a
/// fortnight offline is not a history worth carrying.
pub const MAX_PENDING: usize = 200;

impl Outbox {
    /// An empty outbox.
    pub fn new() -> Self {
        Self::default()
    }

    /// The plays waiting to be reported.
    pub fn items(&self) -> &[Pending] {
        &self.items
    }

    /// How many plays are waiting.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether nothing is waiting.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Adds a play that could not be reported. A play of the same track at the
    /// same second is the same play, not a second one.
    pub fn push(&mut self, track_id: &str, at_secs: u64) {
        if track_id.trim().is_empty() {
            return;
        }
        if self
            .items
            .iter()
            .any(|item| item.track_id == track_id && item.at_secs == at_secs)
        {
            return;
        }
        if self.items.len() >= MAX_PENDING {
            self.items.remove(0);
        }
        self.items.push(Pending {
            track_id: track_id.to_owned(),
            at_secs,
            attempts: 0,
            last_try: 0,
        });
    }

    /// The plays to offer to the server now: those that have not been given up
    /// on and are not waiting out a backoff.
    pub fn due(&self, now_secs: u64) -> Vec<Pending> {
        self.items
            .iter()
            .filter(|item| {
                item.attempts < MAX_ATTEMPTS
                    && (item.attempts == 0
                        || now_secs >= item.last_try + RETRY_AFTER_SECS * item.attempts as u64)
            })
            .cloned()
            .collect()
    }

    /// Forgets a play the server took.
    pub fn settle(&mut self, track_id: &str, at_secs: u64) {
        self.items
            .retain(|item| !(item.track_id == track_id && item.at_secs == at_secs));
    }

    /// Records a failed try, keeping the play until the attempts run out.
    pub fn mark_failed(&mut self, track_id: &str, at_secs: u64, now_secs: u64) {
        let mut gone = None;
        for (index, item) in self.items.iter_mut().enumerate() {
            if item.track_id == track_id && item.at_secs == at_secs {
                item.attempts += 1;
                item.last_try = now_secs;
                if item.attempts >= MAX_ATTEMPTS {
                    gone = Some(index);
                }
                break;
            }
        }
        if let Some(index) = gone {
            self.items.remove(index);
        }
    }

    /// The outbox as the text it is kept in: one record per line, its fields
    /// tab-separated. Nothing here is a credential — a track id, two times and
    /// a count — and the crate keeps its habit of not depending on anything.
    pub fn encode(&self) -> String {
        self.items
            .iter()
            .map(|item| {
                format!(
                    "{}\t{}\t{}\t{}",
                    escape(&item.track_id),
                    item.at_secs,
                    item.attempts,
                    item.last_try
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The outbox those bytes hold. Anything unreadable is an empty outbox:
    /// a lost play count is not worth failing a start over.
    pub fn decode(text: &str) -> Self {
        let mut outbox = Self::new();
        for line in text.lines() {
            let mut fields = line.split('\t');
            let (Some(id), Some(at), Some(attempts), Some(last_try)) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let track_id = unescape(id);
            if track_id.is_empty() {
                continue;
            }
            let (Ok(at_secs), Ok(attempts), Ok(last_try)) = (
                at.parse::<u64>(),
                attempts.parse::<u64>(),
                last_try.parse::<u64>(),
            ) else {
                continue;
            };
            outbox.items.push(Pending {
                track_id,
                at_secs,
                attempts: attempts.min(MAX_ATTEMPTS as u64) as u32,
                last_try,
            });
        }
        outbox
    }
}

/// A field with the three characters that would break the record escaped.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

/// The field [`escape`] wrote, read back.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            out.push(character);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_play_counts_at_half_the_track_and_four_minutes_at_most() {
        assert_eq!(due_after(30.0), 15.0);
        assert_eq!(due_after(10.0), 5.0);
        assert_eq!(
            due_after(600.0),
            240.0,
            "a long track counts at four minutes"
        );
        assert_eq!(
            due_after(0.0),
            1.0,
            "a track of no length still needs a second"
        );

        assert!(!due(0.0, 30.0));
        assert!(!due(14.9, 30.0));
        assert!(due(15.0, 30.0));
        assert!(due(250.0, 600.0));
        assert!(!due(200.0, 600.0));
        assert!(!due(f32::NAN, 30.0));
    }

    #[test]
    fn a_failed_play_is_kept_and_offered_again_later() {
        let mut outbox = Outbox::new();
        outbox.push("tr-1", 1_000);
        assert_eq!(outbox.len(), 1);

        // First try is offered at once.
        let due = outbox.due(1_000);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].track_id, "tr-1");

        // It failed: it is not offered again immediately.
        outbox.mark_failed("tr-1", 1_000, 1_000);
        assert!(outbox.due(1_010).is_empty());
        // A minute later it is.
        assert_eq!(outbox.due(1_060).len(), 1);
    }

    #[test]
    fn a_play_the_server_never_takes_is_given_up_on() {
        let mut outbox = Outbox::new();
        outbox.push("tr-1", 1_000);
        let mut now = 1_000;
        for _ in 0..MAX_ATTEMPTS {
            assert_eq!(outbox.due(now).len(), 1);
            outbox.mark_failed("tr-1", 1_000, now);
            now += 10_000;
        }
        assert!(outbox.is_empty(), "after three tries the play is dropped");
        assert!(outbox.due(now).is_empty());
    }

    #[test]
    fn settling_a_play_removes_it_and_the_same_play_is_not_queued_twice() {
        let mut outbox = Outbox::new();
        outbox.push("tr-1", 1_000);
        outbox.push("tr-1", 1_000);
        outbox.push("tr-2", 1_000);
        assert_eq!(outbox.len(), 2, "one play per track per second");

        outbox.settle("tr-1", 1_000);
        assert_eq!(outbox.len(), 1);
        assert_eq!(outbox.items()[0].track_id, "tr-2");
        outbox.settle("nothing-here", 5);
        assert_eq!(outbox.len(), 1);
    }

    #[test]
    fn an_empty_track_id_is_no_play_and_a_full_outbox_forgets_the_oldest() {
        let mut outbox = Outbox::new();
        outbox.push("", 1_000);
        outbox.push("   ", 1_000);
        assert!(outbox.is_empty());

        for index in 0..(MAX_PENDING + 5) {
            outbox.push(&format!("tr-{index}"), index as u64);
        }
        assert_eq!(outbox.len(), MAX_PENDING);
        assert_eq!(
            outbox.items()[0].track_id,
            "tr-5",
            "the oldest plays went first"
        );
    }

    #[test]
    fn the_outbox_survives_being_written_down_and_read_back() {
        let mut outbox = Outbox::new();
        outbox.push("tr-1", 1_700_000_000);
        outbox.push("tr-\"odd\"", 1_700_000_030);
        outbox.mark_failed("tr-1", 1_700_000_000, 1_700_000_100);

        let text = outbox.encode();
        let read = Outbox::decode(&text);
        assert_eq!(read.len(), 2);
        assert_eq!(read.items()[0].track_id, "tr-1");
        assert_eq!(read.items()[0].attempts, 1);
        assert_eq!(read.items()[0].last_try, 1_700_000_100);
        assert_eq!(read.items()[1].track_id, "tr-\"odd\"");
        assert_eq!(read.items()[1].at_secs, 1_700_000_030);
        assert_eq!(read, outbox, "the outbox comes back exactly as it went");

        // Anything that is not an outbox is an empty one, not a crash.
        assert!(Outbox::decode("not an outbox").is_empty());
        assert!(Outbox::decode("\t\t\t").is_empty());
        assert!(Outbox::decode("\t\t\t\n").is_empty());
        // A field with a tab or a newline in it survives the round trip.
        let mut odd = Outbox::new();
        odd.push("tr\twith\na break", 42);
        assert_eq!(Outbox::decode(&odd.encode()).items(), odd.items());
    }
}
