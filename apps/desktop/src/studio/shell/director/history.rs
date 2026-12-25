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
        let title = thread.title.trim();
        if title.is_empty() {
            "未命名对话".into()
        } else {
            title.to_owned()
        }
    } else {
        "对话历史".into()
    }
}

pub(super) fn title_button_width(s: &Studio, panel_w: f32) -> f32 {
    // Keep a draggable strip between long titles and the four actions.
    let max_w = (panel_w - metrics::DIRECTOR_ACTIONS - space::SM - space::XXL).clamp(76., 238.);
    let text = header_label(s);
    let est = text.chars().fold(0_f32, |acc, ch| {
        acc + if ch.is_ascii() {
            font::CONTROL * 0.62
        } else {
            font::CONTROL * 1.05
        }
    });
    (est + 36.).clamp(72., max_w)
}

fn reset_history_search(s: &mut Studio) {
    if let Some(rt) = s.shell.work.slots.get_mut(&DIRECTOR_RT) {
        rt.history_search = rune::TextEdit::new("");
        rt.last_history_query.clear();
    }
    if let Some(hs) = s.shell.work.slots.get_mut(&DIRECTOR_HISTORY) {
        hs.reset_filter();
    }
}

pub(super) fn title_button(s: &Studio, panel_w: f32) -> El {
    if !has_any_history(s) {
        return el()
            .key("director-empty")
            .h(30.)
            .px(space::XXS)
            .center()
            .child(caption("新会话", font::CONTROL, font::MEDIUM, INK))
            .absolute(space::SM, (metrics::DIRECTOR_HEADER - 30.) / 2.);
    }
    let open = s.shell.work.floating.history;
    let label_text = header_label(s);
    let btn_w = title_button_width(s, panel_w);
    let tip = format!("切换历史对话 · {}", label_text);
    let btn = controls::action(
        "list-conversations",
        &tip,
        btn_w,
        30.,
        |s: &mut Studio, tx| {
            let next = !s.shell.work.floating.history;
            s.shell.work.floating.history = next;
            reset_history_search(s);
            if next {
                if let Some(rt) = s.shell.work.slots.get_mut(&DIRECTOR_RT) {
                    rt.skills_open = false;
                    rt.prefs_open = false;
                    rt.history_dirty = true;
                } else {
                    s.shell
                        .work
                        .slots
                        .get_or_default(&DIRECTOR_RT)
                        .history_dirty = true;
                }
                if let Some(m) = s.shell.work.slots.get_mut(&super::chat::DIRECTOR_MENTIONS) {
                    m.close();
                }
                if let Some(c) = s.shell.work.slots.get_mut(&super::chat::DIRECTOR_COMPOSER) {
                    c.suspend_overlays();
                }
                super::chat::sync_director_state(s);
            }
            tx.blur();
            tx.instant();
        },
    )
    .radius(radius::ELEMENT)
    .fill(if open {
        c(SELECTED)
    } else {
        rune::Color::TRANSPARENT
    })
    .hover(c(if open { HOVER } else { ROW.hover }))
    .press(c(ROW.pressed))
    .a11y_selected(open)
    .child(
        rune::row()
            .size(btn_w, 30.)
            .px(space::XS)
            .gap(space::XXS)
            .items_center()
            .child(
                caption(label_text, font::CONTROL, font::MEDIUM, INK)
                    .max_w((btn_w - 36.).max(32.))
                    .single_line()
                    .truncate_fade(),
            )
            .child(el().grow(1.))
            .child(
                paida_ui::glyph::scaled(if open { "up" } else { "drop" }, font::BODY, LESS)
                    .shrink_by(0.),
            ),
    );
    paida_ui::hint::<Studio>(btn, "list-conversations", &tip)
        .absolute(space::XS, (metrics::DIRECTOR_HEADER - 30.) / 2.)
}

