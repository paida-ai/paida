//! Project-scoped AI conversation history browsing for the Director floating
//! panel (Jimeng-style compact dropdown directly under the session title).
use super::chat::{DIRECTOR_HISTORY, DIRECTOR_RT, has_thread_history};
use super::*;
use paida_feature_history::HistoryEvent;
use paida_ui::appearance::Elevation;

pub(super) fn has_any_history(s: &Studio) -> bool {
    has_thread_history(s)
}

pub(super) fn header_label(s: &Studio) -> String {
    if s.shell.work.floating.fresh {
        "新会话".into()
    } else if let Some(thread) = s.session.director_current() {
        trim(&thread.title, 14)
    } else {
        "对话历史".into()
    }
}

pub(super) fn title_button_width(s: &Studio, panel_w: f32) -> f32 {
    let max_w = (panel_w - 130.).clamp(88., 220.);
    let text = header_label(s);
    let est = text.chars().fold(0_f32, |acc, ch| {
        acc + if ch.is_ascii() {
            font::CONTROL * 0.62
        } else {
            font::CONTROL * 1.05
        }
    });
    (est + 32.).clamp(76., max_w)
}

pub(super) fn title_button(s: &Studio, panel_w: f32) -> El {
    if !has_any_history(s) {
        return caption("新会话", font::CONTROL, font::MEDIUM, INK)
            .key("director-empty")
            .absolute(space::MD, 15.);
    }
    let label_text = header_label(s);
    let btn_w = title_button_width(s, panel_w);
    let tip = "切换历史对话";
    let btn = controls::action(
        "list-conversations",
        tip,
        btn_w,
        30.,
        |s: &mut Studio, tx| {
            let float = &mut s.shell.work.floating;
            float.history = !float.history;
            if float.history {
                if let Some(rt) = s.shell.work.slots.get_mut(&DIRECTOR_RT) {
                    rt.skills_open = false;
                    rt.prefs_open = false;
                }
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
    .child(
        rune::row()
            .size(btn_w, 30.)
            .px(space::XS)
            .gap(space::XXS)
            .items_center()
            .child(
                caption(label_text, font::CONTROL, font::MEDIUM, INK)
                    .max_w((btn_w - 30.).max(32.))
                    .single_line()
                    .truncate_fade(),
            )
            .child(icon(
                if s.shell.work.floating.history {
                    "up"
                } else {
                    "drop"
                },
                13.,
                LESS,
            )),
    );
    paida_ui::hint::<Studio>(btn, "list-conversations", tip).absolute(space::XS, 9.)
}

pub(super) fn overlay(s: &Studio, w: f32, h: f32) -> Option<El> {
    let float = &s.shell.work.floating;
    let t = float.reveal.read(float.history);
    if (!float.history && t <= 0.) || !has_any_history(s) {
        return None;
    }
    let width = (w - space::XL).min(312.);
    let rt = s.shell.work.slots.get(&DIRECTOR_RT);
    let hist = s.shell.work.slots.get(&DIRECTOR_HISTORY);
    let empty_threads = Vec::new();
    let thread_src = rt.map_or(empty_threads.as_slice(), |r| r.history_cache.as_slice());
    let filtered_threads = match hist {
        Some(hs) => hs.filter_threads(thread_src),
        None => thread_src.iter().collect(),
    };
    let row_count = filtered_threads.len().max(1);
    let row_h = 46.;
    let show_search = rt.is_some();
    let list_y = if show_search { 74. } else { 42. };
    let height = (list_y + row_count as f32 * row_h + space::XS)
        .min(h - 76.)
        .min(368.);
    let list_h = (height - list_y - space::XS).max(40.);

    let mut log = rune::col()
        .size(width - space::MD, list_h)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);

    if filtered_threads.is_empty() {
        log = log.child(center(
            "暂无匹配的对话记录",
            font::CAPTION,
            MUTED,
            width - space::MD,
            row_h,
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
                row_h,
                move |s: &mut Studio, tx| {
                    s.director_dispatch_history(HistoryEvent::OpenThread { id, busy }, tx);
                },
            )
            .shrink_by(0.)
            .radius(radius::ELEMENT)
            .a11y_selected(selected)
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .child(
                txt(trim(&item.title, 18), font::BODY, INK, space::SM, 6.)
                    .max_w(width - 54.)
                    .single_line()
                    .truncate_fade(),
            )
            .child(
                txt(trim(&item.model, 24), font::DETAIL, LESS, space::SM, 25.)
                    .max_w(width - 54.)
                    .single_line()
                    .truncate_fade(),
            );
            log = log.child(if selected {
                row.fill(c(TOOL.active))
                    .child(icon("check", 14., BLUE).absolute(width - 42., 16.))
            } else {
                row
            });
        }
    }

    let mut menu = rect(
        space::SM,
        44. - space::XS * (1. - t),
        width,
        height,
        radius::MENU,
        MENU,
    )
    .key("director-history")
    .role("menu")
    .label("对话历史")
    .border(space::HAIR, c(EDGE_SOFT))
    .elevation(POPOVER_SHADOW)
    .on_wheel_any(|_, _| true)
    .on_magnify(|_: &mut Studio, _, _| true)
    .child(super::super::panel_backing(width, height))
    .child(title("对话历史", font::BODY, space::MD, 12.))
    .child(
        controls::tool(
            "director-history-back",
            "close",
            "关闭对话历史",
            28.,
            28.,
            Style::Plain,
            |s: &mut Studio, tx| s.director_dispatch_history(HistoryEvent::Close, tx),
        )
        .absolute(width - 36., 7.),
    );

    if let Some(rt) = rt {
        let search = rune::text_input(
            &rt.history_search,
            rune::TextStyle::new(font::CAPTION, font::NORMAL),
        )
        .key("director-history-search")
        .label("搜索对话记录")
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
                .absolute(space::XS, 40.),
        );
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
