//! Modal view for the compact audio generation editor (`1370x932` and `840x560`).
use super::AudioGenDraft;
use crate::{
    AudioAction, AudioCapabilityKind, AudioCatalogModel, AudioCatalogProvider, AudioHost,
    confirm_audio_generate, refresh_request_id, request_audio_plan,
};
use paida_ui::{
    Window,
    controls::{self as kit, ButtonExt, Style},
    dialog::Dialog,
    glyph::icon,
    paint::{box_at, c, caption, label, rect, text_viewport},
    tokens::{self as tone, font, radius, space},
};
use rune::{Cursor, El, ScrollSpec, TextStyle, Tx, col, el, row, text_input};

/// Renders the compact audio generation dialog sized safely for both
/// `1370x932` and `840x560` viewports in day and night appearances.
pub fn editor_view<H: AudioHost + Window + 'static>(host: &H, w: f32, h: f32) -> Option<El> {
    let draft = host.audio_draft()?;
    let catalog = host.audio_catalog();
    let dialog_w = (w - 32.).clamp(360., 580.);
    let dialog_h = (h - 48.).clamp(400., 590.);
    let dialog = Dialog::new([w, h], [dialog_w, dialog_h], 1.);
    let inner_w = dialog.width - space::XL * 2.;
    let header_h = 52.;
    let cap_top = header_h + 10.;
    let cap_h = 34.;
    let scroll_top = cap_top + cap_h + 10.;
    let footer_h = 60.;
    let body_h = (dialog.height - scroll_top - footer_h - 6.).max(180.);

    let compatible: Vec<&AudioCatalogProvider> = catalog
        .iter()
        .filter(|p| p.supports(draft.capability))
        .collect();
    let active_provider = draft
        .service_id
        .as_deref()
        .and_then(|id| compatible.iter().copied().find(|p| p.id == id))
        .or_else(|| compatible.first().copied());
    let models: Vec<&AudioCatalogModel> = active_provider
        .map(|p| p.models_for(draft.capability))
        .unwrap_or_default();
    let active_model = draft
        .model_id
        .as_deref()
        .and_then(|id| models.iter().copied().find(|m| m.id == id))
        .or_else(|| models.first().copied());

    let can_submit = draft.validate(catalog).is_ok();
    let status_err = draft.error.as_deref();

    let header = box_at(0., 0., dialog.width, header_h)
        .child(icon("wave", 18., tone::BLUE).absolute(space::XL, 17.))
        .child(caption("生成音频", font::TITLE, font::BOLD, tone::INK).absolute(48., 13.))
        .child(
            label(
                format!("节点 #{}", draft.node_id),
                font::CAPTION,
                tone::MUTED,
            )
            .absolute(132., 18.),
        )
        .child(
            kit::tool::<H>(
                "audio-gen-close",
                "close",
                "关闭音频生成面板",
                32.,
                32.,
                Style::Plain,
                |h: &mut H, tx| {
                    h.close_audio_draft();
                    tx.instant();
                },
            )
            .absolute(dialog.width - 48., 10.),
        );

    // 1. Pinned capability selector (Speech / Music / SoundEffect).
    let mut cap_row = row().size(inner_w, cap_h).gap(space::XS).items_center();
    let cap_w = ((inner_w - space::XS * 2.) / 3.).floor();
    for cap in AudioCapabilityKind::ALL {
        let on = draft.capability == cap;
        let btn = kit::action::<H>(
            format!("audio-cap-{}", cap.as_str()),
            cap.label(),
            cap_w,
            32.,
            move |h: &mut H, tx| {
                let catalog_copy = h.audio_catalog().to_vec();
                if let Some(d) = h.audio_draft_mut() {
                    d.set_capability(cap, &catalog_copy);
                }
                refresh_request_id(h);
                tx.instant();
            },
        )
        .a11y_selected(on)
        .radius(radius::ELEMENT)
        .fill(c(if on { tone::ACCENT_SOFT } else { tone::CARD }))
        .border(1., c(if on { tone::BLUE } else { tone::EDGE }))
        .hover(c(if on { tone::ACCENT_ACTIVE } else { tone::HOVER }))
        .center()
        .child(
            row()
                .gap(6.)
                .items_center()
                .child(icon(
                    cap.glyph(),
                    14.,
                    if on { tone::BLUE } else { tone::LESS },
                ))
                .child(caption(
                    cap.label(),
                    font::BODY,
                    if on { font::MEDIUM } else { font::NORMAL },
                    if on { tone::BLUE } else { tone::SECONDARY },
                )),
        );
        cap_row = cap_row.child(btn);
    }

    let mut scroll = col()
        .key("audio-gen-scroll")
        .size(inner_w, body_h)
        .gap(10.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::SMALL)
        .on_wheel_any(|_, _| true);

    // 2. Service & model selector (strictly compatible catalog entries).
    scroll = scroll.child(provider_section::<H>(
        &compatible,
        active_provider,
        draft.capability,
        inner_w,
    ));
    if let Some(provider) = active_provider {
        scroll = scroll.child(model_section::<H>(provider, &models, active_model, inner_w));
    }

    // 3. Voice (for Speech) or Duration (for Music / SoundEffect).
    if draft.capability.uses_voice() {
        scroll = scroll.child(voice_section::<H>(draft, active_model, inner_w));
    } else {
        scroll = scroll.child(duration_section::<H>(draft, active_model, inner_w));
    }

    // 4. Prompt editor.
    let (prompt_label, prompt_placeholder) = match draft.capability {
        AudioCapabilityKind::Speech => ("台词文本", "输入要合成的台词或旁白…"),
        AudioCapabilityKind::Music => ("音乐描述", "描述风格、配器、情绪与节奏…"),
        AudioCapabilityKind::SoundEffect => ("音效描述", "描述声音来源、环境与质感…"),
    };
    let input = text_input(&draft.prompt, TextStyle::new(font::BODY, font::NORMAL))
        .key("audio-gen-prompt")
        .label(prompt_label)
        .on_edit_opt(|h: &mut H| {
            h.audio_draft_mut().map(|d| {
                d.mark_dirty();
                &mut d.prompt
            })
        })
        .color(c(tone::INK))
        .placeholder(prompt_placeholder, c(tone::PLACEHOLDER))
        .caret(c(tone::BLUE), c(tone::SELECTION));
    scroll = scroll.child(
        col()
            .w(inner_w)
            .shrink_by(0.)
            .gap(6.)
            .child(label(prompt_label, font::CAPTION, tone::LESS))
            .child(
                el().size(inner_w, 78.)
                    .radius(radius::CONTROL)
                    .fill(c(tone::INPUT))
                    .border(1., c(tone::FIELD.normal))
                    .on_wheel_any(|_, _| true)
                    .child(
                        text_viewport("audio-gen-prompt-scroll", input, inner_w - 20., 62.)
                            .absolute(10., 8.),
                    ),
            ),
    );

    // 5. Request preview (non-network "audio_plan") + cost note.
    scroll = scroll.child(preview_section::<H>(
        draft,
        active_provider,
        active_model,
        inner_w,
    ));

    // 6. Real error banner (if any).
    if let Some(msg) = status_err {
        scroll = scroll.child(
            row()
                .key("audio-gen-error")
                .w(inner_w)
                .shrink_by(0.)
                .padding(10.)
                .gap(8.)
                .items_center()
                .radius(radius::ELEMENT)
                .fill(c(tone::DANGER_BG))
                .border(1., c(tone::DANGER).alpha(0.45))
                .child(icon("warning", 14., tone::DANGER))
                .child(
                    label(msg, font::CAPTION, tone::DANGER)
                        .max_w(inner_w - 42.)
                        .wrap(),
                ),
        );
    }

    let cost_hint = draft
        .preview
        .as_ref()
        .filter(|_| !draft.preview_dirty)
        .map(|p| p.cost_label.as_str())
        .unwrap_or("费用：未知（服务未提供报价）");

    let footer = box_at(0., dialog.height - footer_h, dialog.width, footer_h)
        .child(rect(0., 0., dialog.width, 1., 0., tone::EDGE))
        .child(
            label(cost_hint, font::CAPTION, tone::MUTED)
                .max_w((dialog.width - 246.).max(80.))
                .single_line()
                .truncate()
                .absolute(space::XL, 20.),
        )
        .child(
            kit::button::<H>(
                "audio-gen-cancel",
                "取消",
                76.,
                34.,
                false,
                true,
                |h: &mut H, tx| {
                    h.close_audio_draft();
                    tx.instant();
                },
            )
            .absolute(dialog.width - 210., 13.),
        )
        .child(
            kit::button::<H>(
                "audio-gen-confirm",
                "确认生成",
                104.,
                34.,
                true,
                can_submit,
                |h: &mut H, tx| {
                    confirm_audio_generate(h);
                    tx.instant();
                },
            )
            .absolute(dialog.width - 126., 13.),
        );

    let panel = dialog
        .surface("audio-gen-dialog", "生成音频")
        .hit()
        .on_wheel_any(|_, _| true)
        .on_secondary_press_local(|_: &mut H, _, _| {})
        .child(header)
        .child(rect(0., header_h, dialog.width, 1., 0., tone::EDGE))
        .child(cap_row.absolute(space::XL, cap_top))
        .child(scroll.absolute(space::XL, scroll_top))
        .child(footer);

    let scrim = box_at(0., 0., w, h)
        .key("audio-gen-scrim")
        .fill(c(tone::SCRIM).alpha(0.45))
        .on_wheel_any(|_, _| true)
        .on_magnify(|_: &mut H, _, _| true)
        .on_secondary_press_local(|_: &mut H, _, _| {})
        .on_press(|h: &mut H, tx: &mut Tx| {
            h.close_audio_draft();
            tx.instant();
        });

    Some(
        box_at(0., 0., w, h)
            .key("audio-gen-overlay")
            .on_wheel_any(|_, _| true)
            .child(scrim)
            .child(panel.modal_tx(true, |h: &mut H, tx| {
                h.close_audio_draft();
                tx.instant();
            })),
    )
}