pub(super) fn overlay(s: &Studio, w: f32, h: f32) -> Option<El> {
    let float = &s.shell.work.floating;
    let t = float.reveal.read(float.history);
    if (!float.history && t <= 0.) || !has_any_history(s) {
        return None;
    }
    let width = (w - space::MD).clamp(200., 268.);
    let pad = 5.;
    let list_w = width - pad * 2.;
    let rt = s.shell.work.slots.get(&DIRECTOR_RT);
    let hist = s.shell.work.slots.get(&DIRECTOR_HISTORY);
    let empty_threads = Vec::new();
    let thread_src = rt.map_or(empty_threads.as_slice(), |r| r.history_cache.as_slice());
    let filtered_threads = match hist {
        Some(hs) => hs.filter_threads(thread_src),
        None => {
            let mut items: Vec<_> = thread_src.iter().collect();
            items.sort_by(|a, b| {
                b.updated_ms
                    .cmp(&a.updated_ms)
                    .then_with(|| b.id.cmp(&a.id))
            });
            items
        }
    };
    let query = rt.map_or("", |r| r.history_search.text.as_str());
    let show_search = rt.is_some() && (thread_src.len() > 1 || !query.is_empty());
    let row_count = filtered_threads.len().max(1);
    let row_h = metrics::ROW;
    let row_gap = 2.;
    let list_y = if show_search {
        metrics::HIT + 2. * pad
    } else {
        pad
    };
    let natural_list_h = row_count as f32 * row_h + row_count.saturating_sub(1) as f32 * row_gap;
    let max_h = (h - 68.)
        .min(320.)
        .max(list_y + row_h + pad)
        .min((h - 52.).max(44.));
    let height = (list_y + natural_list_h + pad).min(max_h);
    let list_h = (height - list_y - pad).max(row_h.min(height - pad * 2.));

    let mut log = rune::col()
        .key("director-history-list")
        .size(list_w, list_h)
        .gap(row_gap)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);

    if filtered_threads.is_empty() {
        log = log.child(center(
            "暂无匹配的对话记录",
            font::CAPTION,
            MUTED,
            list_w,
            row_h,
        ));
    } else {
        let active_tid = s.session.director_current().map(|t| t.id);
        let busy = s.session.director_busy();
        for item in filtered_threads {
            let id = item.id;
            let title_text = if item.title.trim().is_empty() {
                "未命名对话"
            } else {
                item.title.as_str()
            };
            let selected = !float.fresh && active_tid == Some(id);
            let disabled = busy && !selected;
            let tip = if disabled {
                format!("回复中，请先停止后再切换：{title_text}")
            } else if item.model.trim().is_empty() {
                title_text.to_owned()
            } else {
                format!("{title_text} · {}", item.model)
            };
            let key = format!("director-thread-{id}");
            let base = if disabled {
                el().key(key.clone())
                    .role("menuitem")
                    .disabled(true)
                    .label(tip.clone())
                    .size(list_w, row_h)
            } else if selected && busy {
                controls::action(
                    key.clone(),
                    tip.clone(),
                    list_w,
                    row_h,
                    |s: &mut Studio, tx| {
                        s.director_dispatch_history(HistoryEvent::Close, tx);
                    },
                )
                .role("menuitem")
                .fill(c(SELECTED))
                .hover(c(HOVER))
                .press(c(ROW.pressed))
                .a11y_selected(true)
            } else {
                let row = controls::action(
                    key.clone(),
                    tip.clone(),
                    list_w,
                    row_h,
                    move |s: &mut Studio, tx| {
                        let busy = s.session.director_busy();
                        s.director_dispatch_history(HistoryEvent::OpenThread { id, busy }, tx);
                    },
                )
                .role("menuitem")
                .a11y_selected(selected);
                if selected {
                    row.fill(c(SELECTED)).hover(c(HOVER)).press(c(ROW.pressed))
                } else {
                    row.hover(c(ROW.hover)).press(c(ROW.pressed))
                }
            };
            let title_max_w = (list_w - if selected { 50. } else { 24. }).max(40.);
            let mut inner = rune::row()
                .size(list_w, row_h)
                .px(space::XS)
                .gap(space::XS)
                .items_center()
                .child(
                    caption(
                        trim(title_text, 48),
                        font::BODY,
                        if selected { font::MEDIUM } else { font::NORMAL },
                        if disabled { LABEL.disabled } else { INK },
                    )
                    .max_w(title_max_w)
                    .single_line()
                    .truncate_fade(),
                )
                .child(el().grow(1.));
            if selected {
                inner = inner.child(
                    paida_ui::glyph::scaled("check", metrics::LABEL_ICON, INK).shrink_by(0.),
                );
            }
            let row = base.shrink_by(0.).radius(radius::ELEMENT).child(inner);
            log = log.child(paida_ui::hint::<Studio>(row, &key, &tip));
        }
    }

    let mut menu = rect(
        space::XS,
        metrics::DIRECTOR_HEADER - space::XS - space::XS * (1. - t),
        width,
        height,
        radius::MENU,
        MENU,
    )
    .key("director-history")
    .role("menu")
    .label("会话列表")
    .border(space::HAIR, c(EDGE_SOFT))
    .elevation(POPOVER_SHADOW)
    .on_wheel_any(|_, _| true)
    .on_magnify(|_: &mut Studio, _, _| true)
    .child(super::super::panel_backing(width, height));

    if show_search && let Some(rt) = rt {
        let search = rune::text_input(
            &rt.history_search,
            rune::TextStyle::new(font::CAPTION, font::NORMAL),
        )
        .key("director-history-search")
        .label("搜索对话记录")
        .placeholder("搜索对话或模型…", c(PLACEHOLDER))
        .color(c(INK))
        .caret(c(BLUE), c(SELECTION))
        .size((list_w - 66.).max(80.), 20.)
        .on_edit(|s: &mut Studio| {
            &mut s
                .shell
                .work
                .slots
                .get_or_default(&DIRECTOR_RT)
                .history_search
        });
        menu = menu.child(
            rune::row()
                .size(list_w, metrics::HIT)
                .px(space::XS)
                .gap(6.)
                .items_center()
                .radius(radius::ELEMENT)
                .fill(c(INPUT))
                .border(
                    space::HAIR,
                    c(if rt.history_search.focused {
                        FIELD.focus
                    } else {
                        EDGE_SOFT
                    }),
                )
                .child(paida_ui::glyph::scaled("search", metrics::LABEL_ICON, MUTED).shrink_by(0.))
                .child(search)
                .child(controls::tool(
                    "director-history-back",
                    "close",
                    "关闭会话列表",
                    24.,
                    24.,
                    Style::Plain,
                    |s: &mut Studio, tx| {
                        s.director_dispatch_history(HistoryEvent::Close, tx);
                        tx.focus("list-conversations", false);
                    },
                ))
                .absolute(pad, pad),
        );
    }

    let menu = menu.child(log.absolute(pad, list_y)).layer_opacity(t);
    let layer = box_at(0., 0., w, h)
        .child(
            super::super::scrim(w, h).on_press(|s: &mut Studio, tx: &mut Tx| {
                s.director_dispatch_history(HistoryEvent::Close, tx);
            }),
        )
        .child(menu);
    Some(if float.history { layer } else { layer.inert() })
}
