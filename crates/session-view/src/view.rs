//! Virtualized / windowed timeline renderer built strictly on `paida-ui` tokens.
use crate::{
    TimelineAction, TimelineDelivery, TimelineHost, TimelineMessageVm, TimelineRole, TimelineVm,
    model::{MAX_SEGMENT_CHARS, split_unicode_chunks, truncate_chars, visible_window},
    proposal::render_proposal,
};
use paida_ui::{
    Window,
    controls::{self, Style},
    glyph::icon,
    paint::*,
    tokens::*,
};
use rune::{El, el};

/// Jimeng-calibrated transcript metrics inside the host's 20pt side margins
/// (default panel 400pt -> 360pt message column).
const BODY_FONT: f32 = font::CONTROL;
const USER_PAD_X: f32 = space::MD;
const USER_PAD_Y: f32 = metrics::CHAT_BUBBLE_PAD;
const USER_RADIUS: f32 = radius::TILE;
const TURN_GAP: f32 = space::LG;
const PARAGRAPH_GAP: f32 = space::SM;
const LINE_GROUP_GAP: f32 = 6.;
const COPY_HIT: f32 = metrics::CHAT_COPY_TARGET;
const COPY_ICON_SIZE: f32 = metrics::LABEL_ICON;
const COPY_ICON_OPACITY: f32 = 0.68;
const MAX_PARAGRAPH_NODES: usize = 64;
const MAX_INLINE_LINE_NODES: usize = 16;

pub(crate) fn can_copy_message(msg: &TimelineMessageVm) -> bool {
    msg.role == TimelineRole::Assistant
        && msg.delivery == TimelineDelivery::Complete
        && !msg.text.trim().is_empty()
}

/// Splits text into borrowed paragraph slices separated by blank lines without
/// copying or allocating per-paragraph `String` buffers.
pub(crate) fn split_paragraphs(text: &str) -> Vec<&str> {
    let mut paragraphs = Vec::new();
    let mut para_start: Option<usize> = None;
    let mut para_end = 0usize;
    let mut offset = 0usize;

    for raw_line in text.split('\n') {
        let line_len = raw_line.len();
        let line_no_cr = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line_no_cr.trim().is_empty() {
            if let Some(start) = para_start.take() {
                paragraphs.push(&text[start..para_end]);
                if paragraphs.len() > MAX_PARAGRAPH_NODES {
                    return paragraphs;
                }
            }
        } else {
            if para_start.is_none() {
                para_start = Some(offset);
            }
            para_end = offset + line_no_cr.len();
        }
        offset += line_len + 1;
    }
    if let Some(start) = para_start {
        paragraphs.push(&text[start..para_end]);
    }
    paragraphs
}

