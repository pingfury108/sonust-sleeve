//! The screens: 听 (listen), 曲库 (library), 搜索 (search), 下载 (downloads),
//! the settings page, an album, the queue and the now playing page.
//!
//! Two habits keep them honest:
//!
//! * Every reader closure captures only the [`AppState`] (a cheap handle) and
//!   reads what it needs when it runs, so a screen is a pure function of the
//!   state and never of a value read once at build time.
//! * A list that the server fills is built inside a `when` on its own
//!   emptiness: the branch is made when the data arrives and disposed when it
//!   is gone. Long lists — the library's songs and albums — use nsh's
//!   virtualized `list` instead, whose cells are rebuilt per row.
//!
//! Nothing here names an error code, a URL, a bitrate or a buffer time: a
//! failure is one sentence and a place to go and fix it.

use std::rc::Rc;

use nsh_core::element::{FontWeight, ImageSrc, TouchEvent, input};
use nsh_core::prelude::*;

use crate::icons::Icon;
use crate::state::{
    AlbumState, AppState, ConnectionState, LibraryGroup, Route, SearchState, Tab, TestResult,
    duration,
};
use crate::theme::{radius, sleeve};
use crate::widgets::{
    album_row, cover, cover_fill, empty_state, field, ghost_pill, icon_button, page_head, pill,
    section, shade, shelf_card, status_line, track_row,
};

/// The cover URL of a row's cover id, at `size`, when there is a connection.
fn art(
    state: AppState,
    cover_id: Option<String>,
    size: u32,
) -> impl Fn() -> Option<String> + 'static {
    move || state.cover_url(cover_id.as_deref(), size)
}

/// The cover URL of a cover id a row reads as it changes.
fn art_of(
    state: AppState,
    size: u32,
    cover_id: impl Fn() -> Option<String> + 'static,
) -> impl Fn() -> Option<String> + 'static {
    move || state.cover_url(cover_id().as_deref(), size)
}

/// The cover URL of whatever the state says is playing right now: read on
/// every change, so the sleeve follows the track.
fn art_now(
    state: AppState,
    size: u32,
    pick: impl Fn(&AppState) -> Option<String> + 'static,
) -> impl Fn() -> Option<String> + 'static {
    move || state.cover_url(pick(&state).as_deref(), size)
}

// ── 听 ────────────────────────────────────────────────────────────────────

/// 听: what is playing, what played recently, what arrived recently.
pub fn listen(state: AppState) -> impl IntoElement {
    let settings = {
        let state = state.clone();
        move || state.set_route(Route::Settings)
    };
    view()
        .flex_1()
        .min_h_0()
        .flex_col()
        .child(page_head(
            "听",
            Some(icon_button(Icon::Sliders, settings).into_element()),
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.connection().is_connected()
            },
            {
                let state = state.clone();
                move || connected(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || !state.connection().is_connected()
            },
            move || welcome(state.clone()),
        ))
}

/// The page of a connected app: the hero, then the two shelves.
fn connected(state: AppState) -> impl IntoElement {
    scroll().flex_1().scrollbar(false).child(
        view()
            .flex_col()
            .pb(px(12.0))
            .child(hero(state.clone()))
            .child(when(
                {
                    let state = state.clone();
                    move || state.notice().is_some()
                },
                {
                    let state = state.clone();
                    move || status_line(state.notice().unwrap_or_default(), true)
                },
            ))
            .child(when(
                {
                    let state = state.clone();
                    move || !state.library().recent.is_empty()
                },
                {
                    let state = state.clone();
                    move || section("最近播放", shelf(state.clone()))
                },
            ))
            .child(when(
                {
                    let state = state.clone();
                    move || !state.library().newest.is_empty()
                },
                {
                    let state = state.clone();
                    move || section("最近添加", added(state.clone()))
                },
            )),
    )
}

/// The first run: the app has no server yet, and says so in one breath.
fn welcome(state: AppState) -> impl IntoElement {
    let connecting = {
        let state = state.clone();
        move || state.connection() == ConnectionState::Connecting
    };
    let sentence = {
        let state = state.clone();
        move || {
            state
                .connection()
                .sentence()
                .unwrap_or("正在连接 Sonust…")
                .to_owned()
        }
    };
    let label = {
        let state = state.clone();
        move || match state.connection() {
            ConnectionState::AuthRefused => "重新填写",
            ConnectionState::Unreachable => "检查服务器地址",
            ConnectionState::Trouble => "重试",
            _ => "连接 Sonust",
        }
    };
    let act = {
        let state = state.clone();
        move || {
            if state.connection() == ConnectionState::Trouble {
                state.refresh();
            } else {
                state.set_route(Route::Settings);
            }
        }
    };
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .px(px(32.0))
        .pb(px(60.0))
        .child(
            view()
                .flex_col()
                .items_center()
                .child(
                    view()
                        .size(px(96.0))
                        .rounded(px(3.0))
                        .bg(move || sleeve().art_a)
                        .border_1()
                        .border_color(move || sleeve().hair)
                        .items_center()
                        .justify_center()
                        .child(
                            text("封")
                                .text_size(px(34.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || sleeve().muted),
                        ),
                )
                .child(
                    text("安静地播放自己的唱片")
                        .mt(px(22.0))
                        .text_size(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || sleeve().text),
                )
                .child(
                    text(sentence)
                        .mt_1p5()
                        .text_size(px(13.0))
                        .text_center()
                        .text_color(move || sleeve().muted),
                )
                .child(view().mt(px(22.0)).child(when(
                    move || !connecting(),
                    move || {
                        view()
                            .rounded(px(999.0))
                            .bg(move || sleeve().accent)
                            .h(px(42.0))
                            .px_6()
                            .items_center()
                            .justify_center()
                            .active(|s| s.opacity(0.8))
                            .on_press(act.clone())
                            .child(
                                text(label())
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || sleeve().on_accent),
                            )
                    },
                ))),
        )
}

