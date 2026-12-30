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

use nsh_core::element::{AutoCapitalize, FontWeight, ImageSrc, TouchEvent, input};
use nsh_core::prelude::*;

use crate::icons::Icon;
use crate::state::{
    AlbumState, AppState, ConnectionState, LibraryGroup, LyricsState, PlaylistState, Route,
    SearchState, Tab, TestResult, duration,
};
use crate::theme::{radius, sleeve};
use crate::widgets::{
    album_row, cover, cover_fill, empty_state, field, ghost_pill, icon_button, page_head, pill,
    row_action, section, shade, shade_of, shelf_card, star_action, status_line, track_row,
};

/// The two quiet actions of a track row: star it, and add it to the queue.
///
/// The star is the server's (`star` / `unstar`, optimistically applied and
/// rolled back when the server refuses); the queue add is the reducer's. Both
/// only ask; neither decides anything here.
fn track_actions(state: &AppState, track: &sleeve_core::Track) -> Vec<AnyElement> {
    let held = track.clone();
    track_actions_of(state, move || Some(held.clone()))
}

/// The same two actions for a row of a recycled list, whose track is read
/// from the cell's current position: the star's mark and what the buttons act
/// on follow the row the cell holds now.
fn track_actions_of(
    state: &AppState,
    track_at: impl Fn() -> Option<sleeve_core::Track> + 'static,
) -> Vec<AnyElement> {
    let track_at = Rc::new(track_at);
    let starred = {
        let state = state.clone();
        let track_at = Rc::clone(&track_at);
        move || track_at().is_some_and(|track| state.is_starred(&track.id.0))
    };
    let star = {
        let state = state.clone();
        let track_at = Rc::clone(&track_at);
        move || {
            if let Some(track) = track_at() {
                state.toggle_star(&track);
            }
        }
    };
    let queue = {
        let state = state.clone();
        move || {
            if let Some(track) = track_at() {
                state.enqueue(&track);
            }
        }
    };
    vec![
        star_action(starred, star).into_element(),
        row_action(|| Icon::Plus, move || sleeve().faint, queue).into_element(),
    ]
}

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
            .unwrap_or_else(|| {
                if state.reading_library() {
                    "正在读取曲库…".to_owned()
                } else {
                    "在曲库里挑一张唱片".to_owned()
                }
            }),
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
            move || playlists(state.clone()),
        ))
}

