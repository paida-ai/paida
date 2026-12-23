//! Compact inline per-model capability, protocol, limit, independent audio, and
//! video profile combination drawer rendered directly under the edited row.
use super::super::{Field, Form, Studio, widgets};
use paida_generation::{
    AudioControl, Capability, ModelEntry, ModelModality, TextModel, chat::ChatProtocol,
};
use paida_ui::{controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, Tx, col, el, row};

fn change(s: &mut Studio) -> &mut Form {
    s.gen_ui.editor.as_mut().expect("service editor open")
}

fn allowed_caps(modality: ModelModality) -> &'static [Capability] {
    match modality {
        ModelModality::Text => &[Capability::Chat],
        ModelModality::Audio => &[
            Capability::Speech,
            Capability::Music,
            Capability::SoundEffect,
        ],
        ModelModality::Image => &[
            Capability::Image,
            Capability::Edit,
            Capability::Inpaint,
            Capability::Panorama,
        ],
        ModelModality::Video => &[
            Capability::Video,
            Capability::ImageToVideo,
            Capability::FirstLastFrame,
            Capability::ReferenceToVideo,
        ],
    }
}

fn toggle_pill(
    key: String,
    text: &'static str,
    on: bool,
    w: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .label(text)
        .button_role()
        .a11y_selected(on)
        .size(w, 22.)
        .shrink_by(0.)
        .radius(radius::SMALL)
        .fill(c(if on { RAIL_ACTIVE } else { PANEL }))
        .border(space::HAIR, c(if on { EDGE_STRONG } else { EDGE_SOFT }))
        .hover(c(ROW.hover))
        .cursor(Cursor::Pointer)
        .center()
        .child(
            caption(
                text,
                font::DETAIL,
                if on { font::MEDIUM } else { font::NORMAL },
                if on { INK } else { LESS },
            )
            .truncate(),
        )
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            act(s, tx);
            tx.instant();
        })
}

