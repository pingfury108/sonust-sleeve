//! The icon set: one family, a 24 grid, stroked with `currentColor` so an
//! icon takes the text color of what surrounds it.
//!
//! They are drawn as SVG (`nsh_core`'s `svg` element, stroked with the app's
//! text color), which the native backends render as vector shapes at device
//! pixels. The paths are the design prototype's, unchanged.

use nsh_core::element::ImageSrc;
use nsh_core::geometry::px;
use nsh_core::prelude::*;

/// An icon of the app's set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// 听: headphones.
    Listen,
    /// 曲库: spines on a shelf.
    Library,
    /// 搜索: a magnifier.
    Search,
    /// 下载: an arrow into a tray.
    Download,
    /// Play.
    Play,
    /// Pause.
    Pause,
    /// Next track.
    Next,
    /// Previous track.
    Prev,
    /// Shuffle.
    Shuffle,
    /// Repeat.
    Repeat,
    /// Repeat the one track.
    RepeatOne,
    /// The queue.
    Queue,
    /// A chevron pointing right.
    ChevronRight,
    /// A chevron pointing down: closing a sheet.
    ChevronDown,
    /// Settings: sliders.
    Sliders,
    /// A check mark.
    Check,
    /// Something is wrong, quietly.
    Warning,
    /// A star, not filled: a track the listener has not starred.
    Star,
    /// A star, filled: a track the listener starred.
    StarFilled,
    /// A plus: add to the queue.
    Plus,
    /// A cross: take out of a list.
    Close,
    /// An arrow up to a line: play this next.
    PlayNext,
    /// A bin: delete a playlist.
    Trash,
}

impl Icon {
    /// The SVG markup, drawn at `currentColor`.
    pub fn markup(self) -> &'static str {
        match self {
            Self::Listen => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M4 15v-3a8 8 0 0116 0v3"/><path d="M4 15a2 2 0 012-2h1v6H6a2 2 0 01-2-2zM20 15a2 2 0 00-2-2h-1v6h1a2 2 0 002-2z"/></svg>"##
            }
            Self::Library => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M5 5v14M9 5v14M13 6.2l5.5 12.6"/></svg>"##
            }
            Self::Search => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round"><circle cx="11" cy="11" r="6.2"/><path d="M15.6 15.6L20 20"/></svg>"##
            }
            Self::Download => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4v11M7.5 11.5L12 16l4.5-4.5M5 20h14"/></svg>"##
            }
            Self::Play => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5.2v13.6L19 12z"/></svg>"##
            }
            Self::Pause => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path d="M7.5 5h3v14h-3zM13.5 5h3v14h-3z"/></svg>"##
            }
            Self::Prev => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path d="M7 5h2v14H7zM19 5.4v13.2L9.6 12z"/></svg>"##
            }
            Self::Next => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path d="M15 5h2v14h-2zM5 5.4v13.2L14.4 12z"/></svg>"##
            }
            Self::Shuffle => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M17 4l3 3-3 3M17 14l3 3-3 3M4 7h4l8 10h4M4 17h4l2-2.5M14.5 8.5L16 7h4"/></svg>"##
            }
            Self::Repeat => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M17 3l3 3-3 3M20 6H8a4 4 0 00-4 4M7 21l-3-3 3-3M4 18h12a4 4 0 004-4"/></svg>"##
            }
            Self::RepeatOne => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M17 3l3 3-3 3M20 6H8a4 4 0 00-4 4M7 21l-3-3 3-3M4 18h12a4 4 0 004-4"/><path d="M11.4 10.4l1.6-1v5.2" stroke-width="1.6"/></svg>"##
            }
            Self::Queue => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6h11M4 11h11M4 16h7M17 15l4 2.5-4 2.5z"/></svg>"##
            }
            Self::ChevronRight => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M9.5 6l6 6-6 6"/></svg>"##
            }
            Self::ChevronDown => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M6 9.5l6 6 6-6"/></svg>"##
            }
            Self::Sliders => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round"><path d="M5 7h14M5 12h14M5 17h14"/><circle cx="9" cy="7" r="2.1" fill="currentColor"/><circle cx="15" cy="12" r="2.1" fill="currentColor"/><circle cx="10" cy="17" r="2.1" fill="currentColor"/></svg>"##
            }
            Self::Check => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>"##
            }
            Self::Warning => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M12 5.5l7.5 13H4.5z"/><path d="M12 10v4.2M12 16.6v.2"/></svg>"##
            }
            Self::Star => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4.4l2.4 4.9 5.4.8-3.9 3.8.9 5.4-4.8-2.6-4.8 2.6.9-5.4-3.9-3.8 5.4-.8z"/></svg>"##
            }
            Self::StarFilled => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4.4l2.4 4.9 5.4.8-3.9 3.8.9 5.4-4.8-2.6-4.8 2.6.9-5.4-3.9-3.8 5.4-.8z"/></svg>"##
            }
            Self::Plus => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M12 5.5v13M5.5 12h13"/></svg>"##
            }
            Self::Close => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/></svg>"##
            }
            Self::PlayNext => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M5 5h14"/><path d="M12 20V9.5M7.6 13.9L12 9.5l4.4 4.4"/></svg>"##
            }
            Self::Trash => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M5 7h14M9.5 7V5.2h5V7M7 7l.9 12.1h8.2L17 7M10.3 10.5v5.6M13.7 10.5v5.6"/></svg>"##
            }
        }
    }

    /// The icon at `size` points, in the surrounding text color unless the
    /// caller sets one.
    pub fn sized(self, size: f32) -> Svg {
        svg(ImageSrc::svg_markup(self.markup()))
            .size(px(size))
            .flex_none()
    }
}