/// 歌曲: the library's tracks, virtualized, read by pinyin so a Chinese title
/// sits where it is read rather than after every Latin one.
fn songs(state: AppState) -> impl IntoElement {
    // A library that is still being read is not an empty one: over a slow
    // link the read takes tens of seconds, and 「曲库里还没有歌曲」 would be a
    // lie for all of it. Each `when` carries its own bound condition, the way
    // the rest of the screen reads the state.
    let reading = {
        let state = state.clone();
        move || state.reading_library() && state.songs_ordered().is_empty()
    };
    let empty = {
        let state = state.clone();
        move || !state.reading_library() && state.songs_ordered().is_empty()
    };
    view()
        .flex_1()
        .min_h_0()
        .child(when(reading, move || {
            empty_state("正在读取曲库…", "唱片有点多，稍等一下就好。")
        }))
        .child(when(empty, move || {
            empty_state("曲库里还没有歌曲", "把音乐交给 Sonust，它会自己扫进来。")
        }))
        .child(when(
            {
                let state = state.clone();
                move || !state.songs_ordered().is_empty()
            },
            move || {
                let state = state.clone();
                let count = {
                    let state = state.clone();
                    move || state.songs_ordered().len()
                };
                // The rows' identities: a cell keeps its place by the track
                // it holds, so a library read again is new rows, not the old
                // ones with their cells.
                let for_keys = state.clone();
                list(count, move |at| {
                    let state = state.clone();
                    // A list recycles its cells, and the library is read
                    // again in place when the listener saves another server
                    // or refreshes: every word and every action here reads
                    // the track at the cell's *current* position, never the
                    // one that stood there when the cell was made.
                    let track_at = {
                        let state = state.clone();
                        move || state.songs_ordered().get(at.index()).cloned()
                    };
                    let press = {
                        let state = state.clone();
                        // The queue is the list as it is shown: what plays
                        // after this row is the next row down the screen.
                        move || state.play_tracks((*state.songs_ordered()).clone(), at.index())
                    };
                    let playing = {
                        let state = state.clone();
                        let track_at = track_at.clone();
                        move || {
                            state.playing()
                                && track_at().is_some_and(|track| {
                                    state.now().map(|now| now.id) == Some(track.id.0)
                                })
                        }
                    };
                    let actions = track_actions_of(&state, track_at.clone());
                    track_row(
                        art_of(state.clone(), 120, {
                            let track_at = track_at.clone();
                            move || track_at().and_then(|track| track.cover_id)
                        }),
                        {
                            let track_at = track_at.clone();
                            move || track_at().map(|track| track.mark()).unwrap_or_default()
                        },
                        {
                            let track_at = track_at.clone();
                            move || {
                                shade_of(
                                    track_at().map(|track| track.album_id.0.len()).unwrap_or(0),
                                )
                            }
                        },
                        {
                            let track_at = track_at.clone();
                            move || track_at().map(|track| track.title).unwrap_or_default()
                        },
                        {
                            let track_at = track_at.clone();
                            move || {
                                track_at()
                                    .map(|track| format!("{} · {}", track.artist, track.album))
                                    .unwrap_or_default()
                            }
                        },
                        {
                            let track_at = track_at.clone();
                            move || {
                                duration(
                                    track_at().map(|track| track.duration_secs).unwrap_or(0) as f32
                                )
                            }
                        },
                        playing,
                        press,
                        actions,
                    )
                    .into_element()
                })
                .key_at(move |index| {
                    for_keys
                        .songs_ordered()
                        .get(index)
                        .map(|track| track.id.0.clone())
                        .unwrap_or_default()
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
    let for_keys = state.clone();
    list(count, move |at| {
        let state = state.clone();
        // As in 歌曲: the cell is recycled and the library replaced in place,
        // so the sleeve and its two lines read the album at the cell's
        // current position.
        let album_at = {
            let state = state.clone();
            move || state.library().albums.get(at.index()).cloned()
        };
        let press = {
            let state = state.clone();
            let album_at = album_at.clone();
            move || {
                if let Some(album) = album_at() {
                    state.open_album(&album.id.0);
                }
            }
        };
        view()
            .flex_col()
            .pb_4()
            .on_press(press)
            .active(|s| s.opacity(0.7))
            .child(cover_fill(
                art_of(state.clone(), 320, {
                    let album_at = album_at.clone();
                    move || album_at().and_then(|album| album.cover_id)
                }),
                {
                    let album_at = album_at.clone();
                    move || album_at().map(|album| album.mark()).unwrap_or_default()
                },
                move || shade_of(at.index()),
            ))
            .child(
                text({
                    let album_at = album_at.clone();
                    move || album_at().map(|album| album.title).unwrap_or_default()
                })
                .mt_2()
                .truncate()
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || sleeve().text),
            )
            .child(
                text({
                    let album_at = album_at.clone();
                    move || album_at().map(|album| album.artist).unwrap_or_default()
                })
                .mt_0p5()
                .truncate()
                .text_size(px(12.0))
                .text_color(move || sleeve().muted),
            )
            .into_element()
    })
    .key_at(move |index| {
        for_keys
            .library()
            .albums
            .get(index)
            .map(|album| album.id.0.clone())
            .unwrap_or_default()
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

/// 歌单: the playlists the server holds, and a way to start a new one.
///
/// A new playlist takes the track playing now with it: an empty playlist is
/// something to fill later, and the listener is usually listening to the
/// thing they want in it.
fn playlists(state: AppState) -> impl IntoElement {
    let start = {
        let state = state.clone();
        move || {
            log::info!("new playlist: the entry row was pressed");
            state.start_new_playlist();
        }
    };
    let empty = {
        let state = state.clone();
        move || state.library().playlists.is_empty()
    };
    let rows = {
        let state = state.clone();
        move || {
            state
                .library()
                .playlists
                .iter()
                .cloned()
                .enumerate()
                .collect::<Vec<_>>()
        }
    };

    scroll().flex_1().scrollbar(false).child(
        view()
            .flex_col()
            .pb(px(24.0))
            // 新建歌单: one full-width row that opens the page for it. The
            // row is the press target — nothing pressable sits inside it — and
            // the field and the button live on that page, each in a row of its
            // own (see docs/evidence/README.md, "the hit test").
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2p5()
                    .min_h(px(52.0))
                    .mx_4()
                    .mt_3()
                    .mb_2()
                    .px_4()
                    .rounded(move || px(radius()))
                    .border_1()
                    .border_color(move || sleeve().hair)
                    .active(|s| s.bg(move || sleeve().s1))
                    .on_press(start)
                    .child(Icon::Plus.sized(18.0).text_color(move || sleeve().accent))
                    .child(
                        text("新建歌单")
                            .text_size(px(15.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || sleeve().text),
                    ),
            )
            .child(when(empty, move || {
                text("还没有歌单")
                    .px_4()
                    .py_3()
                    .text_size(px(13.0))
                    .text_color(move || sleeve().muted)
            }))
            .child(view().flex_col().child(each(
                rows,
                |(index, playlist): &(usize, sleeve_core::Playlist)| {
                    format!(
                        "{}:{}:{}:{}",
                        index, playlist.id.0, playlist.name, playlist.song_count
                    )
                },
                {
                    let state = state.clone();
                    move |item, _| {
                        let (index, playlist) = item.get();
                        playlist_row(state.clone(), index, &playlist).into_element()
                    }
                },
            ))),
    )
}

/// 新建歌单: the name, and one full-width button that makes the playlist.
///
/// A screen of its own rather than a pill beside the field: the field and the
/// button are each in a row of their own, inset with margins and carrying no
/// padding over what is pressed — nsh 0.11.1's Android hit test shifts a
/// pressable child of a padded container by that padding (see
/// docs/evidence/README.md, "the hit test") — and the button is as wide as a
/// thumb expects. The keyboard's own submit still works, as a second way.
///
/// A new playlist takes the track playing now with it: an empty playlist is
/// something to fill later, and the listener is usually listening to the thing
/// they want in it.
pub fn new_playlist(state: AppState) -> impl IntoElement {
    let name = signal(String::new());
    // Said when the button is pressed with nothing in the field: no request
    // goes out and no empty playlist is made.
    let unnamed = signal(false);
    let back = {
        let state = state.clone();
        move || {
            state.set_route(Route::Main);
            state.set_group(LibraryGroup::Playlists);
        }
    };
    let create = {
        let state = state.clone();
        let back = back.clone();
        move || {
            let text = name.get_untracked();
            let length = text.trim().chars().count();
            log::info!("new playlist: the create button was pressed (name length {length})");
            if text.trim().is_empty() {
                unnamed.set(true);
                return;
            }
            unnamed.set(false);
            state.create_playlist(&text);
            back();
        }
    };
    // The field is controlled: what is typed has to be put into the signal
    // itself, or `create` would read an empty name.
    let fill = {
        let unnamed = unnamed.clone();
        move |text: &str| {
            name.set(text.to_owned());
            if !text.trim().is_empty() {
                unnamed.set(false);
            }
        }
    };
    let cancel = {
        let back = back.clone();
        move || {
            log::info!("new playlist: cancel was pressed");
            back();
        }
    };
    let submit = {
        let create = create.clone();
        move |_: &str| create()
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
                .mx_2()
                .mt_3()
                .mb_2()
                .child(icon_button(Icon::ChevronDown, {
                    let back = back.clone();
                    move || back()
                }))
                .child(
                    text("新建歌单")
                        .text_size(px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || sleeve().text),
                ),
        )
        .child(
            view()
                .flex_col()
                .mx_4()
                .mt_2()
                .child(
                    text("歌单名称")
                        .text_size(px(12.0))
                        .text_color(move || sleeve().muted),
                )
                .child(
                    input()
                        .value(name)
                        .placeholder("比如：夜里听的")
                        .auto_correct(false)
                        .auto_capitalize(AutoCapitalize::None)
                        .h(px(48.0))
                        .mt_1p5()
                        .px_3()
                        .rounded(move || px(radius()))
                        .bg(move || sleeve().s1)
                        .border_1()
                        .border_color(move || sleeve().hair)
                        .text_size(px(16.0))
                        .text_color(move || sleeve().text)
                        .on_change(fill)
                        .on_submit(submit),
                ),
        )
        .child(
            view().mx_4().mt_5().child(
                view()
                    .w_full()
                    .h(px(48.0))
                    .rounded(move || px(radius()))
                    .bg(move || sleeve().accent)
                    .items_center()
                    .justify_center()
                    .active(|s| s.opacity(0.8))
                    .on_press(create)
                    .child(
                        text("创建歌单")
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || sleeve().on_accent),
                    ),
            ),
        )
        .child(when(
            {
                let unnamed = unnamed.clone();
                move || unnamed.get()
            },
            move || {
                view().mx_4().mt_3().child(
                    text("先给歌单起个名字")
                        .text_size(px(13.0))
                        .text_color(move || sleeve().muted),
                )
            },
        ))
        .child(
            view().mx_4().mt_2().child(
                view()
                    .w_full()
                    .h(px(48.0))
                    .rounded(move || px(radius()))
                    .items_center()
                    .justify_center()
                    .active(|s| s.bg(move || sleeve().s1))
                    .on_press(cancel)
                    .child(
                        text("取消")
                            .text_size(px(15.0))
                            .text_color(move || sleeve().muted),
                    ),
            ),
        )
}

/// One playlist of the list.
fn playlist_row(
    state: AppState,
    index: usize,
    playlist: &sleeve_core::Playlist,
) -> impl IntoElement {
    let open = {
        let state = state.clone();
        let id = playlist.id.0.clone();
        move || state.open_playlist(&id)
    };
    album_row(
        art(state.clone(), playlist.cover_id.clone(), 160),
        playlist.mark(),
        shade(index),
        playlist.name.clone(),
        format!("{} 首", playlist.song_count),
        open,
    )
}

// ── 歌单页 ────────────────────────────────────────────────────────────────

/// One playlist: its name, its tracks, and what can be done to it.
pub fn playlist(state: AppState) -> impl IntoElement {
    let close = {
        let state = state.clone();
        move || {
            state.set_route(Route::Main);
            state.set_group(LibraryGroup::Playlists);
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
                .gap_2()
                .mx_2()
                .mt_3()
                .mb_2()
                .child(icon_button(Icon::ChevronDown, close))
                .child(
                    text("歌单")
                        .text_size(px(12.0))
                        .text_color(move || sleeve().muted),
                ),
        )
        .child(when(
            {
                let state = state.clone();
                move || matches!(state.playlist_state(), PlaylistState::Loading)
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
                move || matches!(state.playlist_state(), PlaylistState::Failed)
            },
            move || empty_state("打不开这个歌单", "稍后再试，或者换一个。"),
        ))
        .child(when(
            {
                let state = state.clone();
                move || matches!(state.playlist_state(), PlaylistState::Loaded(_))
            },
            {
                let state = state.clone();
                move || playlist_page(state.clone())
            },
        ))
}

/// One playlist page.
///
/// Its name, its count and its tracks are bound to the state rather than read
/// once: a playlist that is read again while the page is open — a track added
/// from the screen beside it, one taken out here — redraws where it stands.
fn playlist_page(state: AppState) -> AnyElement {
    let Some(detail) = state.playlist_current() else {
        return view().into_element();
    };
    let playlist_id = detail.playlist.id.0.clone();
    let cover_id = detail.playlist.cover_id.clone();
    let mark = detail.playlist.mark();

    let play_all = {
        let state = state.clone();
        move || state.play_playlist(None)
    };
    let add_now = {
        let state = state.clone();
        let id = playlist_id.clone();
        move || state.add_now_playing_to(&id)
    };
    let delete = {
        let state = state.clone();
        let id = playlist_id.clone();
        move || state.delete_playlist(&id)
    };
    let name = {
        let state = state.clone();
        move || state.playlist_name()
    };
    let count = {
        let state = state.clone();
        move || format!("{} 首", state.playlist_tracks().len())
    };
    let empty = {
        let state = state.clone();
        move || state.playlist_tracks().is_empty()
    };
    let rows = {
        let state = state.clone();
        move || state.playlist_tracks()
    };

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
                        .child(view().w(px(160.0)).child(cover_fill(
                            art(state.clone(), cover_id, 480),
                            mark,
                            shade(0),
                        )))
                        .child(
                            text(name)
                                .mt_4()
                                .text_size(px(22.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(move || sleeve().text),
                        )
                        .child(
                            text(count)
                                .mt_1()
                                .text_size(px(14.0))
                                .text_color(move || sleeve().muted),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_3()
                                .mt_5()
                                .child(pill("播放", Icon::Play, play_all))
                                .child(ghost_pill("把正在播放加入", add_now)),
                        )
                        .child(
                            view().mt_3().child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_1p5()
                                    .on_press(delete)
                                    .active(|s| s.opacity(0.6))
                                    .child(
                                        Icon::Trash.sized(15.0).text_color(move || sleeve().muted),
                                    )
                                    .child(
                                        text("删除这个歌单")
                                            .text_size(px(13.0))
                                            .text_color(move || sleeve().muted),
                                    ),
                            ),
                        ),
                )
                .child(when(empty, move || {
                    empty_state(
                        "这个歌单还是空的",
                        "在正在播放时按上面的按钮，把那一首放进来。",
                    )
                }))
                .child(view().flex_col().child(each(
                    rows,
                    |(index, track): &(usize, sleeve_core::Track)| {
                        format!("{index}:{}", track.id.0)
                    },
                    {
                        let state = state.clone();
                        let playlist_id = playlist_id.clone();
                        move |item, _| {
                            let (index, track) = item.get();
                            let press = {
                                let state = state.clone();
                                move || state.play_playlist(Some(index))
                            };
                            let playing = {
                                let state = state.clone();
                                let id = track.id.0.clone();
                                move || {
                                    state.playing()
                                        && state.now().map(|now| now.id == id).unwrap_or(false)
                                }
                            };
                            let remove = {
                                let state = state.clone();
                                let id = playlist_id.clone();
                                move || state.remove_from_playlist(&id, index)
                            };
                            queue_row(
                                state.clone(),
                                index,
                                &track,
                                duration(track.duration_secs as f32),
                                playing,
                                press,
                                {
                                    let mut actions = track_actions(&state, &track);
                                    actions.push(
                                        row_action(|| Icon::Close, move || sleeve().faint, remove)
                                            .into_element(),
                                    );
                                    actions
                                },
                            )
                            .into_element()
                        }
                    },
                ))),
        )
        .into_element()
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
                            let starred = {
                                let state = state.clone();
                                move || state.is_starred(&track.get().id.0)
                            };
                            let star = {
                                let state = state.clone();
                                move || {
                                    let track = track.get();
                                    state.toggle_star(&track);
                                }
                            };
                            let queue = {
                                let state = state.clone();
                                move || {
                                    let track = track.get();
                                    state.enqueue(&track);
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
                                vec![
                                    star_action(starred, star).into_element(),
                                    row_action(|| Icon::Plus, move || sleeve().faint, queue)
                                        .into_element(),
                                ],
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
    let clear = {
        let state = state.clone();
        move || state.clear_cache()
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
                .mx_2()
                .mt_3()
                .mb_2()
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
                            .mt_1()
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
                                            // A test says the server answered, and
                                            // nothing more: it does not connect the
                                            // app, and the line must not let it look
                                            // as though it had.
                                            Some(TestResult::Ok) => {
                                                if state.connection().is_connected()
                                                    && state.test_would_switch()
                                                {
                                                    ("连接正常 · 还未切换", false)
                                                } else {
                                                    ("连接正常", false)
                                                }
                                            }
                                            Some(TestResult::Auth) => ("登录信息已失效", true),
                                            _ => ("无法连接服务器", true),
                                        };
                                        status_line(sentence.to_owned(), warning)
                                    }
                                },
                            )),
                    )
                    .child(view().mt_6().child(pill("保存并连接", Icon::Check, save)))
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
                                // Which server, as well as which program: the
                                // same Sonust answers from two libraries, and
                                // the settings page is where the address lives.
                                let host = state.connected_host().unwrap_or_default();
                                let line = if host.is_empty() {
                                    format!("已连接 · {server}")
                                } else {
                                    format!("已连接 · {host} · {server}")
                                };
                                view().pt_5().child(
                                    text(line)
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
                            .child(view().h(px(1.0)).w_full().bg(move || sleeve().hair))
                            .child(
                                text(
                                    "已保存的连接用系统的密钥库加密存放，\
                                      不写进日志，也不进这个应用的明文文件。",
                                )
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
                    )
                    // The audio kept on the phone: what makes a weak network
                    // survivable, and the one place to ask for the space back.
                    // A size and a button — an amount, not how the player
                    // works, so it stays here with the rest of the settings
                    // and never appears on the main screens.
                    .child(
                        view()
                            .flex_col()
                            .mt(px(34.0))
                            .child(view().h(px(1.0)).w_full().bg(move || sleeve().hair))
                            .child(
                                text("放过的曲目会留在手机上，弱网或断网时接着放。")
                                    .pt_4()
                                    .pb_3()
                                    .text_size(px(12.0))
                                    .text_color(move || sleeve().muted),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_3()
                                    .child(when(
                                        {
                                            let state = state.clone();
                                            move || state.cache_bytes().is_some()
                                        },
                                        {
                                            let state = state.clone();
                                            move || {
                                                text({
                                                    let state = state.clone();
                                                    move || {
                                                        cache_size(state.cache_bytes().unwrap_or(0))
                                                    }
                                                })
                                                .text_size(px(13.0))
                                                .text_color(move || sleeve().muted)
                                            }
                                        },
                                    ))
                                    .child(ghost_pill("清除缓存", clear))
                                    .child(when(
                                        {
                                            let state = state.clone();
                                            move || state.cache_bytes() == Some(0)
                                        },
                                        move || {
                                            text("已清空")
                                                .text_size(px(13.0))
                                                .text_color(move || sleeve().muted)
                                        },
                                    )),
                            ),
                    ),
            ),
        )
}

/// A cache size as a listener reads it: megabytes, one decimal.
fn cache_size(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    format!("已缓存 {:.1} MB", bytes as f64 / MIB)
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
                .mx_2()
                .mt_3()
                .mb_2()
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
                track_actions(&state, track),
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
                                .mt_5()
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
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        text({
                                            let state = state.clone();
                                            move || {
                                                state
                                                    .now()
                                                    .map(|now| now.artist)
                                                    .unwrap_or_default()
                                            }
                                        })
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .mt_1()
                                        .text_size(px(16.0))
                                        .text_color(move || sleeve().muted),
                                    )
                                    // 收藏: the star of the track playing now,
                                    // on the server as soon as it is tapped.
                                    .child(star_action(
                                        {
                                            let state = state.clone();
                                            move || {
                                                state
                                                    .now()
                                                    .map(|now| state.is_starred(&now.id))
                                                    .unwrap_or(false)
                                            }
                                        },
                                        {
                                            let state = state.clone();
                                            move || {
                                                if let Some(track) =
                                                    state.queue_snapshot().current().cloned()
                                                {
                                                    state.toggle_star(&track);
                                                }
                                            }
                                        },
                                    )),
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
                            .mt_3()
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
                    )
                    .child(lyrics_panel(state.clone())),
            ),
        )
}

