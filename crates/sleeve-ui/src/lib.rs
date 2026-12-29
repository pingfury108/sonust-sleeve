//! Sleeve (封套) — the app's UI, written entirely in Rust on nsh.
//!
//! No TSX, no QuickJS: the components, the state and the theme are Rust, and
//! `nsh.json` names this crate (`"rust": "crates/sleeve-ui"`) with [`App`] as
//! its root. `nsh run --target android` and `nsh package --target android`
//! build the app's own `libnsh.so` from this crate.
//!
//! The layout of the code:
//!
//! * `sleeve-core` (another crate) holds the domain model and the playback
//!   queue reducer. It knows nothing about nsh, and this crate never puts UI
//!   state there.
//! * [`theme`] is the app's vocabulary over the design tokens in
//!   `theme.json`.
//! * [`icons`] is the icon set, [`widgets`] the app's own components, and
//!   [`pages`] the screens.
//! * [`state`] holds what changes: the tab, the library group and the queue.

mod icons;
mod pages;
mod state;
mod theme;
mod widgets;

use nsh_core::element::desktop::window as app_window;
use nsh_core::element::{FontWeight, ImageSrc};
use nsh_core::prelude::*;

use crate::icons::Icon;
use crate::state::{AppState, Tab};
use crate::theme::sleeve;
use crate::widgets::{cover, icon_target};

/// The components this crate gives TSX, should a later milestone add a TSX
/// entry. The whole app is Rust today: nothing here is loaded at run time.
#[native_module("sleeve/ui")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// The app's root: the page that is showing, the mini player, and the tab
/// bar.
#[component]
pub fn App() -> impl IntoElement {
    let state = AppState::new();
    let shell = state.clone();
    let content = move || {
        view()
            .flex_1()
            .bg(move || sleeve().bg)
            .text_color(move || sleeve().text)
            .pt_safe_area()
            .child(
                view()
                    .flex_1()
                    .min_h_0()
                    .flex_col()
                    .child(page_area(shell.clone()))
                    .child(mini_player(shell.clone()))
                    .child(tab_bar(shell.clone())),
            )
    };
    // One declaration everywhere: off the desktops `window()` shows its
    // content in the app's one surface.
    app_window().id("main").content(content)
}

/// The page that is showing. Each page is a reactive branch, so the one left
/// is disposed and the one entered starts fresh.
fn page_area(state: AppState) -> impl IntoElement {
    view()
        .flex_1()
        .min_h_0()
        .child(when(
            {
                let state = state.clone();
                move || state.tab.get() == Tab::Listen
            },
            {
                let state = state.clone();
                move || pages::listen(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.tab.get() == Tab::Library
            },
            {
                let state = state.clone();
                move || pages::library(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.tab.get() == Tab::Search
            },
            {
                let state = state.clone();
                move || pages::search(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.tab.get() == Tab::Downloads
            },
            move || pages::downloads(state.clone()),
        ))
}

/// The mini player: the sleeve, the track, and the two controls that fit.
/// It appears once something has played, and stays while paused.
fn mini_player(state: AppState) -> impl IntoElement {
    when(
        {
            let state = state.clone();
            move || state.mini_visible()
        },
        move || {
            let mark = {
                let state = state.clone();
                move || state.now().mark
            };
            let tint = {
                let state = state.clone();
                move || {
                    if state.now().shaded {
                        sleeve().art_b
                    } else {
                        sleeve().art_a
                    }
                }
            };
            let title = {
                let state = state.clone();
                move || state.now().title
            };
            let sub = {
                let state = state.clone();
                move || state.now().sub
            };
            let toggle = {
                let state = state.clone();
                move || state.toggle()
            };
            let next = {
                let state = state.clone();
                move || state.next()
            };
            let glyph = {
                let state = state.clone();
                move || {
                    if state.playing() {
                        Icon::Pause
                    } else {
                        Icon::Play
                    }
                }
            };

            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .h(px(64.0))
                .pl(px(14.0))
                .pr(px(6.0))
                .bg(move || sleeve().s1)
                .border_t_1()
                .border_color(move || sleeve().hair)
                .child(cover(44.0, mark, tint))
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .ml_1p5()
                        .child(
                            text(title)
                                .truncate()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || sleeve().text),
                        )
                        .child(
                            text(sub)
                                .truncate()
                                .text_size(px(12.0))
                                .text_color(move || sleeve().muted),
                        ),
                )
                .child(
                    icon_target(
                        svg(move || ImageSrc::svg_markup(glyph().markup()))
                            .size(px(20.0))
                            .flex_none()
                            .text_color(move || sleeve().text),
                    )
                    .w(px(42.0))
                    .on_press(toggle),
                )
                .child(
                    icon_target(Icon::Next.sized(20.0).text_color(move || sleeve().text))
                        .w(px(42.0))
                        .on_press(next),
                )
        },
    )
}

/// The tab bar: four destinations, the one showing in the text color.
fn tab_bar(state: AppState) -> impl IntoElement {
    view()
        .flex_row()
        .items_start()
        .justify_around()
        .bg(move || sleeve().bg)
        .border_t_1()
        .border_color(move || sleeve().hair)
        .pt_1()
        .pb_safe_area_plus(px(10.0))
        .children(
            Tab::ALL
                .iter()
                .map(move |tab| tab_item(state.clone(), *tab)),
        )
}

fn tab_item(state: AppState, tab: Tab) -> impl IntoElement {
    let select = {
        let state = state.clone();
        move || state.tab.set(tab)
    };
    let selected = {
        let state = state.clone();
        move || state.tab.get() == tab
    };
    let icon_color = {
        let state = state.clone();
        move || {
            if state.tab.get() == tab {
                sleeve().text
            } else {
                sleeve().muted
            }
        }
    };
    let label_color = {
        let state = state.clone();
        move || {
            if state.tab.get() == tab {
                sleeve().text
            } else {
                sleeve().muted
            }
        }
    };

    view()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(3.0))
        .w(px(64.0))
        .h(px(54.0))
        .on_press(select)
        .child(tab.icon().sized(22.0).text_color(icon_color))
        .child(
            text(tab.label())
                .text_size(px(10.0))
                .text_color(label_color)
                .style_when(selected, |s| s.font_weight(FontWeight::SEMIBOLD)),
        )
}
