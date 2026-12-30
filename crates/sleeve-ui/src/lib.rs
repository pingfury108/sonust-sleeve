//! Sleeve (封套) — the app's UI, written entirely in Rust on nsh.
//!
//! No TSX, no QuickJS: the components, the state and the theme are Rust, and
//! `nsh.json` names this crate (`"rust": "crates/sleeve-ui"`) with [`App`] as
//! its root. `nsh run --target android` and `nsh package --target android`
//! build the app's own `libnsh.so` from this crate.
//!
//! The layout of the code:
//!
//! * `sleeve-core` holds the domain model, one loaded library and the
//!   playback queue reducer. `sleeve-sonust` speaks the protocol,
//!   `sleeve-store` keeps the credentials — none of them knows nsh.
//! * [`mp3`] decodes the MP3 mirror in the app's own process, for the phones
//!   whose `MediaCodec` cannot (see the module's own words).
//! * [`theme`] is the app's vocabulary over the design tokens in
//!   `theme.json`; [`icons`] is the icon set, [`widgets`] the app's own
//!   components, [`pages`] the screens.
//! * [`state`] holds what changes: the connection, the library, the queue and
//!   where playback is; [`player`] is the sound itself; [`api`] reaches the
//!   server without blocking the screen.

mod api;
mod flac;
mod host;
mod icons;
mod media;
mod mp3;
mod pages;
mod player;
mod state;
mod theme;
mod widgets;

use nsh_core::element::desktop::window as app_window;
use nsh_core::element::{FontWeight, ImageSrc};
use nsh_core::prelude::*;

use crate::icons::Icon;
use crate::state::{AppState, Route, Tab};
use crate::theme::sleeve;
use crate::widgets::{cover, icon_target};

/// The components this crate gives TSX, should a later milestone add a TSX
/// entry. The whole app is Rust today: nothing here is loaded at run time.
#[native_module("sleeve/ui")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// The app's root: the screen that is showing, the mini player, and the tab
/// bar.
#[component]
pub fn App() -> impl IntoElement {
    let state = AppState::new();
    // A headset button or a lock screen control reaches the same queue the
    // screen does, for as long as the app runs.
    state.listen_for_media_keys();
    // And the Android host's player, which is what plays in the background
    // where there is one (`apps/android`).
    state.listen_for_host_events();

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
                    .child(screen(shell.clone())),
            )
    };
    app_window().id("main").content(content)
}

/// The screen showing: the tabs, or one of the screens that covers them.
fn screen(state: AppState) -> impl IntoElement {
    view()
        .flex_1()
        .min_h_0()
        .child(when(
            {
                let state = state.clone();
                move || state.route() == Route::Main
            },
            {
                let state = state.clone();
                move || tabs(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.route() == Route::Settings
            },
            {
                let state = state.clone();
                move || pages::settings(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.route() == Route::NowPlaying
            },
            {
                let state = state.clone();
                move || pages::now_playing(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.route() == Route::Queue
            },
            {
                let state = state.clone();
                move || pages::queue(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || matches!(state.route(), Route::Album(_))
            },
            {
                let state = state.clone();
                move || pages::album(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || matches!(state.route(), Route::Playlist(_))
            },
            {
                let state = state.clone();
                move || pages::playlist(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.route() == Route::NewPlaylist
            },
            {
                let state = state.clone();
                move || pages::new_playlist(state.clone())
            },
        ))
}

/// The four tabs and the page of the one showing.
fn tabs(state: AppState) -> impl IntoElement {
    view()
        .flex_1()
        .min_h_0()
        .flex_col()
        .child(
            view()
                .flex_1()
                .min_h_0()
                .child(when(
                    {
                        let state = state.clone();
                        move || state.tab() == Tab::Listen
                    },
                    {
                        let state = state.clone();
                        move || pages::listen(state.clone())
                    },
                ))
                .child(when(
                    {
                        let state = state.clone();
                        move || state.tab() == Tab::Library
                    },
                    {
                        let state = state.clone();
                        move || pages::library(state.clone())
                    },
                ))
                .child(when(
                    {
                        let state = state.clone();
                        move || state.tab() == Tab::Search
                    },
                    {
                        let state = state.clone();
                        move || pages::search(state.clone())
                    },
                ))
                .child(when(
                    {
                        let state = state.clone();
                        move || state.tab() == Tab::Downloads
                    },
                    {
                        let state = state.clone();
                        move || pages::downloads(state.clone())
                    },
                )),
        )
        .child(mini_player(state.clone()))
        .child(tab_bar(state))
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
            let open = {
                let state = state.clone();
                move || state.set_route(Route::NowPlaying)
            };
            let now = {
                let state = state.clone();
                move || state.now()
            };
            let mark = {
                let now = now.clone();
                move || now().map(|now| now.mark).unwrap_or_default()
            };
            let title = {
                let now = now.clone();
                move || now().map(|now| now.title).unwrap_or_default()
            };
            let sub = {
                let now = now.clone();
                move || now().map(|now| now.sub()).unwrap_or_default()
            };
            let art = {
                let state = state.clone();
                let now = now.clone();
                move || {
                    let cover_id = now().and_then(|now| now.cover_id);
                    state.cover_url(cover_id.as_deref(), 120)
                }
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
                let now = now.clone();
                move || {
                    if now().map(|now| now.playing).unwrap_or(false) {
                        Icon::Pause
                    } else {
                        Icon::Play
                    }
                }
            };
            let fill = {
                let now = now.clone();
                move || {
                    let now = now();
                    let ratio = match now {
                        Some(now) if now.length_secs > 0.0 => {
                            (now.position_secs / now.length_secs).clamp(0.0, 1.0)
                        }
                        _ => 0.0,
                    };
                    px(ratio * 100.0)
                }
            };

            view()
                .flex_col()
                .bg(move || sleeve().s1)
                .border_t_1()
                .border_color(move || sleeve().hair)
                .child(
                    // A hairline of progress along the top of the player: the
                    // same position the now playing page shows, at a glance.
                    view()
                        .h(px(2.0))
                        .bg(move || sleeve().track)
                        .child(view().h(px(2.0)).w(fill).bg(move || sleeve().accent)),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .h(px(62.0))
                        .pl(px(14.0))
                        .pr(px(6.0))
                        .on_press(open)
                        .child(cover(44.0, art, mark, move || sleeve().art_a))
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
                        ),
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
        move || state.set_tab(tab)
    };
    let selected = {
        let state = state.clone();
        move || state.tab() == tab
    };
    let icon_color = {
        let state = state.clone();
        move || {
            if state.tab() == tab {
                sleeve().text
            } else {
                sleeve().muted
            }
        }
    };
    let label_color = {
        let state = state.clone();
        move || {
            if state.tab() == tab {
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
