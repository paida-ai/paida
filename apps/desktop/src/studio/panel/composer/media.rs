//! A single control row for both image and video prompts. Reserve the actual
//! fixed controls before measuring either title so no toggle can hit Send.
use super::*;
use tone::{font, metrics, space};

#[derive(Clone, Copy)]
struct RowLayout {
    inset: f32,
    gap: f32,
    logo: bool,
    mention: bool,
    mode_compact: bool,
    model: f32,
    parameters: f32,
}

fn layout(width: f32, video: bool, allow_mention: bool, duration: bool, sound: bool) -> RowLayout {
    let compact = width < 440.;
    let inset = if compact { space::XS } else { space::MD };
    let gap = if compact { space::XXS } else { space::XS };
    let pill_chrome = space::MD + space::XXS + font::MICRO;
    let mut room = width - 2. * inset - metrics::HIT - gap;
    // Reserve the full mode name. In the tightest layout omit its caret,
    // keeping the separate audio, duration and Send controls available.
    let mode_compact = width < 360. && duration && sound;
    if video {
        room -= if mode_compact {
            font::MICRO * 4. + space::MD + gap
        } else {
            font::CAPTION * 4. + space::XXS + pill_chrome + gap
        };
    }
    if duration {
        // The value takes at most 36pt plus caret, gap and horizontal padding.
        room -= 67. + gap;
    }
    if sound {
        room -= metrics::HIT + gap;
    }
    let mention = allow_mention && room >= 328.;
    if mention {
        room -= metrics::HIT + gap;
    }
    let logo = room >= 215.;
    let extras = 2. * pill_chrome + gap;
    let logo_w = if logo {
        metrics::LABEL_ICON + space::XXS
    } else {
        0.
    };
    let available = (room - extras - logo_w).max(24.);
    let parameters = (available * 0.44).min(144.);
    RowLayout {
        inset,
        gap,
        logo,
        mention,
        mode_compact,
        parameters,
        model: (available - parameters).max(16.).min(184.),
    }
}

fn chevron(up: bool) -> El {
    glyph(if up { "up" } else { "drop" }, font::MICRO, tone::LESS).shrink_by(0.)
}

fn parameter_label(
    ratio: &str,
    resolution: Option<&str>,
    count: String,
    width: f32,
) -> (String, String) {
    let full = match resolution {
        Some(r) => format!("{ratio} · {r} · {count}"),
        None => format!("{ratio} · {count}"),
    };
    // Narrow prompts get the most useful complete value, with the full
    // summary available in the tooltip and the parameter dialog.
    let compact = if paida_ui::tabs::measure(&full) <= width {
        full.clone()
    } else {
        let short = resolution.unwrap_or(ratio);
        let pair = format!("{short} · {count}");
        if paida_ui::tabs::measure(&pair) <= width {
            pair
        } else {
            short.to_owned()
        }
    };
    (compact, full)
}