/// The hero: the sleeve, the track, and the one button that matters.
fn hero(state: AppState) -> impl IntoElement {
    let play_or_pause = {
        let state = state.clone();
        move || state.toggle()
    };
    let open_now = {
        let state = state.clone();
        move || state.set_route(Route::NowPlaying)
    };

    view()
        .flex_row()
        .items_center()
        .gap_3()
        .px_4()
        .pt_0p5()
        .pb_4()
        .child(view().on_press(open_now).child(cover(
            124.0,
            art_now(state.clone(), 320, |state| match state.now() {
                Some(now) => now.cover_id,
                None => state.library().spotlight().and_then(|a| a.cover_id.clone()),
            }),
            {
                let state = state.clone();
                move || hero_mark(state.clone())
            },
            {
                let state = state.clone();
                move || {
                    if state.now().is_some() {
                        sleeve().art_a
                    } else {
                        sleeve().art_b
                    }
                }
            },
        )))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .child(
                    text({
                        let state = state.clone();
                        move || {
                            if state.now().map(|now| now.playing).unwrap_or(false) {
                                "正在播放"
                            } else {
                                "继续播放"
                            }
                        }
                    })
                    .mb(px(5.0))
                    .text_size(px(12.0))
                    .text_color(move || sleeve().muted),
                )
                .child(
                    text({
                        let state = state.clone();
                        move || hero_title(state.clone())
                    })
                    .truncate()
                    .text_size(px(20.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || sleeve().text),
                )
                .child(
                    text({
                        let state = state.clone();
                        move || hero_sub(state.clone())
                    })
                    .mt_0p5()
                    .truncate()
                    .text_size(px(13.0))
                    .text_color(move || sleeve().muted),
                )
                .child(
                    view()
                        .mt_2p5()
                        .mb_1p5()
                        .h(px(2.0))
                        .w_full()
                        .rounded(px(2.0))
                        .bg(move || sleeve().track)
                        .child(
                            view()
                                .h(px(2.0))
                                .w({
                                    let state = state.clone();
                                    move || px(progress_percent(state.clone()))
                                })
                                .rounded(px(2.0))
                                .bg(move || sleeve().accent),
                        ),
                )
                .child(
                    text({
                        let state = state.clone();
                        move || match state.now() {
                            Some(now) => format!(
                                "{} / {}",
                                duration(now.position_secs),
                                duration(now.length_secs)
                            ),
                            None => String::new(),
                        }
                    })
                    .tabular_nums()
                    .text_size(px(11.0))
                    .text_color(move || sleeve().muted),
                ),
        )
        .child(
            view()
                .size(px(44.0))
                .flex_none()
                .rounded(px(999.0))
                .items_center()
                .justify_center()
                .bg(move || sleeve().accent)
                .active(|s| s.opacity(0.8))
                .on_press(play_or_pause)
                .child(
                    svg({
                        let state = state.clone();
                        move || {
                            let icon = if state.playing() {
                                Icon::Pause
                            } else {
                                Icon::Play
                            };
                            ImageSrc::svg_markup(icon.markup())
                        }
                    })
                    .size(px(19.0))
                    .text_color(move || sleeve().on_accent),
                ),
        )
}

fn hero_mark(state: AppState) -> String {
    match state.now() {
        Some(now) => now.mark,
        None => state
            .library()
            .spotlight()
            .map(|album| album.mark())
            .unwrap_or_default(),
    }
}

fn hero_title(state: AppState) -> String {
    match state.now() {
        Some(now) => now.title,
        None => state
            .library()
            .spotlight()
            .map(|album| album.title.clone())
            .unwrap_or_default(),
    }
}

fn hero_sub(state: AppState) -> String {
    match state.now() {
        Some(now) => now.sub(),
        None => state
            .library()
            .spotlight()
            .map(|album| album.artist.clone())
            .unwrap_or_else(|| "在曲库里挑一张唱片".to_owned()),
    }
}

/// How full the progress rail is, in percent of the space it is given.
fn progress_percent(state: AppState) -> f32 {
    match state.now() {
        Some(now) if now.length_secs > 0.0 => {
            (now.position_secs / now.length_secs).clamp(0.0, 1.0) * 100.0
        }
        _ => 0.0,
    }
}

/// 最近播放: a shelf of sleeves that scrolls sideways.
fn shelf(state: AppState) -> impl IntoElement {
    scroll().horizontal().scrollbar(false).child(
        view().flex_row().gap(px(14.0)).px_4().pb_4().child(each(
            {
                let state = state.clone();
                move || state.library().recent.clone()
            },
            |album| album.id.0.clone(),
            move |album: ReadSignal<sleeve_core::Album>, index: ReadSignal<usize>| {
                let state = state.clone();
                let open = {
                    let state = state.clone();
                    move || state.open_album(album.get().id.as_str())
                };
                shelf_card(
                    art_of(state.clone(), 240, move || album.get().cover_id),
                    move || album.get().mark(),
                    move || {
                        if index.get() % 2 == 0 {
                            sleeve().art_a
                        } else {
                            sleeve().art_b
                        }
                    },
                    move || album.get().title,
                    move || album.get().artist,
                    open,
                )
            },
        )),
    )
}

