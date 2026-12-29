//! The app's own components: the sleeve, the rows, the mini player and the
//! tab bar.
//!
//! They hold the design language in one place — 3 pt cover corners, hairlines
//! instead of cards, one amber accent — so no screen reaches for a raw color.
//! The measurements are the design prototype's.

use nsh_core::element::{AdaptiveColor, FontWeight};
use nsh_core::prelude::*;

use crate::icons::Icon;
use crate::theme::{COVER_RADIUS, sleeve};

/// A cover placeholder: a velvet sleeve, 3 pt corners, a hairline and the
/// album's mark, which is all a library without artwork can honestly show.
pub fn cover(
    size: f32,
    mark: impl IntoReactive<SharedString>,
    tint: impl IntoReactive<AdaptiveColor>,
) -> impl IntoElement {
    view()
        .size(px(size))
        .flex_none()
        .rounded(px(COVER_RADIUS))
        .bg(tint)
        .border_1()
        .border_color(move || sleeve().hair)
        .items_center()
        .justify_center()
        .overflow_hidden()
        .child(
            text(mark)
                .text_size(px(size * 0.29))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || sleeve().muted),
        )
}

/// A sleeve that fills the width it is given, square: the album grid's cell.
pub fn cover_fill(
    mark: impl IntoReactive<SharedString>,
    tint: impl IntoReactive<AdaptiveColor>,
) -> impl IntoElement {
    view()
        .w_full()
        .aspect_square()
        .rounded(px(COVER_RADIUS))
        .bg(tint)
        .border_1()
        .border_color(move || sleeve().hair)
        .items_center()
        .justify_center()
        .overflow_hidden()
        .child(
            text(mark)
                .text_size(px(46.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || sleeve().muted),
        )
}

/// The sleeve's other shade, alternating so a list of covers reads as a
/// shelf rather than a block.
pub fn shade(index: usize) -> impl Fn() -> AdaptiveColor + Copy + 'static {
    move || {
        if index % 2 == 0 {
            sleeve().art_a
        } else {
            sleeve().art_b
        }
    }
}

/// The header of a page: its title, and one quiet action on the right.
pub fn page_head(title: &'static str, action: Option<Icon>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .px_4()
        .pt_3()
        .pb_2p5()
        .child(
            text(title)
                .text_size(px(28.0))
                .font_weight(FontWeight::BOLD)
                .text_color(move || sleeve().text),
        )
        .child(action.map(icon_button))
}

/// A 44 pt round press target holding an icon.
pub fn icon_button(icon: Icon) -> View {
    icon_target(icon.sized(22.0).text_color(move || sleeve().muted))
}

/// A round press target holding whatever is passed in.
pub fn icon_target(child: impl IntoElement) -> View {
    view()
        .size(px(44.0))
        .flex_none()
        .rounded(px(999.0))
        .items_center()
        .justify_center()
        .active(|s| s.bg(move || sleeve().s1))
        .child(child)
}

/// A section of a page: a hairline above, then its title.
pub fn section(title: &'static str, content: impl IntoElement) -> impl IntoElement {
    view()
        .flex_col()
        .border_t_1()
        .border_color(move || sleeve().hair)
        .child(
            text(title)
                .px_4()
                .pt_4()
                .pb_3()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || sleeve().text),
        )
        .child(content)
}

/// A row of the home page's shelves: a 104 pt cover over its title.
pub fn shelf_card(
    mark: impl IntoReactive<SharedString>,
    tint: impl IntoReactive<AdaptiveColor>,
    title: impl IntoReactive<SharedString>,
    sub: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    view()
        .flex_col()
        .w(px(104.0))
        .flex_none()
        .active(|s| s.opacity(0.7))
        .child(cover(104.0, mark, tint))
        .child(
            text(title)
                .mt_2()
                .truncate()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || sleeve().text),
        )
        .child(
            text(sub)
                .mt_0p5()
                .truncate()
                .text_size(px(11.0))
                .text_color(move || sleeve().muted),
        )
}

/// A row with a 56 pt cover: the home page's "recently added", the library's
/// albums.
pub fn album_row(
    mark: impl IntoReactive<SharedString>,
    tint: impl IntoReactive<AdaptiveColor>,
    title: impl IntoReactive<SharedString>,
    sub: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .min_h(px(64.0))
        .px_4()
        .py_2()
        .active(|s| s.bg(move || sleeve().s1))
        .child(cover(56.0, mark, tint))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .flex_col()
                .child(
                    text(title)
                        .truncate()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || sleeve().text),
                )
                .child(
                    text(sub)
                        .truncate()
                        .text_size(px(13.0))
                        .text_color(move || sleeve().muted),
                ),
        )
        .child(
            Icon::ChevronRight
                .sized(18.0)
                .text_color(move || sleeve().faint),
        )
}

/// A row of the library's track list: a 44 pt cover, the title over its
/// artist and album, and the track's length.
///
/// The virtualized list recycles the cells this makes, so everything that
/// changes from row to row — including whether the row is the one playing —
/// is a binding, never a value read once.
pub fn track_row(
    mark: impl IntoReactive<SharedString>,
    tint: impl IntoReactive<AdaptiveColor>,
    title: impl IntoReactive<SharedString>,
    sub: impl IntoReactive<SharedString>,
    length: impl IntoReactive<SharedString>,
    playing: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    let title_color = move || {
        if playing() {
            sleeve().accent
        } else {
            sleeve().text
        }
    };
    let sub_color = move || {
        if playing() {
            sleeve().accent
        } else {
            sleeve().muted
        }
    };
    view()
        .flex_row()
        .items_center()
        .gap_2p5()
        .min_h(px(62.0))
        .px_4()
        .py_2()
        .on_press(press)
        .active(|s| s.bg(move || sleeve().s1))
        .child(cover(44.0, mark, tint))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .flex_col()
                .child(
                    text(title)
                        .truncate()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(title_color)
                        .style_when(playing, |s| s.font_weight(FontWeight::SEMIBOLD)),
                )
                .child(
                    text(sub)
                        .mt_0p5()
                        .truncate()
                        .text_size(px(12.0))
                        .text_color(sub_color),
                ),
        )
        .child(
            text(length)
                .flex_none()
                .tabular_nums()
                .text_size(px(12.0))
                .text_color(move || sleeve().muted),
        )
}

/// The empty state of a page that has nothing to show yet: a title and one
/// sentence, no error codes and no diagnostics.
pub fn empty_state(title: &'static str, body: &'static str) -> impl IntoElement {
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .px(px(24.0))
        .pb(px(54.0))
        .child(
            view()
                .flex_col()
                .items_center()
                .child(
                    text(title)
                        .text_size(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || sleeve().text),
                )
                .child(
                    text(body)
                        .mt_1p5()
                        .text_size(px(13.0))
                        .text_center()
                        .text_color(move || sleeve().muted),
                ),
        )
}
