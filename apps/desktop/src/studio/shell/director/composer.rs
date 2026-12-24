//! Composer view for the Director floating panel (Notes and Chat modes).
use super::chat;
use super::*;
use hub::{Dialog, Source};
use paida_feature_composer_input::{ComposerEvent, ComposerMode, SendAction};
use paida_feature_mentions::MentionsEvent;

pub(super) fn composer(s: &Studio, w: f32, h: f32) -> El {
    let work = &s.shell.work;
    let chat_mode = chat::active_mode(s) == ComposerMode::Chat;
    let mut field = el().size(w, h).radius(radius::TILE).fill(c(INPUT)).border(
        space::HAIR,
        c(if work.message.focused {
            FIELD.focus
        } else {
            EDGE
        }),
    );
    let mut top = 14.;
    if !work.refs.is_empty() {
        let images_on = work
            .slots
            .get(&chat::DIRECTOR_COMPOSER)
            .is_some_and(|c| c.include_images());
        let (strip, strip_y) = reference_strip(s, w, chat_mode, images_on);
        field = field.child(strip.absolute(16., strip_y));
        top = 41.;
    }
    let bottom_reserve = if chat_mode { 71. } else { 49. };
    let input_h = (h - top - bottom_reserve).max(32.);
    let input = controls::edit(
        "director-input",
        &work.message,
        |s: &mut Studio| &mut s.shell.work.message,
        if chat_mode {
            "输入导演要求，或键入 @ 引用画布节点"
        } else {
            "输入想法、剧本或引用素材，记录拍摄要求"
        },
        w - 36.,
        input_h,
        font::CONTROL,
    )
    .wrap()
    .on_key_preview(|s: &mut Studio, k, tx| {
        if s.shell.work.message.is_composing()
            || s.director_mentions_open()
            || s.shell.work.floating.history
            || s.shell
                .work
                .slots
                .get(&chat::DIRECTOR_COMPOSER)
                .is_some_and(|c| c.confirm_open() || c.picker_open())
        {
            return false;
        }
        if (k.mods.ctrl || k.mods.cmd) && k.key == Key::Enter {
            if s.director_chat_active() {
                s.submit_director_chat(tx);
            } else {
                s.save_director();
            }
            tx.instant();
            return true;
        }
        false
    });
    field = field.child(text_viewport("director-text", input, w - 36., input_h).absolute(16., top));

    if chat_mode {
        let state = work.slots.get(&chat::DIRECTOR_COMPOSER);
        let model = state.and_then(|c| c.active_model());
        let supports_vision = model.is_some_and(|m| m.supports_vision);
        let supports_tools = model.is_some_and(|m| m.supports_tools);
        let images_on = state.is_some_and(|c| c.include_images());
        let tools_on = state.is_some_and(|c| c.tools_enabled());
        let scope = chat::ref_scope(s);
        let scope_label = if scope.total == 0 {
            "未引用节点".to_owned()
        } else if scope.deleted_count > 0 {
            "含失效引用".to_owned()
        } else if images_on && scope.visual_asset_count > 0 {
            format!("引用 {} 项 · 含图片", scope.total)
        } else if scope.audio_count == 1 && scope.total == 1 {
            "音频 · 仅文字信息".to_owned()
        } else if scope.audio_count > 0 {
            format!("引用 {} 项 · 含音频文字", scope.total)
        } else {
            format!("引用 {} 项 · 仅文字", scope.total)
        };
        let scope_tip = scope.describe(images_on);
        let row_y = h - 67.;
        field = field
            .child(
                paida_ui::hint::<Studio>(
                    caption(scope_label, font::DETAIL, font::NORMAL, LESS)
                        .key("director-scope-summary")
                        .max_w((w - 156.).max(64.))
                        .single_line()
                        .truncate_fade(),
                    "director-scope-summary",
                    &scope_tip,
                )
                .absolute(14., row_y + 4.),
            )
            .child(
                toggle_pill(
                    "director-scope-images",
                    "附带图片",
                    if supports_vision {
                        "发送时附带引用节点的图片或视频封面"
                    } else {
                        "当前模型不支持读取图片"
                    },
                    images_on,
                    supports_vision,
                    |s: &mut Studio, tx| {
                        s.director_dispatch_composer(ComposerEvent::ToggleImages, tx);
                    },
                )
                .absolute(w - 134., row_y),
            )
            .child(
                toggle_pill(
                    "director-scope-tools",
                    "修改建议",
                    if supports_tools {
                        "允许助手提出新建节点或改写提示词的建议，需确认后才会应用"
                    } else {
                        "当前模型不支持修改建议"
                    },
                    tools_on,
                    supports_tools,
                    |s: &mut Studio, tx| {
                        s.director_dispatch_composer(ComposerEvent::ToggleTools, tx);
                    },
                )
                .absolute(w - 68., row_y),
            );
    }

    let select_tip = if s.session.selected.is_empty() {
        "请先在画布中选中节点"
    } else {
        "引用画布中选中的节点"
    };
    for (i, (key, glyph, title)) in [
        ("agent-attach", "add", "导入并引用本地素材"),
        ("agent-options", "select", select_tip),
        ("agent-skill", "prompt", "插入创作技能模板"),
        ("agent-mention", "at", "选择并引用画布节点"),
    ]
    .into_iter()
    .enumerate()
    {
        field = field.child(
            controls::tool(
                key,
                glyph,
                title,
                32.,
                32.,
                if i == 1 && s.session.selected.is_empty() {
                    Style::Disabled
                } else {
                    Style::Plain
                },
                move |s: &mut Studio, tx| match i {
                    0 => s.request_file(Source::Director, None, tx),
                    1 => {
                        for id in s.session.selected.clone() {
                            s.add_reference(id);
                        }
                        tx.focus("director-input", false);
                    }
                    2 => s.show_dialog(Dialog::Skills(Source::Director)),
                    _ => s.show_dialog(Dialog::Pick(Source::Director)),
                },
            )
            .absolute(10. + i as f32 * 36., h - 43.),
        );
    }

    let shortcut = if cfg!(target_os = "macos") {
        "⌘ + Enter"
    } else {
        "Ctrl + Enter"
    };
    if chat_mode {
        let ready = chat::send_availability(s);
        let tip = match ready.action {
            SendAction::Stop => "停止当前回复".into(),
            SendAction::OpenConfirm => ready
                .reason
                .unwrap_or_else(|| format!("检查发送范围并确认 · {shortcut}")),
            _ => ready
                .reason
                .unwrap_or_else(|| format!("发送给当前模型 · {shortcut}")),
        };
        let btn = match ready.action {
            SendAction::Stop => controls::action(
                "director-stop",
                tip.clone(),
                metrics::HIT,
                metrics::HIT,
                |s: &mut Studio, tx| s.submit_director_chat(tx),
            )
            .fill(c(DANGER_BG))
            .hover_fill(c(ROW.hover))
            .press_fill(c(ROW.pressed))
            .center()
            .radius(radius::TILE)
            .child(el().size(10., 10.).radius(2.).fill(c(DANGER))),
            _ => {
                let control = if ready.enabled {
                    controls::action(
                        "director-send",
                        tip.clone(),
                        metrics::HIT,
                        metrics::HIT,
                        |s: &mut Studio, tx| s.submit_director_chat(tx),
                    )
                    .fill(c(ACTION.normal))
                    .hover_fill(c(ACTION.hover))
                    .press_fill(c(ACTION.pressed))
                } else {
                    el().key("director-send")
                        .label(tip.clone())
                        .role("button")
                        .disabled(true)
                        .size(metrics::HIT, metrics::HIT)
                        .fill(c(SELECTED))
                };
                control.center().radius(radius::TILE).child(icon(
                    "send",
                    metrics::TOOL_ICON,
                    if ready.enabled {
                        ON_PRIMARY
                    } else {
                        LABEL.disabled
                    },
                ))
            }
        };
        let key = if ready.action == SendAction::Stop {
            "director-stop"
        } else {
            "director-send"
        };
        field.child(paida_ui::hint::<Studio>(btn, key, &tip).absolute(w - 46., h - 43.))
    } else {
        field.child(
            hub::send(
                "director-save",
                &format!("保存手记到画布 · {shortcut}"),
                !work.message.text.trim().is_empty(),
                Source::Director,
            )
            .absolute(w - 46., h - 43.),
        )
    }
}