fn provider_section<H: AudioHost + Window + 'static>(
    compatible: &[&AudioCatalogProvider],
    active: Option<&AudioCatalogProvider>,
    cap: AudioCapabilityKind,
    w: f32,
) -> El {
    let Some(provider) = active else {
        return row()
            .key("audio-gen-no-service")
            .size(w, 56.)
            .shrink_by(0.)
            .padding(12.)
            .items_center()
            .radius(radius::CONTROL)
            .fill(c(tone::CARD))
            .border(1., c(tone::EDGE))
            .child(
                col()
                    .w(w - 118.)
                    .gap(2.)
                    .child(caption(
                        format!("暂无支持{}的音频服务", cap.label()),
                        font::BODY,
                        font::MEDIUM,
                        tone::INK,
                    ))
                    .child(label(
                        "请在设置中接入声明音频能力的模型服务。",
                        font::MICRO,
                        tone::MUTED,
                    )),
            )
            .child(kit::button::<H>(
                "audio-gen-open-settings",
                "去配置",
                78.,
                30.,
                false,
                true,
                |h: &mut H, tx| {
                    h.close_audio_draft();
                    h.on_audio_action(AudioAction::OpenSettings);
                    tx.instant();
                },
            ));
    };
    let idx = compatible
        .iter()
        .position(|p| p.id == provider.id)
        .unwrap_or(0);
    let mut bar = row()
        .size(w, 46.)
        .shrink_by(0.)
        .padding(10.)
        .items_center()
        .gap(8.)
        .radius(radius::CONTROL)
        .fill(c(tone::CARD))
        .border(1., c(tone::EDGE))
        .child(label("服务", font::CAPTION, tone::MUTED))
        .child(
            col()
                .w((w - if compatible.len() > 1 { 170. } else { 140. }).max(80.))
                .child(
                    caption(&provider.name, font::BODY, font::MEDIUM, tone::INK)
                        .single_line()
                        .truncate(),
                )
                .child(label(&provider.driver_label, font::DETAIL, tone::MUTED).single_line()),
        );
    if compatible.len() > 1 {
        let prev_id = compatible[(idx + compatible.len() - 1) % compatible.len()]
            .id
            .clone();
        let next_id = compatible[(idx + 1) % compatible.len()].id.clone();
        bar = bar
            .child(kit::tool::<H>(
                "audio-provider-prev",
                "left",
                "上一个音频服务",
                26.,
                26.,
                Style::Plain,
                move |h: &mut H, tx| {
                    let catalog_copy = h.audio_catalog().to_vec();
                    if let Some(d) = h.audio_draft_mut() {
                        d.select_service(prev_id.clone(), &catalog_copy);
                    }
                    refresh_request_id(h);
                    tx.instant();
                },
            ))
            .child(label(
                format!("{}/{}", idx + 1, compatible.len()),
                font::DETAIL,
                tone::MUTED,
            ))
            .child(kit::tool::<H>(
                "audio-provider-next",
                "right",
                "下一个音频服务",
                26.,
                26.,
                Style::Plain,
                move |h: &mut H, tx| {
                    let catalog_copy = h.audio_catalog().to_vec();
                    if let Some(d) = h.audio_draft_mut() {
                        d.select_service(next_id.clone(), &catalog_copy);
                    }
                    refresh_request_id(h);
                    tx.instant();
                },
            ));
    } else {
        bar = bar.child(kit::button::<H>(
            "audio-gen-open-settings",
            "服务设置",
            72.,
            26.,
            false,
            true,
            |h: &mut H, tx| {
                h.close_audio_draft();
                h.on_audio_action(AudioAction::OpenSettings);
                tx.instant();
            },
        ));
    }
    bar
}

