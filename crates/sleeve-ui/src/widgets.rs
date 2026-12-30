//! The app's own components: the sleeve, the rows, the fields, the buttons.
//!
//! They hold the design language in one place — 3 pt cover corners, hairlines
//! instead of cards, one amber accent — so no screen reaches for a raw color.
//! The measurements are the design prototype's.

use std::rc::Rc;

use nsh_core::element::{AdaptiveColor, FontWeight, ImageSrc, input};
use nsh_core::prelude::*;

use crate::icons::Icon;
use crate::theme::{COVER_RADIUS, radius, sleeve};

/// A sleeve: the album's artwork when the server has it, and the album's mark
/// on velvet when it does not.
///
/// `art` is asked for the cover's URL; while it has none the mark shows, so a
/// library whose covers fail to load still draws a shelf rather than holes.
pub fn cover(
    size: f32,
    art: impl Fn() -> Option<String> + 'static,
    mark: impl IntoReactive<SharedString> + 'static,
    tint: impl IntoReactive<AdaptiveColor>,
) -> impl IntoElement {
    let art = Rc::new(art);
    let has_art = {
        let art = Rc::clone(&art);
        move || art().is_some()
    };
    let has_art_again = {
        let art = Rc::clone(&art);
        move || art().is_none()
    };
    let url = move || art().unwrap_or_default();
    let letter_size = size * 0.29;
    let mark = mark.into_reactive();
    let mark_below = mark.clone();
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
        .child(when(has_art, move || {
            image(ImageSrc::from(url()))
                .size(px(size))
                .rounded(px(COVER_RADIUS))
        }))
        .child(when(has_art_again, move || {
            text(mark_below.clone())
                .text_size(px(letter_size))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || sleeve().muted)
        }))
}

/// A sleeve that fills the width it is given, square: the album grid's cell.
pub fn cover_fill(
    art: impl Fn() -> Option<String> + 'static,
    mark: impl IntoReactive<SharedString> + 'static,
    tint: impl IntoReactive<AdaptiveColor>,
) -> impl IntoElement {
    let art = Rc::new(art);
    let has_art = {
        let art = Rc::clone(&art);
        move || art().is_some()
    };
    let has_art_again = {
        let art = Rc::clone(&art);
        move || art().is_none()
    };
    let url = move || art().unwrap_or_default();
    let mark = mark.into_reactive();
    let mark_below = mark.clone();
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
        .child(when(has_art, move || {
            image(ImageSrc::from(url()))
                .w_full()
                .h_full()
                .rounded(px(COVER_RADIUS))
        }))
        .child(when(has_art_again, move || {
            text(mark_below.clone())
                .text_size(px(46.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || sleeve().muted)
        }))
}

/// The sleeve's other shade, alternating so a list of covers reads as a
/// shelf rather than a block.
pub fn shade(index: usize) -> impl Fn() -> AdaptiveColor + 'static {
    move || shade_of(index)
}

/// Which of the two shades row `index` takes, read where the row is drawn: a
/// recycled cell asks for the shade of the row it holds now.
pub fn shade_of(index: usize) -> AdaptiveColor {
    if index % 2 == 0 {
        sleeve().art_a
    } else {
        sleeve().art_b
    }
}

/// The header of a page: its title, and one quiet action on the right.
///
/// The inset is a margin, not padding: nsh 0.11.1's Android hit test places a
/// pressable child of a padded container a padding's worth away from where it
/// is drawn, so a container whose children are pressed carries no padding of
/// its own (see docs/evidence/README.md, "the hit test").
pub fn page_head(title: &'static str, action: Option<AnyElement>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .mx_4()
        .mt_3()
        .mb_2p5()
        .child(
            text(title)
                .text_size(px(28.0))
                .font_weight(FontWeight::BOLD)
                .text_color(move || sleeve().text),
        )
        .child(action)
}