/// 最近添加: the last albums the server took in.
fn added(state: AppState) -> impl IntoElement {
    view().flex_col().pb_3().child(each(
        {
            let state = state.clone();
            move || state.library().newest.clone()
        },
        |album| album.id.0.clone(),
        move |album: ReadSignal<sleeve_core::Album>, index: ReadSignal<usize>| {
            let state = state.clone();
            let open = {
                let state = state.clone();
                move || state.open_album(album.get().id.as_str())
            };
            album_row(
                art_of(state.clone(), 160, move || album.get().cover_id),
                move || album.get().mark(),
                move || {
                    if index.get() % 2 == 0 {
                        sleeve().art_b
                    } else {
                        sleeve().art_a
                    }
                },
                move || album.get().title,
                move || {
                    let album = album.get();
                    if album.year > 0 {
                        format!("{} · {}", album.artist, album.year)
                    } else {
                        album.artist
                    }
                },
                open,
            )
        },
    ))
}

// ── 曲库 ──────────────────────────────────────────────────────────────────

/// 曲库: the search entry, the groups, and the group's list.
pub fn library(state: AppState) -> impl IntoElement {
    let settings = {
        let state = state.clone();
        move || state.set_route(Route::Settings)
    };
    view()
        .flex_1()
        .min_h_0()
        .flex_col()
        .child(page_head(
            "曲库",
            Some(icon_button(Icon::Sliders, settings).into_element()),
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.connection().is_connected()
            },
            {
                let state = state.clone();
                move || {
                    view()
                        .flex_1()
                        .min_h_0()
                        .flex_col()
                        .child(search_entry(state.clone()))
                        .child(group_row(state.clone()))
                        .child(content(state.clone()))
                }
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || !state.connection().is_connected()
            },
            move || empty_state("曲库还是空的", "连上 Sonust 之后，唱片都在这里。"),
        ))
}

/// The search field the library opens with: pressing it goes to 搜索.
fn search_entry(state: AppState) -> impl IntoElement {
    let go = move || state.set_tab(Tab::Search);
    view()
        .flex_row()
        .items_center()
        .gap_2p5()
        .h(px(44.0))
        .mx_4()
        .mb_3p5()
        .px_3()
        .rounded(move || px(radius()))
        .bg(move || sleeve().s1)
        .border_1()
        .border_color(move || sleeve().hair)
        .active(|s| s.opacity(0.7))
        .on_press(go)
        .child(Icon::Search.sized(18.0).text_color(move || sleeve().muted))
        .child(
            text("搜索歌曲、专辑、艺人")
                .text_size(px(15.0))
                .text_color(move || sleeve().muted),
        )
}

/// 专辑 / 艺人 / 歌单 / 歌曲.
fn group_row(state: AppState) -> impl IntoElement {
    let tabs = LibraryGroup::ALL
        .iter()
        .map(|group| group_tab(state.clone(), *group));
    view()
        .flex_row()
        .items_center()
        .gap_6()
        .px_4()
        .border_b_1()
        .border_color(move || sleeve().hair)
        .children(tabs)
}

fn group_tab(state: AppState, group: LibraryGroup) -> impl IntoElement {
    let select = {
        let state = state.clone();
        move || state.set_group(group)
    };
    let is_selected = {
        let state = state.clone();
        move || state.group() == group
    };
    let label_color = {
        let state = state.clone();
        move || {
            if state.group() == group {
                sleeve().text
            } else {
                sleeve().muted
            }
        }
    };
    let bar_color = {
        let state = state.clone();
        move || {
            if state.group() == group {
                sleeve().accent
            } else {
                sleeve().accent.opacity(0.0)
            }
        }
    };
    view()
        .flex_col()
        .items_center()
        .pb_2()
        .on_press(select)
        .child(
            text(group.label())
                .text_size(px(14.0))
                .text_color(label_color)
                .style_when(is_selected, |s| s.font_weight(FontWeight::SEMIBOLD)),
        )
        .child(
            view()
                .mt_1p5()
                .h(px(2.0))
                .w_full()
                .rounded(px(2.0))
                .bg(bar_color),
        )
}