fn model_section<H: AudioHost + Window + 'static>(
    _provider: &AudioCatalogProvider,
    models: &[&AudioCatalogModel],
    active: Option<&AudioCatalogModel>,
    w: f32,
) -> El {
    let Some(model) = active else {
        return row().size(w, 34.).shrink_by(0.).items_center().child(label(
            "当前服务未声明兼容该能力的音频模型",
            font::CAPTION,
            tone::WARNING,
        ));
    };
    let idx = models.iter().position(|m| m.id == model.id).unwrap_or(0);
    let mut bar = row()
        .size(w, 34.)
        .shrink_by(0.)
        .items_center()
        .gap(8.)
        .child(label("模型", font::CAPTION, tone::LESS))
        .child(
            caption(model.display_name(), font::BODY, font::MEDIUM, tone::INK)
                .max_w((w - 148.).max(80.))
                .single_line()
                .truncate(),
        );
    if models.len() > 1 {
        let prev_id = models[(idx + models.len() - 1) % models.len()].id.clone();
        let next_id = models[(idx + 1) % models.len()].id.clone();
        bar = bar
            .child(kit::tool::<H>(
                "audio-model-prev",
                "left",
                "上一个音频模型",
                26.,
                26.,
                Style::Plain,
                move |h: &mut H, tx| {
                    let catalog_copy = h.audio_catalog().to_vec();
                    if let Some(d) = h.audio_draft_mut() {
                        d.select_model(prev_id.clone(), &catalog_copy);
                    }
                    refresh_request_id(h);
                    tx.instant();
                },
            ))
            .child(label(
                format!("{}/{}", idx + 1, models.len()),
                font::DETAIL,
                tone::MUTED,
            ))
            .child(kit::tool::<H>(
                "audio-model-next",
                "right",
                "下一个音频模型",
                26.,
                26.,
                Style::Plain,
                move |h: &mut H, tx| {
                    let catalog_copy = h.audio_catalog().to_vec();
                    if let Some(d) = h.audio_draft_mut() {
                        d.select_model(next_id.clone(), &catalog_copy);
                    }
                    refresh_request_id(h);
                    tx.instant();
                },
            ));
    }
    bar
}