pub(super) fn bottom_bar(s: &Studio, n: &Node, pw: f32, ph: f32, panel: El) -> El {
    let id = n.id;
    let resolved = resolve_media(s, n);
    let video = n.kind == Kind::Video;
    let pending_n = s.session.jobs.generating_all(id).len();
    let pending = if video { pending_n >= 4 } else { pending_n > 0 };
    let model_name = resolved
        .model
        .as_ref()
        .map(|m| m.display_name().to_owned())
        .filter(|v| !v.is_empty())
        .or_else(|| resolved.profile.map(|p| p.name.clone()))
        .unwrap_or_else(|| "选择模型".to_owned());
    let legal = resolved
        .constraints
        .as_ref()
        .map(MediaConstraints::legal_durations)
        .unwrap_or_default();
    let seconds = resolved.tuple.seconds.or_else(|| legal.first().copied());
    let show_duration = !resolved.typed() && video && seconds.is_some();
    let sound = video && resolved.audio_toggle();
    let vmode = s
        .draft
        .prefs_for(id)
        .map(|p| p.video_mode)
        .unwrap_or_default();
    let allow_mention = !video || vmode != render::VideoMode::FirstLastFrame;
    let sizes = layout(pw, video, allow_mention, show_duration, sound);
    let bar_y = ph - if ph >= 180. { 48. } else { 43. };
    let active = |kind| s.draft.popover == Some(kind);
    let mut model = row().items_center().gap(space::XXS);
    if sizes.logo {
        model = model.child(
            provider_mark(
                resolved.profile,
                resolved.model.as_ref().map(|m| m.id.as_str()),
                "star",
                metrics::LABEL_ICON,
                tone::BLUE,
            )
            .shrink_by(0.),
        );
    }
    let model_tip = format!("切换生成模型 · {model_name}");
    model = model
        .child(
            caption(model_name, font::CAPTION, font::MEDIUM, tone::INK)
                .max_w(sizes.model)
                .single_line()
                .truncate_fade(),
        )
        .child(chevron(active(NodePopover::Model)));
    let mut controls = row()
        .items_center()
        .gap(sizes.gap)
        .absolute(sizes.inset, bar_y)
        .child(bar_pill(
            "pick-provider",
            &model_tip,
            active(NodePopover::Model),
            pending,
            model,
            |s, tx| {
                s.draft.toggle_popover(NodePopover::Model);
                tx.instant();
            },
        ));

    let (brief, full) = if let Some(f) = &resolved.spec {
        let title = shot_ui::compact(&resolved.values, f);
        (title.clone(), title)
    } else if resolved.typed() {
        (
            "检查素材".into(),
            "当前模型不支持这组素材，请调整参考或更换模型".into(),
        )
    } else {
        parameter_label(
            resolved.tuple.aspect_ratio.as_deref().unwrap_or("智能"),
            resolved.tuple.resolution.as_deref(),
            format!("{}{}", resolved.count, if video { "个" } else { "张" }),
            sizes.parameters,
        )
    };
    controls = controls.child(bar_pill(
        "node-params-trigger",
        &format!("本次生成参数 · {full}"),
        active(NodePopover::Params),
        pending,
        row()
            .items_center()
            .gap(space::XXS)
            .child(
                caption(brief, font::CAPTION, font::NORMAL, tone::SECONDARY)
                    .max_w(sizes.parameters)
                    .single_line()
                    .truncate_fade(),
            )
            .child(chevron(active(NodePopover::Params))),
        |s, tx| {
            s.draft.toggle_popover(NodePopover::Params);
            tx.instant();
        },
    ));
    if video {
        let mode_text = vmode.label();
        let mode = if sizes.mode_compact {
            caption(mode_text, font::MICRO, font::NORMAL, tone::SECONDARY).single_line()
        } else {
            row()
                .items_center()
                .gap(space::XXS)
                .child(
                    caption(mode_text, font::CAPTION, font::NORMAL, tone::SECONDARY).single_line(),
                )
                .child(chevron(active(NodePopover::VideoMode)))
        };
        controls = controls.child(bar_pill(
            "node-video-mode-trigger",
            &format!("切换视频生成模式 · {mode_text}（首尾帧 / 全能参考）"),
            active(NodePopover::VideoMode),
            pending,
            mode,
            |s, tx| {
                s.draft.toggle_popover(NodePopover::VideoMode);
                tx.instant();
            },
        ));
    }
    if let Some(sec) = seconds.filter(|_| show_duration) {
        controls = controls.child(bar_pill(
            "node-duration-trigger",
            &format!("视频时长 · {sec} 秒"),
            active(NodePopover::Duration),
            pending || legal.len() < 2,
            row()
                .items_center()
                .gap(space::XXS)
                .child(
                    caption(
                        format!("{sec}s"),
                        font::CAPTION,
                        font::NORMAL,
                        tone::SECONDARY,
                    )
                    .max_w(36.)
                    .single_line(),
                )
                .child(chevron(active(NodePopover::Duration))),
            |s, tx| {
                s.draft.toggle_popover(NodePopover::Duration);
                tx.focus("node-duration-slider", false);
                tx.instant();
            },
        ));
    }
    if sound {
        let on = resolved.tuple.generate_audio.unwrap_or(false);
        controls = controls.child(
            kit::scaled_tool(
                "node-audio-toggle",
                if on { "volume" } else { "mute" },
                if on {
                    "关闭视频声音"
                } else {
                    "生成视频声音"
                },
                [metrics::HIT; 2],
                metrics::TOOL_ICON,
                if pending {
                    Style::Disabled
                } else if on {
                    Style::Selected
                } else {
                    Style::Plain
                },
                move |s: &mut Studio, tx| {
                    s.pin_node_model(id);
                    s.draft.prefs_mut(id).generate_audio = Some(!on);
                    tx.instant();
                },
            )
            .a11y_selected(on),
        );
    }
    if sizes.mention {
        controls = controls.child(kit::scaled_tool(
            "node-ref-mention",
            "at",
            "引用画布素材",
            [metrics::HIT; 2],
            metrics::TOOL_ICON,
            if active(NodePopover::RefPicker) {
                Style::Selected
            } else {
                Style::Plain
            },
            |s: &mut Studio, tx| {
                s.draft.toggle_popover(NodePopover::RefPicker);
                tx.instant();
            },
        ));
    }

    let has_local_prompt = !prompt_text(s, n).trim().is_empty();
    let has_linked_text = !s.session.linked_texts(id).is_empty();
    // Image-only input can still be described by an upstream text node.
    let can_start = has_local_prompt
        || has_linked_text
        || n.image.is_some()
        || !s.session.linked_images(id).is_empty();
    let disabled_submit = |tip: &str| {
        kit::scaled_tool(
            "generate",
            "send",
            tip,
            [metrics::HIT; 2],
            font::SECTION,
            Style::Disabled,
            |_: &mut Studio, _| {},
        )
        .fill(c(tone::SLOT))
        .radius(tone::radius::TILE)
    };
    let submit = if s.checking_media(id) {
        disabled_submit("正在检查参考素材")
    } else if video && pending {
        disabled_submit("已有 4 个视频任务进行中，请等待完成后再生成")
    } else if !video && pending {
        submit_circle(
            true,
            "停止生成".to_owned(),
            move |s: &mut Studio, tx| {
                s.canvas_generation_action(id, true);
                tx.instant();
            },
        )
    } else if !can_start {
        let tip = if video && pending_n > 0 {
            format!("请先输入提示词或连接有效文本节点（进行中 {pending_n}/4）")
        } else {
            "请输入提示词或添加文字、图片参考".to_owned()
        };
        disabled_submit(&tip)
    } else {
        let tip = if let Some(note) = s.director_reuse_issue(id) {
            note.to_owned()
        } else if video
            && vmode == render::VideoMode::FirstLastFrame
            && super::keyframes::has_missing_first_frame(s, id)
        {
            "首尾帧模式请先选择首帧图片".to_owned()
        } else if !has_local_prompt && !has_linked_text {
            "请补充生成提示词".to_owned()
        } else if !video {
            if has_linked_text && !has_local_prompt {
                "使用已连接文字生成图片".to_owned()
            } else if has_linked_text {
                "生成图片（含已连接文字）".to_owned()
            } else {
                "生成图片".to_owned()
            }
        } else if pending_n > 0 {
            format!("再生成一版（进行中 {pending_n}/4）")
        } else if has_linked_text && !has_local_prompt {
            "使用已连接文字生成视频".to_owned()
        } else if has_linked_text {
            "生成视频（含已连接文字）".to_owned()
        } else {
            "生成视频".to_owned()
        };
        submit_circle(false, tip, move |s: &mut Studio, tx| {
            s.open_generation(id);
            tx.instant();
        })
    };
    panel
        .child(controls)
        .child(submit.absolute(pw - sizes.inset - metrics::HIT, bar_y))
}