pub(super) fn render(f: &Form, m: &ModelEntry, idx: usize, w: f32) -> El {
    let inner = (w - 20.).max(120.);
    let half = ((inner - 8.) * 0.5).max(50.);
    let third = ((inner - 16.) / 3.).max(44.);
    let mut drawer = col()
        .key(format!("model-drawer-{idx}"))
        .w(w)
        .shrink_by(0.)
        .fill(c(INPUT))
        .padding(10.)
        .gap(6.);

    // Row 1: Display name + Modality switcher side by side
    let name_w = if inner >= 460. { inner - 220. } else { inner };
    let mut mod_row = row()
        .key(format!("cfg-model-mod-row-{idx}"))
        .shrink_by(0.)
        .gap(4.)
        .items_center();
    for (mi, mod_val) in [
        ModelModality::Image,
        ModelModality::Video,
        ModelModality::Text,
        ModelModality::Audio,
    ]
    .into_iter()
    .enumerate()
    {
        mod_row = mod_row.child(toggle_pill(
            format!("model-mod-{mi}"),
            mod_val.label(),
            m.modality == mod_val,
            48.,
            move |s, _| change(s).set_model_modality(idx, mod_val),
        ));
    }
    if inner >= 460. {
        drawer = drawer.child(
            row()
                .key(format!("cfg-model-head-{idx}"))
                .w(inner)
                .shrink_by(0.)
                .gap(10.)
                .items_center()
                .child(widgets::settings_input(
                    format!("cfg-model-label-{idx}"),
                    &f.fields[Field::ModelLabel as usize],
                    "显示名称",
                    &m.id,
                    name_w,
                    26.,
                    |s| {
                        s.gen_ui
                            .editor
                            .as_mut()
                            .map(|v| &mut v.fields[Field::ModelLabel as usize])
                    },
                ))
                .child(
                    col()
                        .shrink_by(0.)
                        .gap(4.)
                        .child(label("类型", font::DETAIL, LESS).h(14.))
                        .child(mod_row),
                ),
        );
    } else {
        drawer = drawer
            .child(widgets::settings_input(
                format!("cfg-model-label-{idx}"),
                &f.fields[Field::ModelLabel as usize],
                "显示名称",
                &m.id,
                inner,
                26.,
                |s| {
                    s.gen_ui
                        .editor
                        .as_mut()
                        .map(|v| &mut v.fields[Field::ModelLabel as usize])
                },
            ))
            .child(mod_row);
    }

    // Row 2: Scoped capabilities
    let caps = allowed_caps(m.modality);
    let cols = if inner >= 320. {
        caps.len().min(4)
    } else {
        caps.len().min(2)
    }
    .max(1);
    let cw = ((inner - (cols - 1) as f32 * 6.) / cols as f32).max(52.);
    let mut cap_line = row()
        .key(format!("cfg-model-caps-{idx}"))
        .w(inner)
        .shrink_by(0.)
        .gap(6.);
    for (ci, &cap) in caps.iter().enumerate() {
        let on = m.capabilities.contains(&cap);
        cap_line = cap_line.child(toggle_pill(
            format!("model-cap-{ci}"),
            cap.label(),
            on,
            cw,
            move |s, _| {
                if let Some(model) = change(s).profile.models.get_mut(idx) {
                    if model.capabilities.contains(&cap) && model.capabilities.len() > 1 {
                        model.capabilities.retain(|c| *c != cap);
                    } else if !model.capabilities.contains(&cap) {
                        model.capabilities.push(cap);
                    }
                    if model.modality == ModelModality::Audio
                        && !model
                            .capabilities
                            .iter()
                            .any(|c| matches!(c, Capability::Music | Capability::SoundEffect))
                    {
                        model.durations.clear();
                    }
                }
                change(s).profile.sync_capabilities_from_models();
            },
        ));
    }
    drawer = drawer.child(cap_line);

    // Row 3+: Modality-specific configuration
    match m.modality {
        ModelModality::Text => {
            let tm = m.text_model.clone().unwrap_or_default();
            let pw = ((inner - 12.) / 3.).max(64.);
            let mut proto_row = row()
                .key(format!("cfg-model-proto-{idx}"))
                .w(inner)
                .shrink_by(0.)
                .gap(6.);
            for (pi, (proto, name)) in [
                (ChatProtocol::ChatCompletions, "Chat Completions"),
                (ChatProtocol::Responses, "Responses"),
                (ChatProtocol::AnthropicMessages, "Anthropic Messages"),
            ]
            .into_iter()
            .enumerate()
            {
                proto_row = proto_row.child(toggle_pill(
                    format!("model-proto-{pi}"),
                    name,
                    tm.protocol == proto,
                    pw,
                    move |s, _| {
                        if let Some(model) = change(s).profile.models.get_mut(idx) {
                            let entry = model.text_model.get_or_insert_with(TextModel::default);
                            entry.protocol = proto;
                        }
                    },
                ));
            }
            drawer = drawer.child(proto_row);

            let tw = ((inner - 6.) * 0.5).max(80.);
            drawer = drawer
                .child(
                    row()
                        .key(format!("cfg-model-flags-{idx}"))
                        .w(inner)
                        .shrink_by(0.)
                        .gap(6.)
                        .child(toggle_pill(
                            format!("model-vision-{idx}"),
                            if tm.supports_vision {
                                "支持视觉 ✓"
                            } else {
                                "支持视觉"
                            },
                            tm.supports_vision,
                            tw,
                            move |s, _| {
                                if let Some(model) = change(s).profile.models.get_mut(idx) {
                                    let entry =
                                        model.text_model.get_or_insert_with(TextModel::default);
                                    entry.supports_vision = !entry.supports_vision;
                                }
                            },
                        ))
                        .child(toggle_pill(
                            format!("model-tools-{idx}"),
                            if tm.supports_tools {
                                "支持工具 ✓"
                            } else {
                                "支持工具"
                            },
                            tm.supports_tools,
                            tw,
                            move |s, _| {
                                if let Some(model) = change(s).profile.models.get_mut(idx) {
                                    let entry =
                                        model.text_model.get_or_insert_with(TextModel::default);
                                    entry.supports_tools = !entry.supports_tools;
                                }
                            },
                        )),
                )
                .child(
                    row()
                        .key(format!("cfg-model-limits-{idx}"))
                        .w(inner)
                        .shrink_by(0.)
                        .gap(8.)
                        .child(widgets::settings_input(
                            format!("cfg-model-ctx-{idx}"),
                            &f.fields[Field::ModelContextWindow as usize],
                            "上下文窗口",
                            "留空不限",
                            half,
                            26.,
                            |s| {
                                s.gen_ui
                                    .editor
                                    .as_mut()
                                    .map(|v| &mut v.fields[Field::ModelContextWindow as usize])
                            },
                        ))
                        .child(widgets::settings_input(
                            format!("cfg-model-max-out-{idx}"),
                            &f.fields[Field::ModelMaxOutput as usize],
                            "最大输出 token",
                            "留空默认",
                            half,
                            26.,
                            |s| {
                                s.gen_ui
                                    .editor
                                    .as_mut()
                                    .map(|v| &mut v.fields[Field::ModelMaxOutput as usize])
                            },
                        )),
                );
        }
        ModelModality::Audio => {
            let allows_dur = m
                .capabilities
                .iter()
                .any(|c| matches!(c, Capability::Music | Capability::SoundEffect));
            if allows_dur {
                drawer = drawer.child(
                    row()
                        .key(format!("cfg-model-audio-fields-{idx}"))
                        .w(inner)
                        .shrink_by(0.)
                        .gap(8.)
                        .child(widgets::settings_input(
                            format!("cfg-model-voices-{idx}"),
                            &f.fields[Field::ModelVoices as usize],
                            "音色列表（逗号分隔）",
                            "alloy, warm",
                            half,
                            26.,
                            |s| {
                                s.gen_ui
                                    .editor
                                    .as_mut()
                                    .map(|v| &mut v.fields[Field::ModelVoices as usize])
                            },
                        ))
                        .child(widgets::settings_input(
                            format!("cfg-model-durations-{idx}"),
                            &f.fields[Field::ModelDurations as usize],
                            "支持时长秒数 (1–600)",
                            "5, 10, 30",
                            half,
                            26.,
                            |s| {
                                s.gen_ui
                                    .editor
                                    .as_mut()
                                    .map(|v| &mut v.fields[Field::ModelDurations as usize])
                            },
                        )),
                );
            } else {
                drawer = drawer.child(widgets::settings_input(
                    format!("cfg-model-voices-{idx}"),
                    &f.fields[Field::ModelVoices as usize],
                    "独立音频音色列表（逗号分隔）",
                    "alloy, warm_narrator",
                    inner,
                    26.,
                    |s| {
                        s.gen_ui
                            .editor
                            .as_mut()
                            .map(|v| &mut v.fields[Field::ModelVoices as usize])
                    },
                ));
            }
        }
        ModelModality::Image => {
            drawer = drawer.child(
                row()
                    .key(format!("cfg-model-img-fields-{idx}"))
                    .w(inner)
                    .shrink_by(0.)
                    .gap(8.)
                    .child(widgets::settings_input(
                        format!("cfg-model-ratios-{idx}"),
                        &f.fields[Field::ModelAspectRatios as usize],
                        "画面比例",
                        "1:1, 16:9",
                        third,
                        26.,
                        |s| {
                            s.gen_ui
                                .editor
                                .as_mut()
                                .map(|v| &mut v.fields[Field::ModelAspectRatios as usize])
                        },
                    ))
                    .child(widgets::settings_input(
                        format!("cfg-model-res-{idx}"),
                        &f.fields[Field::ModelResolutions as usize],
                        "清晰度档位",
                        "1K, 2K",
                        third,
                        26.,
                        |s| {
                            s.gen_ui
                                .editor
                                .as_mut()
                                .map(|v| &mut v.fields[Field::ModelResolutions as usize])
                        },
                    ))
                    .child(widgets::settings_input(
                        format!("cfg-model-max-img-{idx}"),
                        &f.fields[Field::ModelMaxImages as usize],
                        "参考图上限",
                        "随服务",
                        third,
                        26.,
                        |s| {
                            s.gen_ui
                                .editor
                                .as_mut()
                                .map(|v| &mut v.fields[Field::ModelMaxImages as usize])
                        },
                    )),
            );
        }
        ModelModality::Video => {
            let aw = ((inner - 18.) / 4.).max(44.);
            let mut audio_row = row()
                .key(format!("cfg-model-audio-ctrl-{idx}"))
                .w(inner)
                .shrink_by(0.)
                .gap(6.);
            for (ai, (ac, caption_text)) in [
                (AudioControl::Unknown, "未知"),
                (AudioControl::Unsupported, "不支持"),
                (AudioControl::AlwaysOn, "始终带"),
                (AudioControl::Toggle, "可切换"),
            ]
            .into_iter()
            .enumerate()
            {
                audio_row = audio_row.child(toggle_pill(
                    format!("model-audio-{ai}"),
                    caption_text,
                    m.audio_control == ac,
                    aw,
                    move |s, _| {
                        if let Some(model) = change(s).profile.models.get_mut(idx) {
                            model.audio_control = ac;
                        }
                    },
                ));
            }
            drawer = drawer.child(audio_row).child(
                row()
                    .key(format!("cfg-model-vid-limits-{idx}"))
                    .w(inner)
                    .shrink_by(0.)
                    .gap(8.)
                    .child(widgets::settings_input(
                        format!("cfg-model-durations-{idx}"),
                        &f.fields[Field::ModelDurations as usize],
                        "时长(秒)",
                        "5, 10",
                        third,
                        26.,
                        |s| {
                            s.gen_ui
                                .editor
                                .as_mut()
                                .map(|v| &mut v.fields[Field::ModelDurations as usize])
                        },
                    ))
                    .child(widgets::settings_input(
                        format!("cfg-model-res-{idx}"),
                        &f.fields[Field::ModelResolutions as usize],
                        "分辨率",
                        "720p, 1080p",
                        third,
                        26.,
                        |s| {
                            s.gen_ui
                                .editor
                                .as_mut()
                                .map(|v| &mut v.fields[Field::ModelResolutions as usize])
                        },
                    ))
                    .child(widgets::settings_input(
                        format!("cfg-model-ratios-{idx}"),
                        &f.fields[Field::ModelAspectRatios as usize],
                        "比例",
                        "16:9, 9:16",
                        third,
                        26.,
                        |s| {
                            s.gen_ui
                                .editor
                                .as_mut()
                                .map(|v| &mut v.fields[Field::ModelAspectRatios as usize])
                        },
                    )),
            );

            for (vi, vp) in m.video_profiles.iter().enumerate() {
                let ratios_txt = if vp.aspect_ratios.is_empty() {
                    "沿用默认比例".into()
                } else {
                    vp.aspect_ratios.join(", ")
                };
                drawer = drawer.child(
                    row()
                        .key(format!("cfg-vp-row-{vi}"))
                        .w(inner)
                        .h(24.)
                        .shrink_by(0.)
                        .px(8.)
                        .radius(radius::SMALL)
                        .fill(c(PANEL))
                        .border(space::HAIR, c(EDGE_SOFT))
                        .items_center()
                        .gap(8.)
                        .child(
                            caption(
                                format!("{}s · {} → {}", vp.seconds, vp.resolution, ratios_txt),
                                font::DETAIL,
                                font::NORMAL,
                                INK,
                            )
                            .truncate(),
                        )
                        .child(el().grow(1.))
                        .child(paida_ui::hint::<Studio>(
                            el().key(format!("cfg-vp-del-{vi}"))
                                .label("移除此视频规格组合")
                                .button_role()
                                .size(20., 20.)
                                .radius(radius::SMALL)
                                .hover(c(DANGER_BG))
                                .cursor(Cursor::Pointer)
                                .center()
                                .child(icon("close", 11., MUTED))
                                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                                    if let Some(model) = change(s).profile.models.get_mut(idx)
                                        && vi < model.video_profiles.len()
                                    {
                                        model.video_profiles.remove(vi);
                                    }
                                    tx.instant();
                                }),
                            &format!("cfg-vp-del-{vi}"),
                            "移除组合",
                        )),
                );
            }

            let vp_w = ((inner - 64.) / 3.).max(44.);
            drawer = drawer.child(
                row()
                    .key(format!("cfg-vp-add-row-{idx}"))
                    .w(inner)
                    .shrink_by(0.)
                    .gap(6.)
                    .items_center()
                    .child(widgets::settings_input(
                        format!("cfg-vp-sec-{idx}"),
                        &f.fields[Field::VideoProfSeconds as usize],
                        "组合秒",
                        "5",
                        vp_w * 0.65,
                        24.,
                        |s| {
                            s.gen_ui
                                .editor
                                .as_mut()
                                .map(|v| &mut v.fields[Field::VideoProfSeconds as usize])
                        },
                    ))
                    .child(widgets::settings_input(
                        format!("cfg-vp-res-{idx}"),
                        &f.fields[Field::VideoProfResolution as usize],
                        "分辨率",
                        "1080p",
                        vp_w * 0.95,
                        24.,
                        |s| {
                            s.gen_ui
                                .editor
                                .as_mut()
                                .map(|v| &mut v.fields[Field::VideoProfResolution as usize])
                        },
                    ))
                    .child(widgets::settings_input(
                        format!("cfg-vp-ratios-{idx}"),
                        &f.fields[Field::VideoProfRatios as usize],
                        "允许比例",
                        "16:9,9:16",
                        vp_w * 1.4,
                        24.,
                        |s| {
                            s.gen_ui
                                .editor
                                .as_mut()
                                .map(|v| &mut v.fields[Field::VideoProfRatios as usize])
                        },
                    ))
                    .child(widgets::soft_btn(
                        "cfg-vp-add",
                        "添加",
                        None,
                        46.,
                        24.,
                        move |s, _| {
                            let edit = change(s);
                            if let Err(err) = edit.add_video_profile_row(idx) {
                                edit.status = err;
                            }
                        },
                    )),
            );
        }
    }

    drawer.child(
        row()
            .key(format!("cfg-model-footer-{idx}"))
            .w(inner)
            .shrink_by(0.)
            .items_center()
            .child(label(
                format!("来源：{}", m.source.label()),
                font::DETAIL,
                MUTED,
            ))
            .child(el().grow(1.))
            .child(widgets::soft_btn(
                "cfg-model-apply",
                "应用模型参数",
                Some("check"),
                112.,
                24.,
                move |s, _| {
                    let edit = change(s);
                    match edit.commit_model_draft(idx) {
                        Ok(()) => {
                            edit.status = "已更新模型参数，点击右上「保存」持久化".into();
                        }
                        Err(err) => {
                            edit.status = err;
                        }
                    }
                },
            )),
    )
}