/// Renders the timeline snapshot inside a `(w, h)` logical-point container.
pub fn view<H: Window + TimelineHost + 'static>(vm: &TimelineVm, w: f32, h: f32) -> El {
    let safe_w = w.max(120.);
    let safe_h = h.max(60.);
    if vm.messages.is_empty() && !vm.busy && vm.error.is_none() {
        return render_empty::<H>(vm, safe_w, safe_h);
    }

    let mut root = el().size(safe_w, safe_h).key("director-timeline");
    let continue_focus = vm.input_focus_key.clone();
    let show_controls = !vm.stick_bottom || (vm.can_continue && vm.error.is_none());
    let mut top_offset = 0.;
    if show_controls {
        let header_h = 28.;
        let mut header = el().size(safe_w, header_h);
        let mut right_x = safe_w;
        if !vm.stick_bottom {
            right_x -= 48.;
            header = header.child(
                controls::button(
                    "timeline-jump-latest",
                    "最新",
                    48.,
                    24.,
                    false,
                    true,
                    |host: &mut H, tx| {
                        let out = crate::dispatch_action(host, TimelineAction::JumpLatest);
                        if out.redraw {
                            tx.instant();
                        }
                    },
                )
                .absolute(right_x.max(0.), 2.),
            );
            right_x -= space::XXS;
        }
        if vm.can_continue && vm.error.is_none() {
            let target_key = continue_focus.clone();
            let btn_w = 72_f32.min(right_x.max(48.));
            right_x -= btn_w;
            header = header.child(
                controls::button(
                    "director-continue",
                    "继续本轮",
                    btn_w,
                    24.,
                    false,
                    true,
                    move |host: &mut H, tx| {
                        let out = crate::dispatch_action(host, TimelineAction::Continue);
                        if out.focus_input {
                            tx.focus(&target_key, false);
                        }
                        if out.redraw {
                            tx.instant();
                        }
                    },
                )
                .absolute(right_x.max(0.), 2.),
            );
        }
        root = root.child(header.absolute(0., 0.));
        top_offset = header_h + space::XXS;
    }

    let (hidden, shown) = visible_window(&vm.messages, vm.visible_limit);
    if hidden > 0 {
        let btn_h = 26.;
        root = root.child(
            el().size(safe_w, btn_h)
                .center()
                .child(controls::button(
                    "timeline-load-older",
                    &format!("加载更早消息（还有 {hidden} 条）"),
                    safe_w.min(220.),
                    24.,
                    false,
                    true,
                    |host: &mut H, tx| {
                        let out = crate::dispatch_action(host, TimelineAction::LoadOlder);
                        if out.redraw {
                            tx.instant();
                        }
                    },
                ))
                .absolute(0., top_offset),
        );
        top_offset += btn_h + space::XXS;
    }

    let list_h = (safe_h - top_offset).max(24.);
    let mut list = rune::col()
        .key("timeline-messages")
        .role("log")
        .label("导演对话消息")
        .size(safe_w, list_h)
        .gap(TURN_GAP)
        .scroll(rune::ScrollSpec {
            stick_bottom: vm.stick_bottom,
        })
        .clip_rounded(0.);

    let thread_id = vm.thread_id.unwrap_or(0);
    for msg in shown {
        if msg.role != TimelineRole::Tool {
            list = list.child(render_message::<H>(thread_id, msg, safe_w));
        }
    }
    let last_is_empty_streaming = shown
        .iter()
        .rev()
        .find(|m| m.role != TimelineRole::Tool)
        .is_some_and(|m| m.delivery == TimelineDelivery::Streaming && m.text.is_empty());
    if vm.busy && (vm.show_stop_control || !last_is_empty_streaming) {
        list = list.child(render_busy::<H>(thread_id, vm.show_stop_control, safe_w));
    }

    if let Some(err) = &vm.error {
        list = list.child(render_error::<H>(
            err,
            vm.can_continue && !vm.busy,
            vm.show_settings_cta,
            &continue_focus,
            safe_w,
        ));
    }

    root.child(list.absolute(0., top_offset))
}

fn render_empty<H: Window + TimelineHost + 'static>(vm: &TimelineVm, w: f32, h: f32) -> El {
    let mut panel = el().size(w, h).key("director-timeline");
    let count = if h < 136. {
        vm.empty_suggestions.len().min(2)
    } else {
        vm.empty_suggestions.len().min(3)
    };
    let pitch = (h / 5.).clamp(30., 44.);
    let line_height = pitch - 6.;
    let y = ((h - 52. - count as f32 * pitch) * 0.4).max(0.);
    panel = panel.child(
        el().size(w, 34.)
            .center()
            .child(caption(
                format!("一起完成{}", vm.stage_name),
                font::BRAND,
                font::BOLD,
                INK,
            ))
            .absolute(0., y),
    );
    let focus_key = vm.input_focus_key.clone();
    for (i, item) in vm.empty_suggestions.iter().take(count).enumerate() {
        let width = (item.label.chars().count() as f32 * font::BODY + 64.).min(w);
        let target_key = focus_key.clone();
        panel = panel.child(
            controls::action(
                format!("suggestion-{i}"),
                item.label.clone(),
                width,
                line_height,
                move |host: &mut H, tx| {
                    let out = crate::dispatch_action(host, TimelineAction::PickSuggestion(i));
                    if out.focus_input {
                        tx.focus(&target_key, false);
                    }
                    if out.redraw {
                        tx.instant();
                    }
                },
            )
            .radius(line_height * 0.5)
            .fill(c(CARD))
            .border(space::HAIR, c(EDGE_SOFT))
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .child(
                icon(item.icon, font::SECTION, INK)
                    .absolute(space::MD, (line_height - font::SECTION) * 0.5),
            )
            .child(
                txt(
                    item.label.clone(),
                    font::BODY,
                    INK,
                    40.,
                    (line_height - 19.) * 0.5,
                )
                .max_w((width - 48.).max(24.))
                .single_line()
                .truncate_fade(),
            )
            .absolute((w - width) * 0.5, y + 40. + i as f32 * pitch),
        );
    }
    panel
}