/// The group that is showing.
fn content(state: AppState) -> impl IntoElement {
    view()
        .flex_1()
        .min_h_0()
        .flex_col()
        .child(when(
            {
                let state = state.clone();
                move || state.group() == LibraryGroup::Songs
            },
            {
                let state = state.clone();
                move || songs(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.group() == LibraryGroup::Albums
            },
            {
                let state = state.clone();
                move || albums(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.group() == LibraryGroup::Artists
            },
            {
                let state = state.clone();
                move || artists(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.group() == LibraryGroup::Playlists
            },
            move || empty_state("还没有歌单", "在 Sonust 上建一个歌单，它会出现在这里。"),
        ))
}

/// 歌曲: the library's tracks, virtualized.
fn songs(state: AppState) -> impl IntoElement {
    let empty = {
        let state = state.clone();
        move || state.library().songs.is_empty()
    };
    view()
        .flex_1()
        .min_h_0()
        .child(when(empty, move || {
            empty_state("曲库里还没有歌曲", "把音乐交给 Sonust，它会自己扫进来。")
        }))
        .child(when(
            {
                let state = state.clone();
                move || !state.library().songs.is_empty()
            },
            move || {
                let state = state.clone();
                let count = {
                    let state = state.clone();
                    move || state.library().songs.len()
                };
                list(count, move |at| {
                    let state = state.clone();
                    let index = at.index();
                    let Some(track) = state.library().songs.get(index).cloned() else {
                        return view().into_element();
                    };
                    let press = {
                        let state = state.clone();
                        move || state.play_tracks(state.library().songs.clone(), index)
                    };
                    let playing = {
                        let state = state.clone();
                        let id = track.id.0.clone();
                        move || {
                            state.playing() && state.now().map(|now| now.id == id).unwrap_or(false)
                        }
                    };
                    track_row(
                        art(state.clone(), track.cover_id.clone(), 120),
                        track.mark(),
                        shade(track.album_id.0.len()),
                        track.title.clone(),
                        format!("{} · {}", track.artist, track.album),
                        duration(track.duration_secs as f32),
                        playing,
                        press,
                    )
                    .into_element()
                })
                .estimated_item_size(px(62.0))
                .scrollbar(false)
                .content_padding_bottom(px(8.0))
                .flex_1()
            },
        ))
}

/// 专辑: the library's albums as a virtualized two-column grid.
fn albums(state: AppState) -> impl IntoElement {
    let count = {
        let state = state.clone();
        move || state.library().albums.len()
    };
    list(count, move |at| {
        let state = state.clone();
        let index = at.index();
        let Some(album) = state.library().albums.get(index).cloned() else {
            return view().into_element();
        };
        let press = {
            let state = state.clone();
            let id = album.id.0.clone();
            move || state.open_album(&id)
        };
        view()
            .flex_col()
            .pb_4()
            .on_press(press)
            .active(|s| s.opacity(0.7))
            .child(cover_fill(
                art(state.clone(), album.cover_id.clone(), 320),
                album.mark(),
                shade(index),
            ))
            .child(
                text(album.title.clone())
                    .mt_2()
                    .truncate()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || sleeve().text),
            )
            .child(
                text(album.artist.clone())
                    .mt_0p5()
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(move || sleeve().muted),
            )
            .into_element()
    })
    .estimated_item_size(px(212.0))
    .columns(2)
    .content_padding(px(16.0))
    .row_gap(px(18.0))
    .column_gap(px(16.0))
    .scrollbar(false)
    .flex_1()
}

/// 艺人: one row per artist.
fn artists(state: AppState) -> impl IntoElement {
    scroll()
        .flex_1()
        .scrollbar(false)
        .child(view().flex_col().py_1().child(each(
            move || state.library().artists.clone(),
            |artist| artist.id.0.clone(),
            move |artist: ReadSignal<sleeve_core::Artist>, _index: ReadSignal<usize>| {
                view()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .min_h(px(64.0))
                    .px_4()
                    .py_2()
                    .child(
                        view()
                            .flex_1()
                            .min_w_0()
                            .flex_col()
                            .child(
                                text(move || artist.get().name)
                                    .truncate()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || sleeve().text),
                            )
                            .child(
                                text(move || format!("{} 张专辑", artist.get().album_count))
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
            },
        )))
}

// ── 搜索 ──────────────────────────────────────────────────────────────────

/// 搜索: a field, and what the last search found.
pub fn search(state: AppState) -> impl IntoElement {
    let query = signal(String::new());
    let submit = {
        let state = state.clone();
        move |text: &str| {
            query.set(text.to_owned());
            state.search_for(text);
        }
    };
    view()
        .flex_1()
        .min_h_0()
        .flex_col()
        .child(page_head("搜索", None))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2p5()
                .h(px(44.0))
                .mx_4()
                .mb_3p5()
                .px_3()
                .rounded(move || px(radius()))
                .bg(move || sleeve().s1)
                .border_1()
                .border_color(move || sleeve().hair)
                .child(Icon::Search.sized(18.0).text_color(move || sleeve().muted))
                .child(
                    input()
                        .value(query)
                        .placeholder("歌曲、专辑、艺人")
                        .auto_correct(false)
                        .h(px(40.0))
                        .flex_1()
                        .text_size(px(15.0))
                        .text_color(move || sleeve().text)
                        .on_submit(submit),
                ),
        )
        .child(results(state))
}

/// The search results, or what there is to say instead of them.
fn results(state: AppState) -> impl IntoElement {
    let to_settings = {
        let state = state.clone();
        move || state.set_route(Route::Settings)
    };
    view()
        .flex_1()
        .min_h_0()
        .flex_col()
        // Nothing asked yet.
        .child(when(
            {
                let state = state.clone();
                move || matches!(state.search(), SearchState::Idle)
            },
            {
                let state = state.clone();
                move || idle(state.clone(), to_settings.clone())
            },
        ))
        // In flight.
        .child(when(
            {
                let state = state.clone();
                move || matches!(state.search(), SearchState::Loading(_))
            },
            move || {
                view().flex_1().px_4().pt_2().child(
                    text("正在搜索…")
                        .text_size(px(13.0))
                        .text_color(move || sleeve().muted),
                )
            },
        ))
        // It did not work.
        .child(when(
            {
                let state = state.clone();
                move || matches!(state.search(), SearchState::Failed(_))
            },
            move || {
                view().flex_1().px_4().pt_2().child(
                    text("这次没搜出来")
                        .text_size(px(13.0))
                        .text_color(move || sleeve().muted),
                )
            },
        ))
        // Found, or nothing found.
        .child(when(
            {
                let state = state.clone();
                move || matches!(state.search(), SearchState::Done { .. })
            },
            {
                let state = state.clone();
                move || found(state.clone())
            },
        ))
}

/// What a search screen says before anything is searched.
fn idle(state: AppState, to_settings: impl Fn() + 'static) -> impl IntoElement {
    let to_settings = Rc::new(to_settings);
    view()
        .flex_1()
        .flex_col()
        .child(when(
            {
                let state = state.clone();
                move || state.connection().is_connected()
            },
            move || empty_state("想听什么？", "搜一首歌、一张唱片，或者一个名字。"),
        ))
        .child(when(
            {
                let state = state.clone();
                move || !state.connection().is_connected()
            },
            move || {
                view()
                    .flex_1()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .pb(px(60.0))
                    .child(
                        text("还没有连接 Sonust")
                            .text_size(px(16.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || sleeve().text),
                    )
                    .child(view().mt_4().child(ghost_pill("连接 Sonust", {
                        let to_settings = Rc::clone(&to_settings);
                        move || to_settings()
                    })))
            },
        ))
}

/// What a finished search found.
fn found(state: AppState) -> impl IntoElement {
    let empty = {
        let state = state.clone();
        move || match state.search() {
            SearchState::Done { results, .. } => results.is_empty(),
            _ => true,
        }
    };
    let songs_of = {
        let state = state.clone();
        move || match state.search() {
            SearchState::Done { results, .. } => results.songs.clone(),
            _ => Vec::new(),
        }
    };

    scroll().flex_1().scrollbar(false).child(
        view()
            .flex_col()
            .pb(px(12.0))
            .child(when(empty, move || {
                empty_state("没有找到", "换一个词试试，或者去曲库里翻翻。")
            }))
            .child(section(
                "艺人",
                view().flex_col().child(each(
                    {
                        let state = state.clone();
                        move || match state.search() {
                            SearchState::Done { results, .. } => results.artists.clone(),
                            _ => Vec::new(),
                        }
                    },
                    |artist| artist.id.0.clone(),
                    move |artist: ReadSignal<sleeve_core::Artist>, _index: ReadSignal<usize>| {
                        view()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .min_h(px(56.0))
                            .px_4()
                            .py_2()
                            .child(
                                text(move || artist.get().name)
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || sleeve().text),
                            )
                    },
                )),
            ))
            .child(section(
                "专辑",
                view().flex_col().child(each(
                    {
                        let state = state.clone();
                        move || match state.search() {
                            SearchState::Done { results, .. } => results.albums.clone(),
                            _ => Vec::new(),
                        }
                    },
                    |album| album.id.0.clone(),
                    {
                        let state = state.clone();
                        move |album: ReadSignal<sleeve_core::Album>, index: ReadSignal<usize>| {
                            let state = state.clone();
                            let open = {
                                let state = state.clone();
                                move || state.open_album(album.get().id.as_str())
                            };
                            album_row(
                                art_of(state.clone(), 160, move || album.get().cover_id),
                                move || album.get().mark(),
                                move || {
                                    if index.get() % 2 == 0 {
                                        sleeve().art_a
                                    } else {
                                        sleeve().art_b
                                    }
                                },
                                move || album.get().title,
                                move || album.get().artist,
                                open,
                            )
                        }
                    },
                )),
            ))
            .child(section(
                "歌曲",
                view()
                    .flex_col()
                    .child(each(songs_of.clone(), |track| track.id.0.clone(), {
                        let state = state.clone();
                        move |track: ReadSignal<sleeve_core::Track>, index: ReadSignal<usize>| {
                            let state = state.clone();
                            let press = {
                                let state = state.clone();
                                let songs = songs_of.clone();
                                move || {
                                    let index = index.get();
                                    state.play_tracks(songs(), index);
                                }
                            };
                            let playing = {
                                let state = state.clone();
                                move || {
                                    state.playing()
                                        && state.now().map(|now| now.id) == Some(track.get().id.0)
                                }
                            };
                            track_row(
                                art_of(state.clone(), 120, move || track.get().cover_id),
                                move || track.get().mark(),
                                move || {
                                    if index.get() % 2 == 0 {
                                        sleeve().art_a
                                    } else {
                                        sleeve().art_b
                                    }
                                },
                                move || track.get().title,
                                move || {
                                    let track = track.get();
                                    format!("{} · {}", track.artist, track.album)
                                },
                                move || duration(track.get().duration_secs as f32),
                                playing,
                                press,
                            )
                        }
                    })),
            )),
    )
}

// ── 下载 ──────────────────────────────────────────────────────────────────

/// 下载: the milestone that has not come yet, said plainly.
pub fn downloads(state: AppState) -> impl IntoElement {
    let _ = state;
    view()
        .flex_1()
        .min_h_0()
        .flex_col()
        .child(page_head("下载", None))
        .child(empty_state(
            "还没有下载",
            "下载好的唱片会留在这里，没有网络时也能听。",
        ))
}

// ── 设置 ──────────────────────────────────────────────────────────────────

/// 设置: where the server is and who Sleeve is to it.
pub fn settings(state: AppState) -> impl IntoElement {
    let close = {
        let state = state.clone();
        move || state.set_route(Route::Main)
    };
    let test = {
        let state = state.clone();
        move || state.test_connection()
    };
    let save = {
        let state = state.clone();
        move || state.save_settings()
    };

    view()
        .flex_1()
        .min_h_0()
        .flex_col()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .px_2()
                .pt_3()
                .pb_2()
                .child(icon_button(Icon::ChevronDown, close))
                .child(
                    text("设置")
                        .text_size(px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || sleeve().text),
                ),
        )
        .child(
            scroll().flex_1().scrollbar(false).child(
                view()
                    .flex_col()
                    .px_4()
                    .pb(px(24.0))
                    .child(
                        text("服务器")
                            .pt_2()
                            .pb_3()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || sleeve().text),
                    )
                    .child(field(
                        "服务器地址",
                        {
                            let state = state.clone();
                            move || state.form_server()
                        },
                        "http://192.168.1.20:4533",
                        false,
                        {
                            let state = state.clone();
                            move |text: &str| state.set_server(text)
                        },
                        None,
                    ))
                    .child(field(
                        "用户名",
                        {
                            let state = state.clone();
                            move || state.form_user()
                        },
                        "用户名",
                        false,
                        {
                            let state = state.clone();
                            move |text: &str| state.set_user(text)
                        },
                        None,
                    ))
                    .child(field(
                        "API Key",
                        {
                            let state = state.clone();
                            move || state.form_key()
                        },
                        "推荐：在 Sonust 上生成的 API Key",
                        true,
                        {
                            let state = state.clone();
                            move |text: &str| state.set_key(text)
                        },
                        None,
                    ))
                    .child(field(
                        "密码（可选）",
                        {
                            let state = state.clone();
                            move || state.form_password()
                        },
                        "没有 API Key 时，用账号密码登录",
                        true,
                        {
                            let state = state.clone();
                            move |text: &str| state.set_password(text)
                        },
                        None,
                    ))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .pt_1()
                            .child(ghost_pill("测试连接", test))
                            .child(when(
                                {
                                    let state = state.clone();
                                    move || state.testing()
                                },
                                move || {
                                    text("正在测试…")
                                        .text_size(px(13.0))
                                        .text_color(move || sleeve().muted)
                                },
                            ))
                            .child(when(
                                {
                                    let state = state.clone();
                                    move || state.test_result().is_some()
                                },
                                {
                                    let state = state.clone();
                                    move || {
                                        let (sentence, warning) = match state.test_result() {
                                            Some(TestResult::Ok) => ("连接正常", false),
                                            Some(TestResult::Auth) => ("登录信息已失效", true),
                                            _ => ("无法连接服务器", true),
                                        };
                                        status_line(sentence.to_owned(), warning)
                                    }
                                },
                            )),
                    )
                    .child(view().pt_6().child(pill("保存并连接", Icon::Check, save)))
                    .child(when(
                        {
                            let state = state.clone();
                            move || matches!(state.connection(), ConnectionState::Ready { .. })
                        },
                        {
                            let state = state.clone();
                            move || {
                                let server = match state.connection() {
                                    ConnectionState::Ready { server } => server,
                                    _ => String::new(),
                                };
                                view().pt_5().child(
                                    text(format!("已连接 · {server}"))
                                        .text_size(px(13.0))
                                        .text_color(move || sleeve().muted),
                                )
                            }
                        },
                    ))
                    // Where the credential is kept, and how to take it away.
                    // One quiet pill, in a section of its own: the rest of the
                    // app never shows a credential, and this is the only place
                    // that can forget one.
                    .child(
                        view()
                            .flex_col()
                            .pt(px(34.0))
                            .child(
                                view()
                                    .h(px(1.0))
                                    .w_full()
                                    .bg(move || sleeve().hair),
                            )
                            .child(
                                text("已保存的连接用系统的密钥库加密存放，\
                                      不写进日志，也不进这个应用的明文文件。")
                                    .pt_4()
                                    .pb_3()
                                    .text_size(px(12.0))
                                    .text_color(move || sleeve().muted),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .on_press({
                                        let state = state.clone();
                                        move || state.press_clear()
                                    })
                                    .child(
                                        text({
                                            let state = state.clone();
                                            move || {
                                                if state.confirming_clear() {
                                                    "再按一次清除连接"
                                                } else {
                                                    "清除已保存的连接"
                                                }
                                            }
                                        })
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color({
                                            let state = state.clone();
                                            move || {
                                                if state.confirming_clear() {
                                                    sleeve().danger
                                                } else {
                                                    sleeve().muted
                                                }
                                            }
                                        }),
                                    ),
                            ),
                    ),
            ),
        )
}

