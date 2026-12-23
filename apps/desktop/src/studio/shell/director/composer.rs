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
        let mut refs = rune::row()
            .size(w - 32., 26.)
            .gap(space::XS)
            .key("reference-strip")
            .clip_rounded(radius::ELEMENT)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            });
        for id in work.refs.iter().copied() {
            let title = s
                .board
                .get(id)
                .map(|n| n.title.as_str())
                .unwrap_or("节点已删除");
            let name = trim(title, 6);
            let width = 40. + name.chars().count() as f32 * font::CAPTION;
            refs = refs.child(
                controls::action(
                    format!("drop-ref-{id}"),
                    format!("移除引用 {title}"),
                    width,
                    26.,
                    move |s: &mut Studio, tx| {
                        s.director_dispatch_mention(MentionsEvent::Remove(id), tx);
                    },
                )
                .radius(radius::ELEMENT)
                .fill(c(PAPER))
                .hover(c(ROW.hover))
                .press(c(ROW.pressed))
                .child(txt(name, font::CAPTION, INK, 9., 4.))
                .child(icon("close", 12., LESS).absolute(width - 22., 7.)),
            );
        }
        field = field.child(refs.absolute(16., 9.));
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
    .wrap();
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
            "外部 · 无引用"
        } else if images_on && scope.visual_asset_count > 0 {
            "外部 · 含图"
        } else {
            "外部 · 仅描述"
        };
        let row_y = h - 67.;
        field = field
            .child(caption(scope_label, font::DETAIL, font::NORMAL, LESS).absolute(14., row_y + 4.))
            .child(
                toggle_pill(
                    "director-scope-images",
                    "附带图片",
                    if supports_vision {
                        "向外部服务附带已引用节点图片/封面"
                    } else {
                        "当前模型未声明视觉能力"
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
                    "提案工具",
                    if supports_tools {
                        "允许模型返回待人工确认的画布提案"
                    } else {
                        "当前模型未声明工具提案能力"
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

    for (i, (key, glyph, title)) in [
        ("agent-attach", "add", "导入并引用素材"),
        ("agent-options", "select", "引用画布中选中的节点"),
        ("agent-skill", "prompt", "创作技能"),
        ("agent-mention", "at", "引用画布节点"),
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

    if chat_mode {
        let ready = chat::send_availability(s);
        let tip = match ready.action {
            SendAction::Stop => "停止当前回复".into(),
            _ => ready
                .reason
                .unwrap_or_else(|| "发送至外部对话模型 · Ctrl / ⌘ + Enter".into()),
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
                "保存手记到画布 · Ctrl / ⌘ + Enter",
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