fn render_refs<H: Window + TimelineHost + 'static>(
    msg: &TimelineMessageVm,
    max_inner_w: f32,
) -> El {
    let mut refs_row = rune::row()
        .max_w(max_inner_w)
        .gap(space::XXS)
        .clip_rounded(radius::CHIP)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .shrink_by(0.);
    for r in &msg.refs {
        let node_id = r.node_id;
        let text_label = format!("@{}", truncate_chars(&r.title, 10));
        let ref_aria = if !r.alive {
            format!("{}（已删除）", r.title)
        } else if r.kind_label == "音频" {
            format!("定位音频引用 {}（仅文字信息）", r.title)
        } else {
            format!("定位引用 {}", r.title)
        };
        let label_w = text_label.chars().fold(0_f32, |acc, ch| {
            acc + if ch.is_ascii() {
                font::MICRO * 0.62
            } else {
                font::MICRO * 1.05
            }
        });
        let chip_w = (label_w.ceil() + space::MD)
            .clamp(48., 152.)
            .min(max_inner_w);
        let chip_key = format!("msg-ref-{}-{node_id}", msg.id);
        let chip = if r.alive {
            let btn = controls::action(
                chip_key.clone(),
                ref_aria.clone(),
                chip_w,
                22.,
                move |host: &mut H, tx| {
                    let out = crate::dispatch_action(host, TimelineAction::SelectRef(node_id));
                    if out.redraw {
                        tx.instant();
                    }
                },
            )
            .hover(c(ROW.hover))
            .press(c(ROW.pressed));
            paida_ui::hint::<H>(btn, &chip_key, &ref_aria)
        } else {
            el().key(chip_key)
                .size(chip_w, 22.)
                .label(ref_aria)
                .disabled(true)
        };
        refs_row = refs_row.child(
            chip.radius(radius::CHIP)
                .fill(c(SURF))
                .border(space::HAIR, c(EDGE_SOFT))
                .center()
                .shrink_by(0.)
                .child(
                    caption(
                        text_label,
                        font::MICRO,
                        font::NORMAL,
                        if r.alive { LESS } else { DISABLED },
                    )
                    .max_w((chip_w - space::XS).max(16.))
                    .single_line()
                    .truncate_fade(),
                ),
        );
    }
    refs_row
}

fn append_text_chunks(mut parent: El, text: &str, max_inner_w: f32) -> El {
    for chunk in split_unicode_chunks(text, MAX_SEGMENT_CHARS) {
        parent = parent.child(
            label(chunk, BODY_FONT, INK)
                .max_w(max_inner_w)
                .wrap()
                .shrink_by(0.),
        );
    }
    parent
}

