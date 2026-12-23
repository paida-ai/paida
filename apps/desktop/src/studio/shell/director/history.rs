//! Project-scoped history browsing: device-local AI threads (via `paida_feature_history`)
//! alongside canvas local notes. Browsing never navigates away, selects a node,
//! writes a note, or replaces the unfinished composer.
use super::chat::{
    DIRECTOR_HISTORY, DIRECTOR_RT, has_thread_history, history_tab, show_history_tabs,
};
use super::*;
use crate::canvas::Node;
use paida_feature_history::{HistoryEvent, HistoryTab};
use paida_ui::appearance::Elevation;

pub(super) fn notes(s: &Studio) -> impl Iterator<Item = &Node> {
    s.board
        .nodes
        .values()
        .rev()
        .filter(|n| n.role() == crate::canvas::AssetRole::Note && !n.prompt.trim().is_empty())
}

pub(super) fn has_any_history(s: &Studio) -> bool {
    notes(s).next().is_some() || has_thread_history(s)
}

fn preview(node: &Node, count: usize) -> String {
    trim(
        &node.prompt.split_whitespace().collect::<Vec<_>>().join(" "),
        count,
    )
}

pub(super) fn title_button(s: &Studio) -> El {
    if !has_any_history(s) {
        return caption("新会话", font::CONTROL, font::MEDIUM, INK)
            .key("director-empty")
            .absolute(space::MD, 18.);
    }
    let label_text = if s.shell.work.floating.fresh {
        "新会话"
    } else if s.shell.work.floating.reading.is_some() {
        "手记详情"
    } else if show_history_tabs(s) && s.session.director_current().is_some() {
        "历史对话"
    } else if show_history_tabs(s) {
        "历史记录"
    } else {
        "手记记录"
    };
    let btn = controls::action(
        "list-conversations",
        "本项目的历史记录",
        116.,
        metrics::ROW,
        |s: &mut Studio, tx| {
            let float = &mut s.shell.work.floating;
            float.history = !float.history;
            if float.history {
                s.shell
                    .work
                    .slots
                    .get_or_default(&DIRECTOR_RT)
                    .history_dirty = true;
                super::chat::sync_director_state(s);
            }
            tx.blur();
        },
    )
    .radius(radius::ELEMENT)
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .a11y_selected(s.shell.work.floating.history)
    .child(txt(label_text, font::CONTROL, INK, space::XS, space::XS))
    .child(
        icon("drop", font::CONTROL, LESS)
            .absolute(18. + label_text.chars().count() as f32 * font::CONTROL, 11.),
    );
    paida_ui::hint::<Studio>(btn, "list-conversations", "查看当前项目的对话和手记")
        .absolute(space::XS, 10.)
}

