//! The pages of M0A: 听 (listen) and 曲库 (library), and the quiet empty
//! states of the two tabs whose milestone has not come yet.
//!
//! Every screen here draws the mock catalog: no network, no credentials, and
//! nothing on screen that a listener would not want to see — no stream URLs,
//! no bitrates, no buffer times, no error codes, no server addresses.

use nsh_core::element::{FontWeight, ImageSrc};
use nsh_core::prelude::*;

use crate::icons::Icon;
use crate::state::{AppState, LibraryGroup, Tab, duration};
use crate::theme::{radius, sleeve};
use crate::widgets::{
    album_row, cover, cover_fill, empty_state, page_head, section, shade, shelf_card, track_row,
};

/// 听: what is playing, what played recently, what arrived recently.
pub fn listen(state: AppState) -> impl IntoElement {
    scroll().flex_1().scrollbar(false).child(
        view()
            .flex_col()
            .pb(px(12.0))
            .child(page_head("听", Some(Icon::Sliders)))
            .child(hero(state.clone()))
            .child(section("最近播放", shelf(state.clone())))
            .child(section("最近添加", added(state))),
    )
}

/// The hero: the sleeve, the track, and the one button that matters.
fn hero(state: AppState) -> impl IntoElement {
    let eyebrow = {
        let state = state.clone();
        move || {
            if state.now().playing {
                "正在播放"
            } else {
                "继续播放"
            }
        }
    };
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
    let time = {
        let state = state.clone();
        move || format!("0:00 / {}", duration(state.now().length_secs))
    };
    let toggle = {
        let state = state.clone();
        move || state.toggle()
    };
    let play_icon = {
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
        .gap_3()
        .px_4()
        .pt_0p5()
        .pb_4()
        .child(cover(124.0, mark, tint))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .child(
                    text(eyebrow)
                        .mb(px(5.0))
                        .text_size(px(12.0))
                        .text_color(move || sleeve().muted),
                )
                .child(
                    text(title)
                        .truncate()
                        .text_size(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || sleeve().text),
                )
                .child(
                    text(sub)
                        .mt_0p5()
                        .truncate()
                        .text_size(px(13.0))
                        .text_color(move || sleeve().muted),
                )
                // The seam: the progress rail, empty until M0B reports a
                // position.
                .child(
                    view()
                        .mt_2p5()
                        .mb_1p5()
                        .h(px(2.0))
                        .w_full()
                        .rounded(px(2.0))
                        .bg(move || sleeve().track),
                )
                .child(
                    text(time)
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
                .on_press(toggle)
                .child(
                    svg(move || ImageSrc::svg_markup(play_icon().markup()))
                        .size(px(19.0))
                        .text_color(move || sleeve().on_accent),
                ),
        )
}

/// 最近播放: a shelf of sleeves that scrolls sideways.
fn shelf(state: AppState) -> impl IntoElement {
    let catalog = state.catalog.clone();
    let cards = catalog
        .recent_albums
        .iter()
        .enumerate()
        .map(|(index, album)| {
            shelf_card(
                album.mark(),
                shade(index),
                album.title.clone(),
                album.artist.clone(),
            )
        });
    scroll().horizontal().scrollbar(false).child(
        view()
            .flex_row()
            .gap(px(14.0))
            .px_4()
            .pb_4()
            .children(cards),
    )
}

/// 最近添加: the last albums the library took in.
fn added(state: AppState) -> impl IntoElement {
    let catalog = state.catalog.clone();
    let rows = catalog
        .recently_added
        .iter()
        .enumerate()
        .map(|(index, album)| {
            album_row(
                album.mark(),
                shade(index + 1),
                album.title.clone(),
                format!("{} · {}", album.artist, album.year),
            )
        });
    view().flex_col().pb_3().children(rows)
}

/// 曲库: the search entry, the groups, and the group's list.
pub fn library(state: AppState) -> impl IntoElement {
    view()
        .flex_1()
        .min_h_0()
        .flex_col()
        .child(page_head("曲库", Some(Icon::Sliders)))
        .child(search_entry(state.clone()))
        .child(group_row(state.clone()))
        // Each group is a reactive branch: the one showing is disposed when
        // another is picked, and made again when it comes back.
        .child(when(
            {
                let state = state.clone();
                move || state.group.get() == LibraryGroup::Songs
            },
            {
                let state = state.clone();
                move || songs(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.group.get() == LibraryGroup::Albums
            },
            {
                let state = state.clone();
                move || albums(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.group.get() == LibraryGroup::Artists
            },
            {
                let state = state.clone();
                move || artists(state.clone())
            },
        ))
        .child(when(
            {
                let state = state.clone();
                move || state.group.get() == LibraryGroup::Playlists
            },
            move || empty_state("还没有歌单", "在 Sonust 上建一个歌单，它会出现在这里。"),
        ))
}

/// The search field the library opens with: pressing it goes to 搜索.
fn search_entry(state: AppState) -> impl IntoElement {
    let go = move || state.tab.set(Tab::Search);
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
        move || state.group.set(group)
    };
    let is_selected = {
        let state = state.clone();
        move || state.group.get() == group
    };
    let label_color = {
        let state = state.clone();
        move || {
            if state.group.get() == group {
                sleeve().text
            } else {
                sleeve().muted
            }
        }
    };
    let bar_color = {
        let state = state.clone();
        move || {
            if state.group.get() == group {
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

/// 歌曲: ten thousand rows, virtualized — only the rows around the viewport
/// exist, and a cell that scrolls away is reused for the row that comes in.
fn songs(state: AppState) -> impl IntoElement {
    let state = state.clone();
    let count = {
        let state = state.clone();
        move || state.catalog.library.len()
    };
    list(count, move |at| {
        let catalog = state.catalog.clone();
        let queue = state.queue;
        let press = {
            let state = state.clone();
            move || {
                let index = at.index();
                state.play_index(index);
            }
        };
        let mark = {
            let catalog = catalog.clone();
            move || catalog.library[at.index()].mark()
        };
        let tint = {
            let catalog = catalog.clone();
            move || {
                if catalog.library[at.index()].album_id.0 % 2 == 0 {
                    sleeve().art_b
                } else {
                    sleeve().art_a
                }
            }
        };
        let title = {
            let catalog = catalog.clone();
            move || catalog.library[at.index()].title.clone()
        };
        let sub = {
            let catalog = catalog.clone();
            move || {
                let track = &catalog.library[at.index()];
                format!("{} · {}", track.artist, track.album)
            }
        };
        let length = {
            let catalog = catalog.clone();
            move || duration(catalog.library[at.index()].duration_secs)
        };
        // Only copyable things are captured here, so the binding can be read
        // more than once: the queue handle and the cell's position.
        let playing = move || {
            queue.with(|queue| {
                queue.playing() && queue.position_of(at.index()) == Some(queue.cursor())
            })
        };
        track_row(mark, tint, title, sub, length, playing, press)
    })
    .estimated_item_size(px(62.0))
    .scrollbar(false)
    .content_padding_bottom(px(8.0))
    .flex_1()
}

/// 专辑: the library's albums as a virtualized two-column grid.
fn albums(state: AppState) -> impl IntoElement {
    let count = {
        let state = state.clone();
        move || state.catalog.albums.len()
    };
    list(count, move |at| {
        let catalog = state.catalog.clone();
        let mark = {
            let catalog = catalog.clone();
            move || catalog.albums[at.index()].mark()
        };
        let tint = {
            let catalog = catalog.clone();
            move || {
                if catalog.albums[at.index()].id.0 % 2 == 0 {
                    sleeve().art_b
                } else {
                    sleeve().art_a
                }
            }
        };
        let title = {
            let catalog = catalog.clone();
            move || catalog.albums[at.index()].title.clone()
        };
        let sub = {
            let catalog = catalog.clone();
            move || {
                let album = &catalog.albums[at.index()];
                format!("{} · {}", album.artist, album.year)
            }
        };
        view()
            .flex_col()
            .pb_4()
            .active(|s| s.opacity(0.7))
            .child(cover_fill(mark, tint))
            .child(
                text(title)
                    .mt_2()
                    .truncate()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || sleeve().text),
            )
            .child(
                text(sub)
                    .mt_0p5()
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(move || sleeve().muted),
            )
    })
    .estimated_item_size(px(212.0))
    .columns(2)
    .content_padding(px(16.0))
    .row_gap(px(18.0))
    .column_gap(px(16.0))
    .scrollbar(false)
    .flex_1()
}

/// 艺人: one row per artist of the library.
fn artists(state: AppState) -> impl IntoElement {
    let catalog = state.catalog.clone();
    let rows = catalog.artists.iter().map(|artist| {
        view()
            .flex_row()
            .items_center()
            .gap_3()
            .min_h(px(64.0))
            .px_4()
            .py_2()
            .active(|s| s.bg(move || sleeve().s1))
            .child(
                view()
                    .flex_1()
                    .min_w_0()
                    .flex_col()
                    .child(
                        text(artist.name.clone())
                            .truncate()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || sleeve().text),
                    )
                    .child(
                        text(format!("{} 张专辑", artist.album_count))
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
    });
    scroll()
        .flex_1()
        .scrollbar(false)
        .child(view().flex_col().py_1().children(rows))
}

/// 搜索: the empty state M0A ships, before `sleeve-sonust` lands.
pub fn search(state: AppState) -> impl IntoElement {
    let _ = state;
    view()
        .flex_1()
        .min_h_0()
        .flex_col()
        .child(page_head("搜索", None))
        .child(empty_state(
            "还没有可以搜索的东西",
            "连上 Sonust 之后，歌曲、专辑和艺人都能在这里搜到。",
        ))
}

/// 下载: the empty state M0A ships.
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