fn append_message_text(mut parent: El, text: &str, max_inner_w: f32, is_user: bool) -> El {
    let paragraphs = split_paragraphs(text);
    if paragraphs.is_empty() {
        return parent;
    }
    if paragraphs.len() > MAX_PARAGRAPH_NODES {
        return append_text_chunks(parent, text, max_inner_w);
    }
    if is_user {
        if paragraphs.len() == 1 {
            return append_text_chunks(parent, paragraphs[0], max_inner_w);
        }
        let mut body = rune::col().gap(space::XS).shrink_by(0.);
        for para in paragraphs {
            body = append_text_chunks(body, para, max_inner_w);
        }
        return parent.child(body);
    }

    let render_para = |para: &str| -> El {
        let lines: Vec<&str> = para
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .filter(|line| !line.is_empty())
            .take(MAX_INLINE_LINE_NODES + 1)
            .collect();
        if lines.len() > 1 && lines.len() <= MAX_INLINE_LINE_NODES {
            let mut group = rune::col().w(max_inner_w).gap(LINE_GROUP_GAP).shrink_by(0.);
            for line in lines {
                group = append_text_chunks(group, line, max_inner_w);
            }
            group
        } else {
            let chunks = split_unicode_chunks(para, MAX_SEGMENT_CHARS);
            if chunks.len() == 1 {
                label(chunks[0], BODY_FONT, INK)
                    .max_w(max_inner_w)
                    .wrap()
                    .shrink_by(0.)
            } else {
                let mut group = rune::col().w(max_inner_w).gap(LINE_GROUP_GAP).shrink_by(0.);
                for chunk in chunks {
                    group = group.child(
                        label(chunk, BODY_FONT, INK)
                            .max_w(max_inner_w)
                            .wrap()
                            .shrink_by(0.),
                    );
                }
                group
            }
        }
    };

    if paragraphs.len() == 1 {
        parent = parent.child(render_para(paragraphs[0]));
    } else {
        let mut body = rune::col().w(max_inner_w).gap(PARAGRAPH_GAP).shrink_by(0.);
        for para in paragraphs {
            body = body.child(render_para(para));
        }
        parent = parent.child(body);
    }
    parent
}

fn render_copy_button<H: Window + TimelineHost + 'static>(
    message_id: u64,
    thread_id: u64,
    w: f32,
) -> El {
    let key = format!("timeline-copy-{message_id}");
    let button = controls::scaled_tool::<H>(
        key,
        "copy",
        "复制回复",
        [COPY_HIT, COPY_HIT],
        COPY_ICON_SIZE,
        Style::Plain,
        move |host: &mut H, tx| {
            if let Some(text) = host.completed_reply(thread_id, message_id) {
                tx.copy(text.to_owned());
            }
        },
    )
    .layer_opacity(COPY_ICON_OPACITY)
    .shrink_by(0.);
    rune::row().w(w).shrink_by(0.).child(button)
}

fn render_message<H: Window + TimelineHost + 'static>(
    thread_id: u64,
    msg: &TimelineMessageVm,
    w: f32,
) -> El {
    let is_user = msg.role == TimelineRole::User;
    let pad_x = if is_user { USER_PAD_X } else { 0. };
    let max_bubble_w = if is_user {
        (w * 0.80).clamp(112., (w - space::SM).max(112.)).min(w)
    } else {
        w
    };
    let max_inner_w = (max_bubble_w - pad_x * 2.).max(40.);

    let mut body = if is_user {
        rune::col().gap(space::XS).shrink_by(0.)
    } else {
        rune::col().w(max_inner_w).gap(space::XS).shrink_by(0.)
    };

    // Keep Jimeng's clean borderless assistant stream: show a quiet status badge
    // only when non-complete (Streaming / Stopped / Failed / Interrupted).
    let status = msg.delivery.label();
    if !status.is_empty() {
        let tone = match msg.delivery {
            TimelineDelivery::Streaming => BLUE,
            TimelineDelivery::Stopped => WARNING,
            TimelineDelivery::Failed | TimelineDelivery::Interrupted => DANGER,
            TimelineDelivery::Complete => MUTED,
        };
        body = body.child(caption(status, font::MICRO, font::MEDIUM, tone).shrink_by(0.));
    }

    if !msg.refs.is_empty() {
        body = body.child(render_refs::<H>(msg, max_inner_w));
    }

    if msg.text.is_empty() && msg.delivery == TimelineDelivery::Streaming {
        body = body.child(label("正在思考…", BODY_FONT, MUTED).shrink_by(0.));
    } else {
        body = append_message_text(body, &msg.text, max_inner_w, is_user);
    }

    for proposal in &msg.proposals {
        body = body.child(render_proposal::<H>(
            thread_id,
            msg.id,
            proposal,
            max_inner_w,
        ));
    }

    let msg_key = format!("timeline-msg-{}", msg.id);
    if is_user {
        let bubble = body
            .key(msg_key)
            .role("article")
            .label("我的提问")
            .px(USER_PAD_X)
            .py(USER_PAD_Y)
            .max_w(max_bubble_w)
            .radius(USER_RADIUS)
            .fill(c(PAPER))
            .shrink_by(0.);
        rune::row()
            .w(w)
            .shrink_by(0.)
            .child(el().grow(1.))
            .child(bubble)
    } else if can_copy_message(msg) {
        rune::col()
            .key(msg_key)
            .role("article")
            .label("导演回复")
            .w(w)
            .gap(space::XXS)
            .shrink_by(0.)
            .child(body)
            .child(render_copy_button::<H>(msg.id, thread_id, w))
    } else {
        body.key(msg_key)
            .role("article")
            .label("导演回复")
            .w(w)
            .shrink_by(0.)
    }
}