// ── 专辑 ──────────────────────────────────────────────────────────────────

/// One album: its sleeve, its name, and its tracks.
pub fn album(state: AppState) -> impl IntoElement {
    let close = {
        let state = state.clone();
        move || state.set_route(Route::Main)
    };
    view()
        .flex_1()
        .min_h_0()
        .flex_col()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .px_2()
                .pt_3()
                .pb_2()
                .child(icon_button(Icon::ChevronDown, close))
                .child(
                    text("专辑")
                        .text_size(px(12.0))
                        .text_color(move || sleeve().muted),
                ),
        )
        .child(when(
            {
                let state = state.clone();
                move || matches!(state.album_state(), AlbumState::Loading)
            },
            move || {
                view().flex_1().px_4().pt_4().child(
                    text("正在打开…")
                        .text_size(px(13.0))
                        .text_color(move || sleeve().muted),
                )
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || matches!(state.album_state(), AlbumState::Failed)
            },
            move || empty_state("打不开这张唱片", "稍后再试，或者换一张。"),
        ))
        .child(when(
            {
                let state = state.clone();
                move || matches!(state.album_state(), AlbumState::Loaded(_))
            },
            {
                let state = state.clone();
                move || {
                    let detail = match state.album_state() {
                        AlbumState::Loaded(detail) => detail,
                        _ => return view().into_element(),
                    };
                    album_page(state.clone(), detail)
                }
            },
        ))
}