/// 歌词: the words of the track under the transport.
///
/// A sheet the server timed is drawn as lines that say which one is playing,
/// and a tap on a line goes there. A sheet with no times is drawn as plain
/// words and never highlights anything: the page does not pretend to know
/// where a line belongs. A track the server has no words for says so quietly.
fn lyrics_panel(state: AppState) -> impl IntoElement {
    view()
        .w_full()
        .items_center()
        .pt_6()
        .child(view().h(px(1.0)).w_full().bg(move || sleeve().hair))
        .child(
            view()
                .w_full()
                .pt_5()
                .child(when(
                    {
                        let state = state.clone();
                        move || matches!(state.lyrics(), LyricsState::None)
                    },
                    move || quiet_line("这首歌没有歌词"),
                ))
                .child(when(
                    {
                        let state = state.clone();
                        move || matches!(state.lyrics(), LyricsState::Loading)
                    },
                    move || quiet_line("正在取歌词…"),
                ))
                .child(when(
                    {
                        let state = state.clone();
                        move || matches!(state.lyrics(), LyricsState::Loaded(_))
                    },
                    move || lyrics_lines(state.clone()),
                )),
        )
}

/// One quiet line where a lyric sheet would be.
fn quiet_line(sentence: &'static str) -> impl IntoElement {
    view().w_full().items_center().child(
        text(sentence)
            .text_size(px(13.0))
            .text_center()
            .text_color(move || sleeve().muted),
    )
}