fn render_busy<H: Window + TimelineHost + 'static>(thread_id: u64, show_stop: bool, w: f32) -> El {
    let mut bar = el()
        .size(w, 32.)
        .radius(radius::ELEMENT)
        .fill(c(ACCENT_SOFT))
        .shrink_by(0.)
        .child(
            el().size(8., 8.)
                .radius(4.)
                .fill(c(BLUE))
                .absolute(space::SM, 12.),
        )
        .child(caption("正在回复…", font::CAPTION, font::MEDIUM, BLUE).absolute(26., 8.));
    if show_stop {
        bar = bar.child(
            stop_pill::<H>(thread_id, "director-stop-inline").absolute((w - 72.).max(0.), 4.),
        );
    }
    bar
}

fn stop_pill<H: Window + TimelineHost + 'static>(thread_id: u64, key: &'static str) -> El {
    let tip = "停止当前回复";
    let btn = controls::action(key, tip, 68., 24., move |host: &mut H, tx| {
        let out = crate::dispatch_action(host, TimelineAction::Stop(thread_id));
        if out.redraw {
            tx.instant();
        }
    })
    .radius(radius::ELEMENT)
    .fill(c(DANGER_BG))
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .child(
        el().size(8., 8.)
            .radius(2.)
            .fill(c(DANGER))
            .absolute(space::XS, 8.),
    )
    .child(caption("停止", font::CAPTION, font::MEDIUM, DANGER).absolute(22., 4.));
    paida_ui::hint::<H>(btn, key, tip)
}

fn render_error<H: Window + TimelineHost + 'static>(
    err: &str,
    can_continue: bool,
    show_settings: bool,
    focus_key: &str,
    w: f32,
) -> El {
    let inner_w = (w - space::SM * 2.).max(80.);
    let mut box_el = rune::col()
        .key("director-error")
        .role("status")
        .w(w)
        .padding(space::SM)
        .gap(space::XS)
        .radius(radius::ELEMENT)
        .fill(c(DANGER_BG))
        .shrink_by(0.)
        .child(
            label(truncate_chars(err, 220), font::CAPTION, DANGER)
                .max_w(inner_w)
                .wrap(),
        )
        .child(
            label("不会自动重试，请确认后手动继续。", font::DETAIL, LESS)
                .max_w(inner_w)
                .wrap(),
        );
    if can_continue || show_settings {
        let continue_w = if show_settings {
            ((inner_w - space::XS) * 0.45).clamp(56., 84.)
        } else {
            inner_w.min(84.)
        };
        let settings_w = if can_continue {
            (inner_w - space::XS - continue_w).clamp(64., 100.)
        } else {
            inner_w.min(100.)
        };
        let mut row = rune::row().w(inner_w).gap(space::XS).shrink_by(0.);
        if can_continue {
            let target_key = focus_key.to_owned();
            row = row.child(controls::button(
                "director-continue",
                "继续本轮",
                continue_w,
                26.,
                false,
                true,
                move |host: &mut H, tx| {
                    let out = crate::dispatch_action(host, TimelineAction::Continue);
                    if out.focus_input {
                        tx.focus(&target_key, false);
                    }
                    if out.redraw {
                        tx.instant();
                    }
                },
            ));
        }
        if show_settings {
            row = row.child(controls::button(
                "director-error-settings",
                "检查服务设置",
                settings_w,
                26.,
                false,
                true,
                |host: &mut H, tx| {
                    let out = crate::dispatch_action(host, TimelineAction::OpenSettings);
                    if out.redraw {
                        tx.instant();
                    }
                },
            ));
        }
        box_el = box_el.child(row);
    }
    box_el
}