pub(super) fn overlay(s: &Studio, w: f32, h: f32) -> Option<El> {
    let float = &s.shell.work.floating;
    let t = float.reveal.read(float.history);
    if (!float.history && t <= 0.) || !has_any_history(s) {
        return None;
    }
    let dual = show_history_tabs(s);
    let tab = if dual {
        history_tab(s)
    } else {
        HistoryTab::Notes
    };
    let width = (w - space::XL).min(328.);
    let rt = s.shell.work.slots.get(&DIRECTOR_RT);
    let hist = s.shell.work.slots.get(&DIRECTOR_HISTORY);
    let note_items: Vec<_> = if dual {
        let items = s.director_note_items();
        let kept_ids: std::collections::BTreeSet<u64> = match hist {
            Some(hs) => hs.filter_notes(&items).into_iter().map(|n| n.id).collect(),
            None => items.into_iter().map(|n| n.id).collect(),
        };
        notes(s).filter(|n| kept_ids.contains(&n.id)).collect()
    } else {
        notes(s).collect()
    };
    let empty_threads = Vec::new();
    let thread_src = rt.map_or(empty_threads.as_slice(), |r| r.history_cache.as_slice());
    let filtered_threads = match hist {
        Some(hs) => hs.filter_threads(thread_src),
        None => thread_src.iter().collect(),
    };
    let row_count = match tab {
        HistoryTab::Threads => filtered_threads.len().max(1),
        HistoryTab::Notes => note_items.len().max(1),
    };
    let extra_top = if dual { 66. } else { 0. };
    let height = (56. + extra_top + row_count as f32 * 58.)
        .min(h - 80.)
        .min(392.);
    let list_y = 44. + extra_top;
    let list_h = (height - list_y - space::XS).max(40.);

    let mut log = rune::col()
        .size(width - space::MD, list_h)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);

    if tab == HistoryTab::Threads {
        if filtered_threads.is_empty() {
            log = log.child(center(
                "暂无本地对话记录",
                font::BODY,
                MUTED,
                width - space::MD,
                58.,
            ));
        } else {
            let active_tid = s.session.director_current().map(|t| t.id);
            for item in filtered_threads {
                let id = item.id;
                let selected = active_tid == Some(id);
                let busy = s.session.director_busy();
                let row = controls::action(
                    format!("director-thread-{id}"),
                    format!("打开对话 {}", item.title),
                    width - space::MD,
                    58.,
                    move |s: &mut Studio, tx| {
                        s.director_dispatch_history(HistoryEvent::OpenThread { id, busy }, tx);
                    },
                )
                .shrink_by(0.)
                .radius(radius::ELEMENT)
                .a11y_selected(selected)
                .hover(c(ROW.hover))
                .press(c(ROW.pressed))
                .child(txt(
                    trim(&item.title, 18),
                    font::BODY,
                    INK,
                    space::SM,
                    space::XS,
                ))
                .child(
                    txt(trim(&item.model, 24), font::CAPTION, LESS, space::SM, 31.)
                        .max_w(width - 48.)
                        .single_line()
                        .truncate_fade(),
                );
                log = log.child(if selected {
                    row.fill(c(TOOL.active))
                } else {
                    row
                });
            }
        }
    } else if note_items.is_empty() {
        log = log.child(center(
            "当前画布还没有手记",
            font::BODY,
            MUTED,
            width - space::MD,
            58.,
        ));
    } else {
        for note in note_items {
            let id = note.id;
            let selected = float.reading == Some(id);
            let row = controls::action(
                format!("director-history-{id}"),
                format!("查看{}", note.title),
                width - space::MD,
                58.,
                move |s: &mut Studio, tx| {
                    s.director_dispatch_history(HistoryEvent::ReadNote(id), tx);
                },
            )
            .shrink_by(0.)
            .radius(radius::ELEMENT)
            .a11y_selected(selected)
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .child(txt(
                trim(&note.title, 16),
                font::BODY,
                INK,
                space::SM,
                space::XS,
            ))
            .child(
                txt(preview(note, 26), font::CAPTION, LESS, space::SM, 31.)
                    .max_w(width - 48.)
                    .single_line()
                    .truncate_fade(),
            );
            log = log.child(if selected {
                row.fill(c(TOOL.active))
            } else {
                row
            });
        }
    }

    let mut menu = rect(
        space::SM,
        50. - space::XS * (1. - t),
        width,
        height,
        radius::MENU,
        MENU,
    )
    .key("director-history")
    .role("menu")
    .label(if dual {
        "本项目历史"
    } else {
        "本画布手记"
    })
    .elevation(POPOVER_SHADOW)
    .child(super::super::panel_backing(width, height))
    .child(title(
        if dual {
            "本项目历史"
        } else {
            "本画布手记"
        },
        font::BODY,
        space::MD,
        14.,
    ))
    .child(
        controls::tool(
            "director-history-back",
            "close",
            "返回当前会话",
            metrics::HIT,
            metrics::HIT,
            Style::Plain,
            |s: &mut Studio, tx| s.director_dispatch_history(HistoryEvent::Close, tx),
        )
        .absolute(width - 40., 6.),
    );

    if dual {
        let half = (width - space::MD - space::XXS) * 0.5;
        menu = menu
            .child(
                controls::select(
                    "history-tab-threads",
                    "对话记录",
                    half,
                    26.,
                    tab == HistoryTab::Threads,
                    |s: &mut Studio, tx| {
                        s.director_dispatch_history(HistoryEvent::SetTab(HistoryTab::Threads), tx);
                    },
                )
                .absolute(space::XS, 42.),
            )
            .child(
                controls::select(
                    "history-tab-notes",
                    "本地手记",
                    half,
                    26.,
                    tab == HistoryTab::Notes,
                    |s: &mut Studio, tx| {
                        s.director_dispatch_history(HistoryEvent::SetTab(HistoryTab::Notes), tx);
                    },
                )
                .absolute(space::XS + half + space::XXS, 42.),
            );
        if let Some(rt) = rt {
            let search = rune::text_input(
                &rt.history_search,
                rune::TextStyle::new(font::CAPTION, font::NORMAL),
            )
            .key("director-history-search")
            .label("搜索历史记录")
            .placeholder("搜索对话或模型…", c(PLACEHOLDER))
            .color(c(INK))
            .caret(c(BLUE), c(SELECTION))
            .size(width - space::MD * 2., 26.)
            .on_edit(|s: &mut Studio| {
                &mut s
                    .shell
                    .work
                    .slots
                    .get_or_default(&DIRECTOR_RT)
                    .history_search
            });
            menu = menu.child(
                el().size(width - space::MD, 28.)
                    .radius(radius::ELEMENT)
                    .fill(c(INPUT))
                    .border(space::HAIR, c(EDGE))
                    .child(search.absolute(space::XS, 4.))
                    .absolute(space::XS, 74.),
            );
        }
    }

    let menu = menu.child(log.absolute(space::XS, list_y)).layer_opacity(t);
    let layer = box_at(0., 0., w, h)
        .child(
            super::super::scrim(w, h).on_press(|s: &mut Studio, tx: &mut Tx| {
                s.director_dispatch_history(HistoryEvent::Close, tx);
            }),
        )
        .child(menu);
    Some(if float.history { layer } else { layer.inert() })
}

