//! Virtualized / windowed timeline renderer built strictly on `paida-ui` tokens.
use crate::{
    TimelineAction, TimelineDelivery, TimelineHost, TimelineMessageVm, TimelineRole, TimelineVm,
    model::{MAX_SEGMENT_CHARS, split_unicode_chunks, truncate_chars, visible_window},
    proposal::render_proposal,
};
use paida_ui::{Window, controls, glyph::icon, paint::*, tokens::*};
use rune::{El, el};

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
                .absolute(right_x, 2.),
            );
            right_x -= space::XXS;
        }
        if vm.can_continue && vm.error.is_none() {
            let target_key = continue_focus.clone();
            right_x -= 72.;
            header = header.child(
                controls::button(
                    "director-continue",
                    "继续本轮",
                    72.,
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
                .absolute(right_x, 2.),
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
        .gap(space::SM)
        .scroll(rune::ScrollSpec {
            stick_bottom: vm.stick_bottom,
        })
        .clip_rounded(radius::CONTROL);

    let thread_id = vm.thread_id.unwrap_or(0);
    for msg in shown {
        if msg.role == TimelineRole::Tool {
            continue;
        }
        list = list.child(render_message::<H>(thread_id, msg, safe_w));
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

fn estimate_line_width(text: &str, font_size: f32) -> f32 {
    text.lines()
        .map(|line| {
            line.chars()
                .map(|ch| {
                    if ch.is_ascii() {
                        font_size * 0.62
                    } else {
                        font_size * 1.05
                    }
                })
                .sum::<f32>()
        })
        .fold(0_f32, f32::max)
}

fn render_message<H: Window + TimelineHost + 'static>(
    thread_id: u64,
    msg: &TimelineMessageVm,
    w: f32,
) -> El {
    let is_user = msg.role == TimelineRole::User;
    let pad = if is_user { space::SM } else { space::XXS };
    let max_bubble_w = if is_user { (w * 0.82).max(96.) } else { w };
    let bubble_w = if is_user {
        let est = estimate_line_width(&msg.text, font::BODY) + pad * 2. + 6.;
        let refs_min = if msg.refs.is_empty() { 0. } else { 148. };
        est.max(refs_min).clamp(52., max_bubble_w)
    } else {
        w
    };
    let inner_w = (bubble_w - pad * 2.).max(32.);

    let mut card = rune::col()
        .w(inner_w)
        .gap(space::XS)
        .shrink_by(0.)
        .child(el().size(inner_w, if is_user { 6. } else { 4. }).shrink_by(0.));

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
        card = card.child(caption(status, font::DETAIL, font::MEDIUM, tone).shrink_by(0.));
    }

    if !msg.refs.is_empty() {
        let mut refs_row = rune::row()
            .w(inner_w)
            .gap(space::XXS)
            .clip_rounded(radius::CHIP)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            });
        for r in &msg.refs {
            let node_id = r.node_id;
            let text_label = format!("@{}", truncate_chars(&r.title, 10));
            let ref_aria = if r.kind_label == "音频" {
                format!("定位音频引用 {}（仅文字信息）", r.title)
            } else {
                format!("定位引用 {}", r.title)
            };
            let chip_w = (text_label.chars().count() as f32 * font::DETAIL + 20.).clamp(48., 136.);
            let chip = if r.alive {
                controls::action(
                    format!("msg-ref-{}-{node_id}", msg.id),
                    ref_aria,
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
                .press(c(ROW.pressed))
            } else {
                el().size(chip_w, 22.)
                    .label(format!("{}（已删除）", r.title))
                    .disabled(true)
            };
            refs_row = refs_row.child(
                chip.radius(radius::CHIP)
                    .fill(c(SURF))
                    .center()
                    .shrink_by(0.)
                    .child(
                        caption(
                            text_label,
                            font::DETAIL,
                            font::NORMAL,
                            if r.alive { LESS } else { DISABLED },
                        )
                        .max_w(chip_w - 8.)
                        .single_line()
                        .truncate_fade(),
                    ),
            );
        }
        card = card.child(refs_row);
    }

    if msg.text.is_empty() && msg.delivery == TimelineDelivery::Streaming {
        card = card.child(label("正在思考…", font::BODY, MUTED).shrink_by(0.));
    } else {
        for chunk in split_unicode_chunks(&msg.text, MAX_SEGMENT_CHARS) {
            card = card.child(
                label(chunk.to_owned(), font::BODY, INK)
                    .max_w(inner_w)
                    .wrap()
                    .shrink_by(0.),
            );
        }
    }

    for proposal in &msg.proposals {
        card = card.child(render_proposal::<H>(thread_id, msg.id, proposal, inner_w));
    }

    card = card.child(el().size(inner_w, if is_user { 6. } else { 4. }).shrink_by(0.));
    let bubble = rune::row()
        .key(format!("timeline-msg-{}", msg.id))
        .role("article")
        .label(if is_user {
            "我的提问"
        } else {
            "导演回复"
        })
        .w(bubble_w)
        .radius(radius::MENU)
        .shrink_by(0.)
        .child(el().size(pad, 1.).shrink_by(0.))
        .child(card)
        .child(el().size(pad, 1.).shrink_by(0.));

    if is_user {
        let spacer = (w - bubble_w).max(0.);
        rune::row()
            .w(w)
            .shrink_by(0.)
            .child(el().size(spacer, 1.).shrink_by(0.))
            .child(bubble.fill(c(CARD)).border(space::HAIR, c(EDGE_SOFT)))
    } else {
        bubble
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
            stop_pill::<H>(thread_id, "director-stop-inline").absolute((w - 76.).max(80.), 4.),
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
        let mut row = rune::row().w(inner_w).gap(space::XS).shrink_by(0.);
        if can_continue {
            let target_key = focus_key.to_owned();
            row = row.child(controls::button(
                "director-continue",
                "继续本轮",
                84.,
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
                100.,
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