fn voice_section<H: AudioHost + Window + 'static>(
    draft: &AudioGenDraft,
    model: Option<&AudioCatalogModel>,
    w: f32,
) -> El {
    let mut wrap = col()
        .w(w)
        .shrink_by(0.)
        .gap(6.)
        .child(label("音色", font::CAPTION, tone::LESS));
    if let Some(m) = model
        && !m.voices.is_empty()
    {
        let mut chips = row()
            .w(w)
            .gap(6.)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .on_wheel_any(|_, _| true);
        for (i, voice) in m.voices.iter().enumerate() {
            let chosen = draft.voice.as_deref() == Some(voice.as_str());
            let v_clone = voice.clone();
            chips = chips.child(
                el().key(format!("audio-voice-{i}"))
                    .button_role()
                    .a11y_selected(chosen)
                    .label(format!("选择音色 {voice}"))
                    .h(28.)
                    .px(10.)
                    .shrink_by(0.)
                    .radius(radius::ELEMENT)
                    .center()
                    .fill(c(if chosen {
                        tone::ACCENT_SOFT
                    } else {
                        tone::CARD
                    }))
                    .border(1., c(if chosen { tone::BLUE } else { tone::EDGE }))
                    .hover(c(if chosen {
                        tone::ACCENT_ACTIVE
                    } else {
                        tone::HOVER
                    }))
                    .cursor(Cursor::Pointer)
                    .child(label(
                        voice,
                        font::CAPTION,
                        if chosen { tone::BLUE } else { tone::SECONDARY },
                    ))
                    .on_press(move |h: &mut H, tx: &mut Tx| {
                        if let Some(d) = h.audio_draft_mut() {
                            d.set_voice(Some(v_clone.clone()));
                        }
                        refresh_request_id(h);
                        tx.instant();
                    }),
            );
        }
        wrap.child(chips)
    } else {
        let input = text_input(
            &draft.custom_voice,
            TextStyle::new(font::CAPTION, font::NORMAL),
        )
        .key("audio-gen-voice-input")
        .label("自定义音色编号")
        .on_edit_opt(|h: &mut H| {
            h.audio_draft_mut().map(|d| {
                d.mark_dirty();
                &mut d.custom_voice
            })
        })
        .color(c(tone::INK))
        .placeholder("可选 · 模型未声明预设音色列表", c(tone::PLACEHOLDER))
        .caret(c(tone::BLUE), c(tone::SELECTION))
        .size(w - 20., 22.);
        wrap = wrap.child(
            el().size(w, 32.)
                .radius(radius::ELEMENT)
                .fill(c(tone::INPUT))
                .border(1., c(tone::FIELD.normal))
                .child(input.absolute(10., 6.)),
        );
        wrap
    }
}