/// A 44 pt round press target holding an icon, muted.
pub fn icon_button(icon: Icon, press: impl Fn() + 'static) -> View {
    icon_target(icon.sized(22.0).text_color(move || sleeve().muted)).on_press(press)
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
    art: impl Fn() -> Option<String> + 'static,
    mark: impl IntoReactive<SharedString> + 'static,
    tint: impl IntoReactive<AdaptiveColor>,
    title: impl IntoReactive<SharedString>,
    sub: impl IntoReactive<SharedString>,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .flex_col()
        .w(px(104.0))
        .flex_none()
        .on_press(press)
        .active(|s| s.opacity(0.7))
        .child(cover(104.0, art, mark, tint))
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
    art: impl Fn() -> Option<String> + 'static,
    mark: impl IntoReactive<SharedString> + 'static,
    tint: impl IntoReactive<AdaptiveColor>,
    title: impl IntoReactive<SharedString>,
    sub: impl IntoReactive<SharedString>,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .min_h(px(64.0))
        .px_4()
        .py_2()
        .on_press(press)
        .active(|s| s.bg(move || sleeve().s1))
        .child(cover(56.0, art, mark, tint))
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

/// A row of a track list: a 44 pt sleeve, the title over its artist and
/// album, the track's length, and the row's own actions (the star, adding to
/// the queue) at the end.
///
/// The virtualized list recycles the cells this makes, so everything that
/// changes from row to row — including whether the row is the one playing —
/// is a binding, never a value read once.
pub fn track_row(
    art: impl Fn() -> Option<String> + 'static,
    mark: impl IntoReactive<SharedString> + 'static,
    tint: impl IntoReactive<AdaptiveColor>,
    title: impl IntoReactive<SharedString>,
    sub: impl IntoReactive<SharedString>,
    length: impl IntoReactive<SharedString>,
    playing: impl Fn() -> bool + 'static,
    press: impl Fn() + 'static,
    actions: Vec<AnyElement>,
) -> impl IntoElement {
    let playing = Rc::new(playing);
    let for_title = {
        let playing = Rc::clone(&playing);
        move || {
            if playing() {
                sleeve().accent
            } else {
                sleeve().text
            }
        }
    };
    let for_sub = {
        let playing = Rc::clone(&playing);
        move || {
            if playing() {
                sleeve().accent
            } else {
                sleeve().muted
            }
        }
    };
    let for_weight = move || playing();
    view()
        .flex_row()
        .items_center()
        .gap_2p5()
        .min_h(px(62.0))
        .pl_4()
        .pr_2()
        .py_2()
        .on_press(press)
        .active(|s| s.bg(move || sleeve().s1))
        .child(cover(44.0, art, mark, tint))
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
                        .text_color(for_title)
                        .style_when(for_weight, |s| s.font_weight(FontWeight::SEMIBOLD)),
                )
                .child(
                    text(sub)
                        .mt_0p5()
                        .truncate()
                        .text_size(px(12.0))
                        .text_color(for_sub),
                ),
        )
        .child(
            text(length)
                .flex_none()
                .tabular_nums()
                .text_size(px(12.0))
                .text_color(move || sleeve().muted),
        )
        .children(actions)
}

/// A row's quiet action: a 36 pt press target holding one icon, which can
/// change as the row does (an empty star that fills in).
pub fn row_action(
    glyph: impl Fn() -> Icon + 'static,
    color: impl Fn() -> AdaptiveColor + 'static,
    press: impl Fn() + 'static,
) -> View {
    icon_target(
        svg(move || ImageSrc::svg_markup(glyph().markup()))
            .size(px(18.0))
            .flex_none()
            .text_color(color),
    )
    .size(px(36.0))
    .on_press(press)
}

/// The star of a track: filled and amber while it is starred, a hairline of
/// one while it is not.
pub fn star_action(starred: impl Fn() -> bool + 'static, press: impl Fn() + 'static) -> View {
    let starred = Rc::new(starred);
    row_action(
        {
            let starred = Rc::clone(&starred);
            move || {
                if starred() {
                    Icon::StarFilled
                } else {
                    Icon::Star
                }
            }
        },
        move || {
            if starred() {
                sleeve().accent
            } else {
                sleeve().faint
            }
        },
        press,
    )
}

/// A filled pill: the one accented action on a page.
pub fn pill(label: &'static str, icon: Icon, press: impl Fn() + 'static) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_1p5()
        .h(px(38.0))
        .px_4()
        .rounded(px(999.0))
        .bg(move || sleeve().accent)
        .active(|s| s.opacity(0.8))
        .on_press(press)
        .child(icon.sized(16.0).text_color(move || sleeve().on_accent))
        .child(
            text(label)
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || sleeve().on_accent),
        )
}

/// A hairline-bordered pill: a secondary action.
pub fn ghost_pill(label: &'static str, press: impl Fn() + 'static) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .h(px(38.0))
        .px_4()
        .rounded(px(999.0))
        .border_1()
        .border_color(move || sleeve().hair)
        .active(|s| s.bg(move || sleeve().s1))
        .on_press(press)
        .child(
            text(label)
                .text_size(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || sleeve().text),
        )
}

/// One field of the settings form: a label above, the text in a hairline box.
pub fn field(
    label: &'static str,
    value: impl IntoReactive<String> + 'static,
    placeholder: &'static str,
    masked: bool,
    changed: impl Fn(&str) + 'static,
    submitted: Option<Box<dyn Fn(&str)>>,
) -> impl IntoElement {
    let mut input = input()
        .value(value)
        .placeholder(placeholder)
        .masked(masked)
        .auto_correct(false)
        .auto_capitalize(AutoCapitalize::None)
        .h(px(44.0))
        .px_3()
        .rounded(px(radius()))
        .bg(move || sleeve().s1)
        .border_1()
        .border_color(move || sleeve().hair)
        .text_size(px(15.0))
        .text_color(move || sleeve().text)
        .on_change(move |text: &str| changed(text));
    if let Some(submit) = submitted {
        input = input.on_submit(move |text: &str| submit(text));
    }
    view()
        .flex_col()
        .gap_1p5()
        .pb_3()
        .child(
            text(label)
                .text_size(px(12.0))
                .text_color(move || sleeve().muted),
        )
        .child(input)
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

/// A quiet status line: an icon and one sentence, no card around it.
pub fn status_line(sentence: String, warning: bool) -> impl IntoElement {
    let color = move || {
        if warning {
            sleeve().danger
        } else {
            sleeve().muted
        }
    };
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px_4()
        .py_2()
        .child(
            if warning { Icon::Warning } else { Icon::Check }
                .sized(16.0)
                .text_color(color),
        )
        .child(text(sentence).text_size(px(13.0)).text_color(color))
}
