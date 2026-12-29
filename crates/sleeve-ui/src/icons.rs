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
    /// A chevron pointing right.
    ChevronRight,
    /// Settings: sliders.
    Sliders,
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
            Self::Next => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path d="M15 5h2v14h-2zM5 5.4v13.2L14.4 12z"/></svg>"##
            }
            Self::ChevronRight => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M9.5 6l6 6-6 6"/></svg>"##
            }
            Self::Sliders => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round"><path d="M5 7h14M5 12h14M5 17h14"/><circle cx="9" cy="7" r="2.1" fill="currentColor"/><circle cx="15" cy="12" r="2.1" fill="currentColor"/><circle cx="10" cy="17" r="2.1" fill="currentColor"/></svg>"##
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