/// The lines of the sheet on screen.
fn lyrics_lines(state: AppState) -> impl IntoElement {
    let LyricsState::Loaded(sheet) = state.lyrics() else {
        return view().into_element();
    };
    let synced = sheet.synced();
    let rows = sheet
        .lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let words = line.text.clone();
            let highlight = {
                let state = state.clone();
                move || state.lyric_line() == Some(index)
            };
            let color = {
                let highlight = highlight.clone();
                move || {
                    if highlight() {
                        sleeve().accent
                    } else {
                        sleeve().muted
                    }
                }
            };
            let mut row = view().w_full().items_center().py_2();
            if synced {
                // A timed line goes there when it is tapped.
                let seek = {
                    let state = state.clone();
                    move || state.seek_to_line(index)
                };
                row = row.on_press(seek);
            }
            row.child(
                text(words)
                    .text_size(px(if synced { 16.0 } else { 14.0 }))
                    .text_center()
                    .text_color(color)
                    .style_when(highlight, |s| s.font_weight(FontWeight::SEMIBOLD)),
            )
        })
        .collect::<Vec<_>>();
    view().w_full().flex_col().children(rows).into_element()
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
                move || state.queue_snapshot().len() == 0
            },
            // A plain padded line rather than the centred `empty_state`: the
            // page is a column whose only other child is a scrolling list, and
            // a `flex_1` branch there drew nothing on the device.
            move || {
                view()
                    .px_4()
                    .pt_6()
                    .child(
                        text("队列是空的")
                            .text_size(px(16.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || sleeve().text),
                    )
                    .child(
                        text("在曲库、搜索或歌单里点一首，就会放进来。")
                            .mt_1p5()
                            .text_size(px(13.0))
                            .text_color(move || sleeve().muted),
                    )
            },
        ))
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
///
/// Every row says what can be done to it — the one playing can be starred, the
/// ones after it can be moved up to play next or taken out — and the whole
/// queue can be emptied. What each of those means is the reducer's rule; this
/// only asks it.
///
/// The rows are keyed by their track and the buttons ask by track id, and the
/// list is bound rather than read once: a row taken out, a track moved up, a
/// queue that ends because the last track was cleared redraws where it stands.
fn queue_body(state: AppState) -> impl IntoElement {
    let current = {
        let state = state.clone();
        move || {
            state
                .queue_current()
                .map(|track| vec![(0usize, track)])
                .unwrap_or_default()
        }
    };
    let upcoming = {
        let state = state.clone();
        move || state.queue_upcoming()
    };
    let count = {
        let state = state.clone();
        move || format!("正在播放 · 队列里 {} 首", state.queue_snapshot().len())
    };
    let coming = {
        let state = state.clone();
        move || format!("接下来 {} 首", state.queue_upcoming().len())
    };
    let clear = {
        let state = state.clone();
        move || state.queue_clear()
    };

    scroll().flex_1().scrollbar(false).child(
        view()
            .flex_col()
            .pb(px(24.0))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .pr_2()
                    .child(
                        text(count)
                            .px_4()
                            .py_2()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || sleeve().muted),
                    )
                    .child(
                        view()
                            .on_press(clear)
                            .px_2()
                            .py_1p5()
                            .active(|s| s.opacity(0.6))
                            .child(
                                text("清空")
                                    .text_size(px(13.0))
                                    .text_color(move || sleeve().muted),
                            ),
                    ),
            )
            .child(view().flex_col().child(each(
                current,
                |(position, track): &(usize, sleeve_core::Track)| {
                    format!("{position}:{}", track.id.0)
                },
                {
                    let state = state.clone();
                    move |item, _| {
                        let (_, track) = item.get();
                        let playing = {
                            let state = state.clone();
                            move || state.playing()
                        };
                        queue_row(
                            state.clone(),
                            0,
                            &track,
                            String::new(),
                            playing,
                            || {},
                            vec![
                                star_action(
                                    {
                                        let state = state.clone();
                                        let id = track.id.0.clone();
                                        move || state.is_starred(&id)
                                    },
                                    {
                                        let state = state.clone();
                                        let track = track.clone();
                                        move || state.toggle_star(&track)
                                    },
                                )
                                .into_element(),
                            ],
                        )
                        .into_element()
                    }
                },
            )))
            .child(
                text(coming)
                    .px_4()
                    .pt_5()
                    .pb_2()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || sleeve().muted),
            )
            .child(view().flex_col().child(each(
                upcoming,
                |(position, track): &(usize, sleeve_core::Track)| {
                    format!("{position}:{}", track.id.0)
                },
                {
                    let state = state.clone();
                    move |item, _| {
                        let (position, track) = item.get();
                        let id = track.id.0.clone();
                        let jump = {
                            let state = state.clone();
                            let id = id.clone();
                            move || state.jump_to_track(&id)
                        };
                        let play_next = {
                            let state = state.clone();
                            let id = id.clone();
                            move || state.queue_play_next_track(&id)
                        };
                        let remove = {
                            let state = state.clone();
                            let id = id.clone();
                            move || state.queue_remove_track(&id)
                        };
                        let playing = {
                            let state = state.clone();
                            let id = id.clone();
                            move || {
                                state.playing()
                                    && state.now().map(|now| now.id == id).unwrap_or(false)
                            }
                        };
                        queue_row(
                            state.clone(),
                            position,
                            &track,
                            duration(track.duration_secs as f32),
                            playing,
                            jump,
                            vec![
                                row_action(|| Icon::PlayNext, move || sleeve().faint, play_next)
                                    .into_element(),
                                row_action(|| Icon::Close, move || sleeve().faint, remove)
                                    .into_element(),
                            ],
                        )
                        .into_element()
                    }
                },
            ))),
    )
}

/// One row of the queue: the sleeve, the track, its length when it is not the
/// one playing, and the actions the row offers.
fn queue_row(
    state: AppState,
    shade_index: usize,
    track: &sleeve_core::Track,
    length: String,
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
        .child(cover(
            44.0,
            art(state.clone(), track.cover_id.clone(), 120),
            track.mark(),
            shade(shade_index),
        ))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .flex_col()
                .child(
                    text(track.title.clone())
                        .truncate()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(for_title)
                        .style_when(for_weight, |s| s.font_weight(FontWeight::SEMIBOLD)),
                )
                .child(
                    text(format!("{} · {}", track.artist, track.album))
                        .mt_0p5()
                        .truncate()
                        .text_size(px(12.0))
                        .text_color(move || sleeve().muted),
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
