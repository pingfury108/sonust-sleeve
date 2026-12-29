//! Sleeve's visual tokens.
//!
//! The values live in `theme.json` at the repository root, which `nsh.json`
//! points at (`"theme": "theme.json"`): nsh reads a shadcn-style `cssVars`
//! file, keeps the light and the dark value of every token, and hands the
//! result to [`nsh_base::theme`]. This module is the app's own vocabulary over
//! those tokens — the names the design uses (`hair`, `faint`, `s1`, `s2`)
//! mapped onto the theme's, so no screen names a shadcn token directly.
//!
//! Reading [`sleeve`] subscribes to the theme: when the platform switches
//! appearance, everything drawn with these tokens changes natively.

use nsh_base::{Theme, theme as theme_of};
use nsh_core::element::AdaptiveColor;

/// The tokens Sleeve draws with. Every one of them has a light and a dark
/// value; nothing in the app picks a color by appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sleeve {
    /// The app's background (`#0E0F11` dark, `#FBFAF8` light).
    pub bg: AdaptiveColor,
    /// The first raised surface: the mini player, search field, pressed rows.
    pub s1: AdaptiveColor,
    /// The second raised surface: popovers and sheets.
    pub s2: AdaptiveColor,
    /// The hairline: one pixel, every divider and cover border.
    pub hair: AdaptiveColor,
    /// Text on the background.
    pub text: AdaptiveColor,
    /// Secondary text: subtitles, captions.
    pub muted: AdaptiveColor,
    /// Tertiary text: chevrons and disabled controls.
    pub faint: AdaptiveColor,
    /// The amber (`#F0A63C` dark, `#9A5510` light): the one accent.
    pub accent: AdaptiveColor,
    /// Text and glyphs on the accent.
    pub on_accent: AdaptiveColor,
    /// Errors and destructive actions.
    pub danger: AdaptiveColor,
    /// The progress rail behind the amber fill.
    pub track: AdaptiveColor,
    /// The buffered part of the rail.
    pub buffered: AdaptiveColor,
    /// The velvet of a cover placeholder.
    pub art_a: AdaptiveColor,
    /// Its other shade, alternating row to row.
    pub art_b: AdaptiveColor,
}

impl Sleeve {
    fn of(theme: &Theme) -> Self {
        let token = |name: &str| theme.color(name).unwrap_or(AdaptiveColor::TRANSPARENT);
        Self {
            bg: theme.background,
            s1: theme.muted,
            s2: theme.popover,
            hair: theme.border,
            text: theme.foreground,
            muted: theme.muted_foreground,
            faint: token("faint"),
            accent: theme.primary,
            on_accent: theme.primary_foreground,
            danger: theme.destructive,
            track: token("track"),
            buffered: token("buffered"),
            art_a: token("art-a"),
            art_b: token("art-b"),
        }
    }
}

/// The app's tokens, read from the current theme (reading subscribes).
pub fn sleeve() -> Sleeve {
    let theme = theme_of();
    Sleeve::of(&theme)
}

/// The corner radius of a sleeve: 3 points, in both appearances.
pub const COVER_RADIUS: f32 = 3.0;

/// The radius of a pill, a search field, a button: the theme's `radius`.
pub fn radius() -> f32 {
    theme_of().radius.0
}