fn album_page(state: AppState, detail: Rc<sleeve_core::AlbumDetail>) -> AnyElement {
    let album = detail.album.clone();
    let play_all = {
        let state = state.clone();
        let detail = detail.clone();
        move || state.play_album(&detail, false, None)
    };
    let shuffle = {
        let state = state.clone();
        let detail = detail.clone();
        move || state.play_album(&detail, true, Some(0))
    };
    let rows = detail
        .tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let detail = detail.clone();
            let press = {
                let state = state.clone();
                let id = track.id.0.clone();
                move || {
                    // Pressing a row plays the album from that track: the queue
                    // is the album, not one track of it.
                    let _ = &id;
                    state.play_album(&detail, false, Some(index));
                }
            };
            let playing = {
                let state = state.clone();
                let id = track.id.0.clone();
                move || state.playing() && state.now().map(|now| now.id == id).unwrap_or(false)
            };
            track_row(
                art(state.clone(), track.cover_id.clone(), 120),
                track.mark(),
                shade(index),
                track.title.clone(),
                format!("{} · {}", track.artist, track.album),
                duration(track.duration_secs as f32),
                playing,
                press,
            )
            .into_element()
        })
        .collect::<Vec<_>>();

    scroll()
        .flex_1()
        .scrollbar(false)
        .child(
            view()
                .flex_col()
                .pb(px(24.0))
                .child(
                    view()
                        .flex_col()
                        .items_center()
                        .px_4()
                        .pt_2()
                        .pb_4()
                        .child(view().w(px(180.0)).child(cover_fill(
                            art(state.clone(), album.cover_id.clone(), 480),
                            album.mark(),
                            shade(0),
                        )))
                        .child(
                            text(album.title.clone())
                                .mt_4()
                                .text_size(px(22.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(move || sleeve().text),
                        )
                        .child(
                            text(album_sub(&album))
                                .mt_1()
                                .text_size(px(14.0))
                                .text_color(move || sleeve().muted),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_3()
                                .pt_5()
                                .child(pill("播放", Icon::Play, play_all))
                                .child(ghost_pill("随机播放", shuffle)),
                        ),
                )
                .child(view().flex_col().children(rows)),
        )
        .into_element()
}

fn album_sub(album: &sleeve_core::Album) -> String {
    if album.year > 0 {
        format!("{} · {}", album.artist, album.year)
    } else {
        album.artist.clone()
    }
}

// ── 正在播放 ──────────────────────────────────────────────────────────────

/// 正在播放: the sleeve, the track, the time, and the controls.
pub fn now_playing(state: AppState) -> impl IntoElement {
    let close = {
        let state = state.clone();
        move || state.set_route(Route::Main)
    };
    let to_queue = {
        let state = state.clone();
        move || state.set_route(Route::Queue)
    };
    let toggle = {
        let state = state.clone();
        move || state.toggle()
    };
    let rail_width = signal(px(0.0));
    let seek = {
        let state = state.clone();
        move |x: f32| {
            let total = rail_width.get_untracked().0;
            if total > 0.0 {
                state.seek_ratio((x / total).clamp(0.0, 1.0));
            }
        }
    };

    view()
        .flex_1()
        .min_h_0()
        .flex_col()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .h(px(48.0))
                .px_2()
                .child(icon_button(Icon::ChevronDown, close))
                .child(
                    text("正在播放")
                        .text_size(px(12.0))
                        .text_color(move || sleeve().muted),
                )
                .child(icon_button(Icon::Queue, to_queue)),
        )
        .child(
            scroll().flex_1().scrollbar(false).child(
                view()
                    .flex_col()
                    .items_center()
                    .px(px(24.0))
                    .pb(px(24.0))
                    .child(
                        view()
                            .w_full()
                            .max_w(px(310.0))
                            .pt_1()
                            .pb_4()
                            .child(cover_fill(
                                art_now(state.clone(), 640, |state| {
                                    state.now().and_then(|now| now.cover_id)
                                }),
                                {
                                    let state = state.clone();
                                    move || state.now().map(|now| now.mark).unwrap_or_default()
                                },
                                move || sleeve().art_a,
                            )),
                    )
                    .child(
                        view()
                            .w_full()
                            .flex_col()
                            .child(
                                text({
                                    let state = state.clone();
                                    move || state.now().map(|now| now.title).unwrap_or_default()
                                })
                                .text_size(px(24.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || sleeve().text),
                            )
                            .child(
                                text({
                                    let state = state.clone();
                                    move || state.now().map(|now| now.artist).unwrap_or_default()
                                })
                                .mt_1()
                                .text_size(px(16.0))
                                .text_color(move || sleeve().muted),
                            )
                            .child(when(
                                {
                                    let state = state.clone();
                                    move || {
                                        let playback = state.playback();
                                        playback.buffering && !playback.sounding
                                    }
                                },
                                move || {
                                    text("正在缓冲…")
                                        .mt_1p5()
                                        .text_size(px(12.0))
                                        .text_color(move || sleeve().faint)
                                },
                            )),
                    )
                    // The scrubber: a rail whose filled part is the player's
                    // own position, and a touch anywhere on it seeks.
                    .child(
                        view()
                            .w_full()
                            .mt_5()
                            .child(
                                view()
                                    .h(px(30.0))
                                    .w_full()
                                    .items_center()
                                    .on_layout({
                                        let rail_width = rail_width;
                                        move |bounds: &Bounds<Points>| {
                                            rail_width.set(bounds.size.width);
                                        }
                                    })
                                    .on_touch({
                                        let seek = seek.clone();
                                        move |event: &TouchEvent| {
                                            if let Some(point) = event.points.first() {
                                                seek(point.location.x.0);
                                            }
                                        }
                                    })
                                    .child(
                                        view()
                                            .h(px(3.0))
                                            .w_full()
                                            .rounded(px(2.0))
                                            .bg(move || sleeve().track)
                                            .child(
                                                view()
                                                    .h(px(3.0))
                                                    .w({
                                                        let state = state.clone();
                                                        let rail_width = rail_width;
                                                        move || {
                                                            px(rail_width.get().0
                                                                * progress_ratio(state.clone()))
                                                        }
                                                    })
                                                    .rounded(px(2.0))
                                                    .bg(move || sleeve().accent),
                                            ),
                                    ),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .justify_between()
                                    .w_full()
                                    .child(
                                        text({
                                            let state = state.clone();
                                            move || {
                                                duration(
                                                    state
                                                        .now()
                                                        .map(|now| now.position_secs)
                                                        .unwrap_or(0.0),
                                                )
                                            }
                                        })
                                        .tabular_nums()
                                        .text_size(px(12.0))
                                        .text_color(move || sleeve().muted),
                                    )
                                    .child(
                                        text({
                                            let state = state.clone();
                                            move || {
                                                duration(
                                                    state
                                                        .now()
                                                        .map(|now| now.length_secs)
                                                        .unwrap_or(0.0),
                                                )
                                            }
                                        })
                                        .tabular_nums()
                                        .text_size(px(12.0))
                                        .text_color(move || sleeve().muted),
                                    ),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .gap_4()
                            .w_full()
                            .pt_3()
                            .child(transport_toggle(state.clone(), Toggle::Shuffle))
                            .child(icon_button(Icon::Prev, {
                                let state = state.clone();
                                move || state.previous()
                            }))
                            .child(
                                view()
                                    .size(px(64.0))
                                    .flex_none()
                                    .rounded(px(999.0))
                                    .items_center()
                                    .justify_center()
                                    .bg(move || sleeve().accent)
                                    .active(|s| s.opacity(0.8))
                                    .on_press(toggle)
                                    .child(
                                        svg({
                                            let state = state.clone();
                                            move || {
                                                let icon = if state.playing() {
                                                    Icon::Pause
                                                } else {
                                                    Icon::Play
                                                };
                                                ImageSrc::svg_markup(icon.markup())
                                            }
                                        })
                                        .size(px(28.0))
                                        .text_color(move || sleeve().on_accent),
                                    ),
                            )
                            .child(icon_button(Icon::Next, {
                                let state = state.clone();
                                move || state.next()
                            }))
                            .child(transport_toggle(state.clone(), Toggle::Repeat)),
                    ),
            ),
        )
}

/// How far into the track playback is, 0 to 1.
fn progress_ratio(state: AppState) -> f32 {
    match state.now() {
        Some(now) if now.length_secs > 0.0 => (now.position_secs / now.length_secs).clamp(0.0, 1.0),
        _ => 0.0,
    }
}

/// Which of the two toggles a transport button is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Toggle {
    Shuffle,
    Repeat,
}

/// Shuffle or repeat: amber when on, faint when off, and the icon says which
/// mode repeat is in.
fn transport_toggle(state: AppState, which: Toggle) -> impl IntoElement {
    let press = {
        let state = state.clone();
        move || match which {
            Toggle::Shuffle => state.toggle_shuffle(),
            Toggle::Repeat => state.cycle_repeat(),
        }
    };
    let color = {
        let state = state.clone();
        move || {
            let on = match which {
                Toggle::Shuffle => state.shuffle(),
                Toggle::Repeat => state.repeat() != sleeve_core::Repeat::Off,
            };
            if on { sleeve().accent } else { sleeve().faint }
        }
    };
    view()
        .size(px(44.0))
        .flex_none()
        .rounded(px(999.0))
        .items_center()
        .justify_center()
        .active(|s| s.bg(move || sleeve().s1))
        .on_press(press)
        .child(
            svg({
                let state = state.clone();
                move || {
                    let icon = match which {
                        Toggle::Shuffle => Icon::Shuffle,
                        Toggle::Repeat => {
                            if state.repeat() == sleeve_core::Repeat::One {
                                Icon::RepeatOne
                            } else {
                                Icon::Repeat
                            }
                        }
                    };
                    ImageSrc::svg_markup(icon.markup())
                }
            })
            .size(px(23.0))
            .text_color(color),
        )
}

/// 队列: the track playing, and what comes after it.
pub fn queue(state: AppState) -> impl IntoElement {
    let close = {
        let state = state.clone();
        move || state.set_route(Route::NowPlaying)
    };
    view()
        .flex_1()
        .min_h_0()
        .flex_col()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .h(px(48.0))
                .px_2()
                .child(icon_button(Icon::ChevronDown, close))
                .child(
                    text("播放队列")
                        .text_size(px(12.0))
                        .text_color(move || sleeve().muted),
                )
                .child(view().size(px(44.0))),
        )
        .child(when(
            {
                let state = state.clone();
                move || state.queue_snapshot().len() > 0
            },
            {
                let state = state.clone();
                move || queue_body(state.clone())
            },
        ))
}

