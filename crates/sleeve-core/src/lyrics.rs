//! Lyrics: a track's words, either timed against the audio or not.
//!
//! A server may send a synced lyric sheet (every line with the millisecond it
//! starts at), or plain text with no timing at all. Sleeve keeps the
//! difference instead of inventing one: a plain sheet is shown as text and
//! never pretends to know which line is playing.

/// One line of a lyric sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLine {
    /// When the line starts, in milliseconds into the track. `None` when the
    /// server sent no timing.
    pub at_ms: Option<u64>,
    /// What it says.
    pub text: String,
}

/// A track's lyric sheet.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Lyrics {
    /// The lines, in the order they are sung.
    pub lines: Vec<LyricLine>,
    /// Who the server credits, when it says: the artist as the lyric sheet
    /// spells it.
    pub display_artist: String,
    /// The track's name as the lyric sheet spells it.
    pub display_title: String,
    /// The language of the sheet, when the server says (`zho`, `eng`, …).
    pub lang: String,
}

impl Lyrics {
    /// Nothing to show.
    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|line| line.text.trim().is_empty())
    }

    /// Whether every line carries a time, which is what the now playing page
    /// needs to put the right line under the sleeve.
    ///
    /// One untimed line is enough to make the sheet plain: a sheet that is
    /// only half timed cannot say which line is playing, and guessing from
    /// the ones that are would be worse than not highlighting at all.
    pub fn synced(&self) -> bool {
        !self.is_empty() && self.lines.iter().all(|line| line.at_ms.is_some())
    }

    /// The index of the line playing at `position_ms`, when the sheet is
    /// synced. Before the first line starts there is no line.
    pub fn line_at(&self, position_ms: u64) -> Option<usize> {
        if !self.synced() {
            return None;
        }
        let line = self
            .lines
            .iter()
            .rposition(|line| line.at_ms.is_some_and(|at| at <= position_ms))?;
        Some(line)
    }

    /// The sheet as one block of text: the synced lines read top to bottom,
    /// the plain ones already carry their own line breaks.
    pub fn text(&self) -> String {
        self.lines
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synced() -> Lyrics {
        Lyrics {
            lines: vec![
                LyricLine {
                    at_ms: Some(1_000),
                    text: "first".to_owned(),
                },
                LyricLine {
                    at_ms: Some(5_000),
                    text: "second".to_owned(),
                },
                LyricLine {
                    at_ms: Some(9_000),
                    text: "third".to_owned(),
                },
            ],
            display_artist: "坂本龍一".to_owned(),
            display_title: "andata".to_owned(),
            lang: "zho".to_owned(),
        }
    }

    fn plain() -> Lyrics {
        Lyrics {
            lines: vec![
                LyricLine {
                    at_ms: None,
                    text: "一行".to_owned(),
                },
                LyricLine {
                    at_ms: None,
                    text: "又一行".to_owned(),
                },
            ],
            ..Lyrics::default()
        }
    }

    #[test]
    fn a_synced_sheet_says_which_line_is_playing() {
        let lyrics = synced();
        assert!(lyrics.synced());
        assert_eq!(lyrics.line_at(0), None, "before the first line");
        assert_eq!(lyrics.line_at(999), None);
        assert_eq!(lyrics.line_at(1_000), Some(0));
        assert_eq!(lyrics.line_at(4_999), Some(0));
        assert_eq!(lyrics.line_at(5_000), Some(1));
        assert_eq!(lyrics.line_at(60_000), Some(2), "the last line holds");
    }

    #[test]
    fn a_plain_sheet_never_claims_to_know_which_line_is_playing() {
        let lyrics = plain();
        assert!(!lyrics.synced());
        assert_eq!(lyrics.line_at(0), None);
        assert_eq!(lyrics.line_at(9_000), None);
        assert_eq!(lyrics.text(), "一行\n又一行");
    }

    #[test]
    fn a_sheet_with_one_untimed_line_is_plain() {
        let mut lyrics = synced();
        lyrics.lines[1].at_ms = None;
        assert!(!lyrics.synced(), "half a timeline is no timeline");
        assert_eq!(lyrics.line_at(6_000), None);
    }

    #[test]
    fn an_empty_sheet_is_empty_and_silent() {
        let empty = Lyrics::default();
        assert!(empty.is_empty());
        assert!(!empty.synced());
        assert_eq!(empty.line_at(1_000), None);
        // Blank lines the server sent are not lyrics to show.
        let blank = Lyrics {
            lines: vec![LyricLine {
                at_ms: Some(0),
                text: "   ".to_owned(),
            }],
            ..Lyrics::default()
        };
        assert!(blank.is_empty());
    }
}