fn duration_section<H: AudioHost + Window + 'static>(
    draft: &AudioGenDraft,
    model: Option<&AudioCatalogModel>,
    w: f32,
) -> El {
    let mut r = row()
        .size(w, 30.)
        .shrink_by(0.)
        .gap(8.)
        .items_center()
        .child(label("时长", font::CAPTION, tone::LESS));
    if let Some(m) = model
        && !m.durations.is_empty()
    {
        for &sec in m.durations.iter().take(6) {
            let chosen = draft.seconds == Some(sec);
            r = r.child(
                el().key(format!("audio-dur-{sec}"))
                    .button_role()
                    .a11y_selected(chosen)
                    .label(format!("{sec} 秒"))
                    .h(26.)
                    .px(10.)
                    .radius(radius::SMALL)
                    .center()
                    .fill(c(if chosen {
                        tone::ACCENT_SOFT
                    } else {
                        tone::CARD
                    }))
                    .border(1., c(if chosen { tone::BLUE } else { tone::EDGE }))
                    .hover(c(if chosen {
                        tone::ACCENT_ACTIVE
                    } else {
                        tone::HOVER
                    }))
                    .cursor(Cursor::Pointer)
                    .child(label(
                        format!("{sec}s"),
                        font::CAPTION,
                        if chosen { tone::BLUE } else { tone::SECONDARY },
                    ))
                    .on_press(move |h: &mut H, tx: &mut Tx| {
                        if let Some(d) = h.audio_draft_mut() {
                            d.set_seconds(Some(sec));
                        }
                        refresh_request_id(h);
                        tx.instant();
                    }),
            );
        }
    } else {
        let label_sec = draft
            .seconds
            .map(|s| format!("{s} 秒"))
            .unwrap_or_else(|| "服务默认".into());
        r = r
            .child(kit::tool::<H>(
                "audio-dur-dec",
                "minus",
                "减少时长",
                26.,
                26.,
                Style::Plain,
                |h: &mut H, tx| {
                    if let Some(d) = h.audio_draft_mut() {
                        d.step_seconds(-1);
                    }
                    refresh_request_id(h);
                    tx.instant();
                },
            ))
            .child(label(label_sec, font::CAPTION, tone::INK))
            .child(kit::tool::<H>(
                "audio-dur-inc",
                "add",
                "增加时长",
                26.,
                26.,
                Style::Plain,
                |h: &mut H, tx| {
                    if let Some(d) = h.audio_draft_mut() {
                        d.step_seconds(5);
                    }
                    refresh_request_id(h);
                    tx.instant();
                },
            ));
        if draft.seconds.is_some() {
            r = r.child(kit::button::<H>(
                "audio-dur-clear",
                "重置默认",
                68.,
                24.,
                false,
                true,
                |h: &mut H, tx| {
                    if let Some(d) = h.audio_draft_mut() {
                        d.set_seconds(None);
                    }
                    refresh_request_id(h);
                    tx.instant();
                },
            ));
        }
    }
    r
}