pub(super) fn reading(s: &Studio, w: f32, h: f32) -> Option<El> {
    let id = s.shell.work.floating.reading?;
    let note = s.board.get(id).filter(|n| n.kind == Kind::Text)?;
    let mut content = rune::col()
        .size(w, h - 84.)
        .key("director-reading")
        .clip_rounded(radius::CONTROL)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .padding(space::SM)
        .fill(c(CARD))
        .child(
            label(note.prompt.clone(), font::BODY, INK)
                .max_w(w - 32.)
                .wrap()
                .shrink_by(0.),
        );
    for source in s.board.inputs(id).iter().filter_map(|id| s.board.get(*id)) {
        content = content.child(
            label(
                format!("@ {}", trim(&source.title, 18)),
                font::CAPTION,
                LESS,
            )
            .shrink_by(0.),
        );
    }
    Some(
        el().size(w, h)
            .child(title(trim(&note.title, 16), font::CONTROL, 0., 6.))
            .child(
                controls::tool(
                    "director-return",
                    "back",
                    "返回全部内容",
                    metrics::HIT,
                    metrics::HIT,
                    Style::Plain,
                    |s: &mut Studio, _| s.shell.work.floating.reading = None,
                )
                .absolute(w - metrics::HIT, 0.),
            )
            .child(content.absolute(0., 38.))
            .child(
                controls::button(
                    "director-cite",
                    "引用这份手记",
                    112.,
                    metrics::HIT,
                    false,
                    !s.shell.work.refs.contains(&id),
                    move |s: &mut Studio, tx| {
                        s.add_reference(id);
                        s.shell.work.floating.reading = None;
                        tx.focus("director-input", false);
                    },
                )
                .absolute(0., h - metrics::HIT),
            )
            .child(
                controls::button(
                    "director-locate",
                    "定位到画布",
                    106.,
                    metrics::HIT,
                    false,
                    true,
                    move |s: &mut Studio, _| {
                        s.go_to_note(id);
                    },
                )
                .absolute(w - 106., h - metrics::HIT),
            ),
    )
}