/// The queue screen's list: the track playing, then what follows.
fn queue_body(state: AppState) -> impl IntoElement {
    let snapshot = state.queue_snapshot();
    let cursor = snapshot.cursor();
    let upcoming = snapshot
        .order()
        .iter()
        .skip(cursor + 1)
        .filter_map(|index| snapshot.tracks().get(*index).cloned())
        .collect::<Vec<_>>();
    let current = snapshot.current().cloned();

    let mut rows: Vec<AnyElement> = Vec::new();
    if let Some(track) = &current {
        let playing = {
            let state = state.clone();
            move || state.playing()
        };
        rows.push(
            track_row(
                art(state.clone(), track.cover_id.clone(), 120),
                track.mark(),
                shade(0),
                track.title.clone(),
                format!("{} · {}", track.artist, track.album),
                String::new(),
                playing,
                || {},
            )
            .into_element(),
        );
    }

    let upcoming_rows = upcoming
        .iter()
        .enumerate()
        .map(|(offset, track)| {
            let position = cursor + 1 + offset;
            let jump = {
                let state = state.clone();
                move || state.jump_to(position)
            };
            let playing = {
                let state = state.clone();
                let id = track.id.0.clone();
                move || state.playing() && state.now().map(|now| now.id == id).unwrap_or(false)
            };
            track_row(
                art(state.clone(), track.cover_id.clone(), 120),
                track.mark(),
                shade(offset + 1),
                track.title.clone(),
                format!("{} · {}", track.artist, track.album),
                duration(track.duration_secs as f32),
                playing,
                jump,
            )
            .into_element()
        })
        .collect::<Vec<_>>();

    scroll().flex_1().scrollbar(false).child(
        view()
            .flex_col()
            .pb(px(24.0))
            .child(
                text("正在播放")
                    .px_4()
                    .pb_2()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || sleeve().muted),
            )
            .child(view().flex_col().children(rows))
            .child(
                text(format!("接下来 {} 首", upcoming_rows.len()))
                    .px_4()
                    .pt_5()
                    .pb_2()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || sleeve().muted),
            )
            .child(view().flex_col().children(upcoming_rows)),
    )
}