fn preview_section<H: AudioHost + Window + 'static>(
    draft: &AudioGenDraft,
    provider: Option<&AudioCatalogProvider>,
    model: Option<&AudioCatalogModel>,
    w: f32,
) -> El {
    let mut box_el = col()
        .key("audio-gen-preview")
        .w(w)
        .shrink_by(0.)
        .padding(10.)
        .gap(6.)
        .radius(radius::CONTROL)
        .fill(c(tone::CARD))
        .border(1., c(tone::EDGE_SOFT));
    let can_plan = !draft.prompt.text.trim().is_empty();
    let header = row()
        .size(w - 20., 28.)
        .items_center()
        .child(
            caption(
                "请求预览（本地离线，不发送网络）",
                font::CAPTION,
                font::MEDIUM,
                tone::LESS,
            )
            .w((w - 116.).max(80.)),
        )
        .child(kit::button::<H>(
            "audio-gen-plan",
            "预览请求",
            86.,
            26.,
            false,
            can_plan,
            |h: &mut H, tx| {
                request_audio_plan(h);
                tx.instant();
            },
        ));
    box_el = box_el.child(header);
    if let Some(p) = &draft.preview {
        let stale = if draft.preview_dirty {
            "（参数已变更，请重新预览）"
        } else {
            ""
        };
        box_el = box_el
            .child(label(
                format!("{} / {} {stale}", p.service_label, p.model_label),
                font::MICRO,
                if draft.preview_dirty {
                    tone::WARNING
                } else {
                    tone::INK
                },
            ))
            .child(label(&p.cost_label, font::MICRO, tone::MUTED));
        if let Some(limits) = &p.limits_note {
            box_el = box_el.child(
                label(limits, font::MICRO, tone::MUTED)
                    .max_w(w - 20.)
                    .wrap(),
            );
        }
        if let Some(voices) = &p.voices_note {
            box_el = box_el.child(
                label(voices, font::MICRO, tone::MUTED)
                    .max_w(w - 20.)
                    .wrap(),
            );
        }
    } else {
        let summary = format!(
            "能力：{} · 服务：{} · 模型：{}",
            draft.capability.label(),
            provider.map_or("未选择", |p| p.name.as_str()),
            model.map_or("未选择", |m| m.display_name()),
        );
        box_el = box_el
            .child(
                label(summary, font::MICRO, tone::MUTED)
                    .max_w(w - 20.)
                    .wrap(),
            )
            .child(label(
                "点击「预览请求」向宿主调用 audio_plan 校验参数与报价。",
                font::MICRO,
                tone::SUBTLE,
            ));
    }
    box_el
}