fn toggle_pill(
    key: &'static str,
    text_label: &'static str,
    tip: &'static str,
    active: bool,
    enabled: bool,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let base = if enabled {
        controls::action(key, tip, 62., 20., run)
            .fill(c(if active { ACCENT_SOFT } else { PAPER }))
            .hover_fill(c(if active { ACCENT_ACTIVE } else { ROW.hover }))
            .press_fill(c(ROW.pressed))
    } else {
        el().key(key)
            .label(tip)
            .role("button")
            .disabled(true)
            .size(62., 20.)
            .fill(c(CARD))
    };
    let tone = if !enabled {
        LABEL.disabled
    } else if active {
        BLUE
    } else {
        LESS
    };
    paida_ui::hint::<Studio>(
        base.radius(radius::CHIP)
            .a11y_selected(active && enabled)
            .center()
            .child(caption(text_label, font::DETAIL, font::MEDIUM, tone)),
        key,
        tip,
    )
}

fn is_contained_rel(path: &std::path::Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

fn ref_badge(s: &Studio, node: Option<&crate::canvas::Node>) -> El {
    const SIZE: f32 = 20.;
    let Some(node) = node else {
        return rect(3., 3., SIZE, SIZE, radius::SMALL, DANGER_BG)
            .center()
            .child(icon("warning", 12., WARNING));
    };
    match node.kind {
        Kind::Image => match node.image.as_deref() {
            Some(rel) if is_contained_rel(rel) => {
                super::super::assets::node_thumb(s, &s.session.root, true, node, SIZE, SIZE)
                    .absolute(3., 3.)
            }
            Some(_) => rect(3., 3., SIZE, SIZE, radius::SMALL, WARNING_BG)
                .center()
                .child(icon("warning", 12., WARNING)),
            None => rect(3., 3., SIZE, SIZE, radius::SMALL, CARD)
                .center()
                .child(icon("image", 13., LESS)),
        },
        Kind::Video => match node.roll.main() {
            Some(clip) if is_contained_rel(&clip.file) && !s.missing.contains(&clip.file) => {
                super::super::assets::node_thumb(s, &s.session.root, true, node, SIZE, SIZE)
                    .absolute(3., 3.)
            }
            _ => rect(3., 3., SIZE, SIZE, radius::SMALL, CARD)
                .center()
                .child(icon("video", 13., LESS)),
        },
        Kind::Audio => rect(3., 3., SIZE, SIZE, radius::SMALL, CARD)
            .center()
            .child(icon("wave", 13., TAGS[0])),
        Kind::Text => rect(3., 3., SIZE, SIZE, radius::SMALL, CARD)
            .center()
            .child(icon("text", 13., LESS)),
    }
}

fn reference_strip(s: &Studio, w: f32, chat_mode: bool, images_on: bool) -> (El, f32) {
    let strip_w = (w - 32.).max(120.);
    let gap_x = 6.;
    let mut rows: Vec<(f32, Vec<El>)> = Vec::new();
    let max_row_w = (strip_w - 6.).max(114.);

    for id in s.shell.work.refs.iter().copied() {
        let node = s.board.get(id);
        let title = node.map(|n| n.title.as_str()).unwrap_or("节点已删除");
        let name = trim(title, 6);
        let chip_tip = match node {
            None => "移除失效引用（节点已删除）".to_owned(),
            Some(n) => match n.kind {
                Kind::Audio => format!("移除音频引用 {title}（仅发送文字信息，不附带音频文件）"),
                Kind::Image => match n.image.as_deref() {
                    Some(rel) if !is_contained_rel(rel) => {
                        format!("移除图片引用 {title}（路径不可用）")
                    }
                    None => format!("移除图片引用 {title}（暂无图片）"),
                    Some(_) if chat_mode && images_on => {
                        format!("移除图片引用 {title}（将附带图片）")
                    }
                    Some(_) if chat_mode => format!("移除图片引用 {title}（当前仅发送文字信息）"),
                    Some(_) => format!("移除图片引用 {title}"),
                },
                Kind::Video => match n.roll.main() {
                    Some(clip)
                        if is_contained_rel(&clip.file) && !s.missing.contains(&clip.file) =>
                    {
                        if chat_mode && images_on {
                            format!("移除视频引用 {title}（将附带封面）")
                        } else if chat_mode {
                            format!("移除视频引用 {title}（当前仅发送文字信息）")
                        } else {
                            format!("移除视频引用 {title}")
                        }
                    }
                    Some(_) => format!("移除视频引用 {title}（封面暂不可用）"),
                    None => format!("移除视频引用 {title}（暂无主版本）"),
                },
                Kind::Text => format!("移除引用 {title}"),
            },
        };
        let name_w = name
            .chars()
            .fold(0_f32, |acc, ch| {
                acc + if ch.is_ascii() {
                    font::CAPTION * 0.62
                } else {
                    font::CAPTION * 1.05
                }
            })
            .ceil();
        let chip_w = (27. + name_w + 22.).clamp(68., (max_row_w - 2.).max(68.));
        let key = format!("drop-ref-{id}");
        let chip = controls::action(
            key.clone(),
            chip_tip.clone(),
            chip_w,
            26.,
            move |s: &mut Studio, tx| {
                s.director_dispatch_mention(MentionsEvent::Remove(id), tx);
            },
        )
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .fill(c(PAPER))
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(ref_badge(s, node))
        .child(
            txt(name, font::CAPTION, INK, 27., 5.)
                .max_w((chip_w - 47.).max(16.))
                .single_line()
                .truncate_fade(),
        )
        .child(icon("close", 12., LESS).absolute(chip_w - 17., 7.));
        let item = paida_ui::hint::<Studio>(chip, &key, &chip_tip);

        if let Some((cur_w, cur)) = rows.last_mut()
            && *cur_w + gap_x + chip_w <= max_row_w
        {
            *cur_w += gap_x + chip_w;
            cur.push(item);
        } else {
            rows.push((chip_w, vec![item]));
        }
    }

    if rows.len() == 1 {
        let mut row = rune::row()
            .key("reference-strip")
            .size(strip_w, 26.)
            .gap(gap_x);
        for item in rows.remove(0).1 {
            row = row.child(item);
        }
        return (row, 9.);
    }

    let mut list = rune::col()
        .key("reference-strip")
        .size(strip_w, 28.)
        .gap(space::XXS)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);
    for (_, items) in rows {
        let mut row = rune::row().size(max_row_w, 26.).gap(gap_x).shrink_by(0.);
        for item in items {
            row = row.child(item);
        }
        list = list.child(row);
    }
    (list, 8.)
}
