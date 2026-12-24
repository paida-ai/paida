//! Docked scrollable Add/Edit model drawers anchored inside `provider-editor-card`.
//! Header and Save/Cancel footer remain immediately visible at 840x560 without
//! scrolling, while form fields scroll independently and preserve user drafts.
use super::super::{Field, Form, Studio, widgets};
use super::hints;
use paida_feature_settings::{chat_protocol_hint, chat_protocol_short_label};
use paida_generation::{
    AudioControl, Capability, ModelEntry, ModelModality, TextModel, chat::ChatProtocol,
};
use paida_ui::{controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, Tx, col, el, row};

const READONLY_TIP: &str = "部署配置为只读，请在配置文件中修改后重启拍嗒";

pub(super) fn change(s: &mut Studio) -> &mut Form {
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

pub(super) fn toggle_pill(
    key: String,
    text: &'static str,
    on: bool,
    w: f32,
    managed: bool,
    check_icon: bool,
    tip: &str,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let pill = if managed {
        el().key(key.clone())
            .label(format!("{text}（只读）"))
            .disabled(true)
            .a11y_selected(on)
            .size(w, 24.)
            .shrink_by(0.)
            .radius(radius::SMALL)
            .fill(c(if on { CARD } else { PANEL }))
            .border(space::HAIR, c(EDGE_SOFT))
            .center()
    } else {
        el().key(key.clone())
            .label(text)
            .button_role()
            .a11y_selected(on)
            .size(w, 24.)
            .shrink_by(0.)
            .radius(radius::SMALL)
            .fill(c(if on { RAIL_ACTIVE } else { PANEL }))
            .border(space::HAIR, c(if on { EDGE_STRONG } else { EDGE_SOFT }))
            .hover(c(ROW.hover))
            .cursor(Cursor::Pointer)
            .center()
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                act(s, tx);
                tx.instant();
            })
    };
    let fg = if managed {
        if on { MUTED } else { DISABLED }
    } else if on {
        INK
    } else {
        LESS
    };
    let pill = if check_icon && on {
        pill.child(
            row()
                .gap(4.)
                .items_center()
                .child(icon("check", 11., fg))
                .child(caption(text, font::DETAIL, font::MEDIUM, fg).truncate()),
        )
    } else {
        pill.child(
            caption(
                text,
                font::DETAIL,
                if on { font::MEDIUM } else { font::NORMAL },
                fg,
            )
            .truncate(),
        )
    };
    paida_ui::hint::<Studio>(pill, &key, if managed { READONLY_TIP } else { tip })
}

pub(super) fn drawer_input(
    managed: bool,
    f: &Form,
    field: Field,
    key: String,
    caption_text: &str,
    hint_txt: &str,
    w: f32,
    h: f32,
) -> El {
    if managed {
        hints::readonly_field_box(
            key,
            caption_text,
            f.value(field),
            hint_txt,
            w,
            h,
            READONLY_TIP,
        )
    } else {
        widgets::settings_input(
            key,
            &f.fields[field as usize],
            caption_text,
            hint_txt,
            w,
            h,
            move |s| {
                s.gen_ui
                    .editor
                    .as_mut()
                    .map(|v| &mut v.fields[field as usize])
            },
        )
    }
}

pub(super) fn error_banner(key: &'static str, msg: &str, w: f32) -> El {
    row()
        .key(key)
        .w(w)
        .h(26.)
        .shrink_by(0.)
        .px(10.)
        .gap(6.)
        .items_center()
        .radius(radius::SMALL)
        .fill(c(WARNING_BG))
        .child(icon("warning", 13., WARNING))
        .child(
            label(msg, font::DETAIL, WARNING)
                .size((w - 38.).max(40.), 15.)
                .truncate(),
        )
}

pub(super) fn icon_close(
    key: &'static str,
    tip: &'static str,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let btn = el()
        .key(key)
        .label(tip)
        .button_role()
        .size(26., 26.)
        .shrink_by(0.)
        .radius(radius::SMALL)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .cursor(Cursor::Pointer)
        .center()
        .child(icon("close", 14., MUTED))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            act(s, tx);
            tx.instant();
        });
    paida_ui::hint::<Studio>(btn, key, tip)
}

/// Docked Edit/Inspect Model drawer visible immediately inside `provider-editor-card`.
pub(super) fn render_edit_drawer(
    f: &Form,
    m: &ModelEntry,
    idx: usize,
    w: f32,
    h: f32,
    pad: f32,
    managed: bool,
) -> El {
    let inner = (w - pad * 2.).max(120.);
    let half = ((inner - 8.) * 0.5).max(50.);
    let third = ((inner - 16.) / 3.).max(44.);
    let is_default = !f.profile.model.is_empty() && f.profile.model == m.id;
    let header_h = 34.;
    let err_h = if f.drawer_error.is_some() { 32. } else { 0. };
    let footer_h = 40. + err_h;
    let body_h = (h - header_h - footer_h - 14.).max(80.);

    let default_btn = if managed {
        if is_default {
            widgets::muted_tag("默认", LESS, CARD)
        } else {
            el().size(0., 0.)
        }
    } else {
        let tip = if is_default {
            "当前默认模型，点击取消"
        } else {
            "设为当前供应商默认模型"
        };
        let btn = el()
            .key(format!("model-default-{idx}"))
            .label(tip)
            .button_role()
            .a11y_selected(is_default)
            .size(26., 26.)
            .shrink_by(0.)
            .radius(radius::SMALL)
            .fill(c(if is_default { ACCENT_SOFT } else { PANEL }))
            .hover(c(ROW.hover))
            .cursor(Cursor::Pointer)
            .center()
            .child(icon("link", 13., if is_default { BLUE } else { MUTED }))
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                change(s).toggle_default_model(idx, true);
                tx.instant();
            });
        paida_ui::hint::<Studio>(btn, &format!("model-default-{idx}"), tip)
    };

    let title_budget = (inner - 110.).max(60.);
    let full_tip = if m.label.trim().is_empty() || m.label.trim() == m.id {
        m.id.clone()
    } else {
        format!("{}（{}）", m.display_name(), m.id)
    };
    let mut header = row()
        .key(format!("cfg-model-head-{idx}"))
        .w(inner)
        .h(header_h)
        .shrink_by(0.)
        .gap(6.)
        .items_center()
        .child(paida_ui::hint::<Studio>(
            caption(m.display_name(), font::BODY, font::MEDIUM, INK)
                .key(format!("cfg-model-title-{idx}"))
                .size(
                    m.display_name()
                        .chars()
                        .fold(6.0_f32, |a, ch| a + if ch.is_ascii() { 7.6 } else { 13.4 })
                        .min(title_budget),
                    18.,
                )
                .truncate(),
            &format!("cfg-model-title-{idx}"),
            &full_tip,
        ));
    if managed {
        header = header.child(hints::read_only_badge("cfg-model-readonly"));
    } else if f.has_model_draft(&m.id) {
        header = header.child(widgets::muted_tag("草稿", WARNING, WARNING_BG));
    }
    header = header
        .child(el().grow(1.))
        .child(default_btn)
        .child(icon_close(
            "cfg-model-close",
            if managed {
                "关闭"
            } else {
                "关闭（保留未应用草稿）"
            },
            |s, _| change(s).close_model_drawer_keep_draft(),
        ));

    let mut body = col()
        .key(format!("cfg-model-scroll-{idx}"))
        .size(inner, body_h)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.)
        .gap(8.);

    // Display name + Modality switcher
    let mod_w = ((inner - 12.) / 4.).clamp(44., 54.);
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
            mod_w,
            managed,
            false,
            mod_val.label(),
            move |s, _| change(s).set_model_modality(idx, mod_val),
        ));
    }
    if inner >= 460. {
        let name_w = (inner - (mod_w * 4. + 12.) - 10.).max(100.);
        body = body.child(
            row()
                .w(inner)
                .shrink_by(0.)
                .gap(10.)
                .items_end()
                .child(drawer_input(
                    managed,
                    f,
                    Field::ModelLabel,
                    format!("cfg-model-label-{idx}"),
                    "显示名称",
                    &m.id,
                    name_w,
                    28.,
                ))
                .child(
                    col()
                        .shrink_by(0.)
                        .gap(5.)
                        .child(label("类型", font::DETAIL, LESS).h(16.))
                        .child(mod_row),
                ),
        );
    } else {
        body = body
            .child(drawer_input(
                managed,
                f,
                Field::ModelLabel,
                format!("cfg-model-label-{idx}"),
                "显示名称",
                &m.id,
                inner,
                28.,
            ))
            .child(mod_row);
    }

    // Scoped capabilities
    let caps = allowed_caps(m.modality);
    let cols = if inner >= 310. {
        caps.len().min(4)
    } else {
        caps.len().min(2)
    }
    .max(1);
    let cw = ((inner - (cols - 1) as f32 * 6.) / cols as f32).max(52.);
    let mut cap_grid = col()
        .key(format!("cfg-model-caps-{idx}"))
        .w(inner)
        .shrink_by(0.)
        .gap(5.);
    let mut cr = 0;
    while cr * cols < caps.len() {
        let mut cap_line = row().w(inner).shrink_by(0.).gap(6.);
        for ci_off in 0..cols {
            let ci = cr * cols + ci_off;
            if let Some(&cap) = caps.get(ci) {
                let on = m.capabilities.contains(&cap);
                cap_line = cap_line.child(toggle_pill(
                    format!("model-cap-{ci}"),
                    cap.label(),
                    on,
                    cw,
                    managed,
                    false,
                    cap.label(),
                    move |s, _| {
                        if let Some(model) = change(s).profile.models.get_mut(idx) {
                            if model.capabilities.contains(&cap) && model.capabilities.len() > 1 {
                                model.capabilities.retain(|c| *c != cap);
                            } else if !model.capabilities.contains(&cap) {
                                model.capabilities.push(cap);
                            }
                            if model.modality == ModelModality::Audio
                                && !model.capabilities.iter().any(|c| {
                                    matches!(c, Capability::Music | Capability::SoundEffect)
                                })
                            {
                                model.durations.clear();
                            }
                        }
                        change(s).profile.sync_capabilities_from_models();
                    },
                ));
            }
        }
        cap_grid = cap_grid.child(cap_line);
        cr += 1;
    }
    body = body.child(cap_grid);

    // Modality-specific configuration
    match m.modality {
        ModelModality::Text => {
            let tm = m.text_model.clone().unwrap_or_default();
            let pw = ((inner - 12.) / 3.).max(64.);
            let mut proto_row = row()
                .key(format!("cfg-model-proto-{idx}"))
                .w(inner)
                .shrink_by(0.)
                .gap(6.);
            for (pi, proto) in [
                ChatProtocol::ChatCompletions,
                ChatProtocol::Responses,
                ChatProtocol::AnthropicMessages,
            ]
            .into_iter()
            .enumerate()
            {
                proto_row = proto_row.child(toggle_pill(
                    format!("model-proto-{pi}"),
                    chat_protocol_short_label(proto),
                    tm.protocol == proto,
                    pw,
                    managed,
                    false,
                    chat_protocol_hint(proto),
                    move |s, _| {
                        if let Some(model) = change(s).profile.models.get_mut(idx) {
                            let entry = model.text_model.get_or_insert_with(TextModel::default);
                            entry.protocol = proto;
                        }
                    },
                ));
            }
            body = body.child(proto_row);

            let tw = ((inner - 6.) * 0.5).max(80.);
            body = body
                .child(
                    row()
                        .key(format!("cfg-model-flags-{idx}"))
                        .w(inner)
                        .shrink_by(0.)
                        .gap(6.)
                        .child(toggle_pill(
                            format!("model-vision-{idx}"),
                            "支持视觉",
                            tm.supports_vision,
                            tw,
                            managed,
                            true,
                            "声明模型支持图片输入",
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
                            "支持工具",
                            tm.supports_tools,
                            tw,
                            managed,
                            true,
                            "声明模型支持函数/工具调用",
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
                        .child(drawer_input(
                            managed,
                            f,
                            Field::ModelContextWindow,
                            format!("cfg-model-ctx-{idx}"),
                            "上下文窗口",
                            "留空不限",
                            half,
                            28.,
                        ))
                        .child(drawer_input(
                            managed,
                            f,
                            Field::ModelMaxOutput,
                            format!("cfg-model-max-out-{idx}"),
                            "最大输出 token",
                            "留空默认",
                            half,
                            28.,
                        )),
                );
        }
        ModelModality::Audio => {
            let allows_dur = m
                .capabilities
                .iter()
                .any(|c| matches!(c, Capability::Music | Capability::SoundEffect));
            if allows_dur {
                body = body.child(
                    row()
                        .key(format!("cfg-model-audio-fields-{idx}"))
                        .w(inner)
                        .shrink_by(0.)
                        .gap(8.)
                        .child(drawer_input(
                            managed,
                            f,
                            Field::ModelVoices,
                            format!("cfg-model-voices-{idx}"),
                            "音色列表（逗号分隔）",
                            "alloy, warm",
                            half,
                            28.,
                        ))
                        .child(drawer_input(
                            managed,
                            f,
                            Field::ModelDurations,
                            format!("cfg-model-durations-{idx}"),
                            "时长秒数 (1–600)",
                            "5, 10, 30",
                            half,
                            28.,
                        )),
                );
            } else {
                body = body.child(drawer_input(
                    managed,
                    f,
                    Field::ModelVoices,
                    format!("cfg-model-voices-{idx}"),
                    "独立音频音色列表（逗号分隔）",
                    "alloy, warm_narrator",
                    inner,
                    28.,
                ));
            }
        }
        ModelModality::Image => {
            body = body.child(
                row()
                    .key(format!("cfg-model-img-fields-{idx}"))
                    .w(inner)
                    .shrink_by(0.)
                    .gap(8.)
                    .child(drawer_input(
                        managed,
                        f,
                        Field::ModelAspectRatios,
                        format!("cfg-model-ratios-{idx}"),
                        "画面比例",
                        "1:1, 16:9",
                        third,
                        28.,
                    ))
                    .child(drawer_input(
                        managed,
                        f,
                        Field::ModelResolutions,
                        format!("cfg-model-res-{idx}"),
                        "清晰度",
                        "1K, 2K",
                        third,
                        28.,
                    ))
                    .child(drawer_input(
                        managed,
                        f,
                        Field::ModelMaxImages,
                        format!("cfg-model-max-img-{idx}"),
                        "参考图上限",
                        "随服务",
                        third,
                        28.,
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
                    managed,
                    false,
                    "视频原生音轨支持方式",
                    move |s, _| {
                        if let Some(model) = change(s).profile.models.get_mut(idx) {
                            model.audio_control = ac;
                        }
                    },
                ));
            }
            body = body
                .child(audio_row)
                .child(
                    row()
                        .key(format!("cfg-model-vid-limits-{idx}"))
                        .w(inner)
                        .shrink_by(0.)
                        .gap(8.)
                        .child(drawer_input(
                            managed,
                            f,
                            Field::ModelDurations,
                            format!("cfg-model-durations-{idx}"),
                            "时长(秒)",
                            "5, 10",
                            third,
                            28.,
                        ))
                        .child(drawer_input(
                            managed,
                            f,
                            Field::ModelResolutions,
                            format!("cfg-model-res-{idx}"),
                            "分辨率",
                            "720p, 1080p",
                            third,
                            28.,
                        ))
                        .child(drawer_input(
                            managed,
                            f,
                            Field::ModelAspectRatios,
                            format!("cfg-model-ratios-{idx}"),
                            "比例",
                            "16:9, 9:16",
                            third,
                            28.,
                        )),
                )
                .child(
                    row()
                        .key(format!("cfg-model-vid-refs-{idx}"))
                        .w(inner)
                        .shrink_by(0.)
                        .gap(8.)
                        .child(drawer_input(
                            managed,
                            f,
                            Field::ModelMaxImages,
                            format!("cfg-model-max-img-{idx}"),
                            "参考图上限",
                            "随服务",
                            half,
                            26.,
                        ))
                        .child(drawer_input(
                            managed,
                            f,
                            Field::ModelMaxVideos,
                            format!("cfg-model-max-vid-{idx}"),
                            "参考视频上限",
                            "随服务",
                            half,
                            26.,
                        )),
                );

            for (vi, vp) in m.video_profiles.iter().enumerate() {
                let ratios_txt = if vp.aspect_ratios.is_empty() {
                    "沿用默认比例".into()
                } else {
                    vp.aspect_ratios.join(", ")
                };
                let mut vp_row = row()
                    .key(format!("cfg-vp-row-{vi}"))
                    .w(inner)
                    .h(24.)
                    .shrink_by(0.)
                    .px(8.)
                    .radius(radius::SMALL)
                    .fill(c(if managed { INPUT } else { PANEL }))
                    .border(space::HAIR, c(EDGE_SOFT))
                    .items_center()
                    .gap(8.)
                    .child(
                        caption(
                            format!("{}s · {} → {}", vp.seconds, vp.resolution, ratios_txt),
                            font::DETAIL,
                            font::NORMAL,
                            if managed { MUTED } else { INK },
                        )
                        .truncate(),
                    )
                    .child(el().grow(1.));
                if !managed {
                    vp_row = vp_row.child(paida_ui::hint::<Studio>(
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
                    ));
                }
                body = body.child(vp_row);
            }

            if !managed {
                let vp_w = ((inner - 64.) / 3.).max(44.);
                body = body.child(
                    row()
                        .key(format!("cfg-vp-add-row-{idx}"))
                        .w(inner)
                        .shrink_by(0.)
                        .gap(6.)
                        .items_end()
                        .child(drawer_input(
                            false,
                            f,
                            Field::VideoProfSeconds,
                            format!("cfg-vp-sec-{idx}"),
                            "组合秒",
                            "5",
                            vp_w * 0.65,
                            26.,
                        ))
                        .child(drawer_input(
                            false,
                            f,
                            Field::VideoProfResolution,
                            format!("cfg-vp-res-{idx}"),
                            "分辨率",
                            "1080p",
                            vp_w * 0.95,
                            26.,
                        ))
                        .child(drawer_input(
                            false,
                            f,
                            Field::VideoProfRatios,
                            format!("cfg-vp-ratios-{idx}"),
                            "允许比例",
                            "16:9,9:16",
                            vp_w * 1.4,
                            26.,
                        ))
                        .child(widgets::soft_btn(
                            "cfg-vp-add",
                            "添加",
                            None,
                            46.,
                            26.,
                            move |s, _| {
                                let edit = change(s);
                                if let Err(err) = edit.add_video_profile_row(idx) {
                                    edit.drawer_error = Some(err);
                                } else {
                                    edit.drawer_error = None;
                                }
                            },
                        )),
                );
            }
        }
    }

    let mut footer = col().w(inner).h(footer_h).shrink_by(0.).gap(6.);
    if let Some(ref err) = f.drawer_error {
        footer = footer.child(error_banner("cfg-model-error", err, inner));
    }
    let mut actions = row()
        .key(format!("cfg-model-footer-{idx}"))
        .w(inner)
        .h(30.)
        .shrink_by(0.)
        .gap(8.)
        .items_center()
        .child(label(format!("来源：{}", m.source.label()), font::DETAIL, MUTED).truncate())
        .child(el().grow(1.));
    if managed {
        actions = actions.child(widgets::soft_btn(
            "cfg-model-close-btn",
            "关闭",
            None,
            64.,
            26.,
            |s, _| change(s).close_model_drawer_keep_draft(),
        ));
    } else {
        actions = actions
            .child(widgets::soft_btn(
                "cfg-model-cancel",
                "取消",
                None,
                56.,
                26.,
                move |s, _| {
                    let edit = change(s);
                    edit.cancel_model_drawer(idx);
                    edit.status = "已取消模型参数修改".into();
                },
            ))
            .child(widgets::solid_action(
                "cfg-model-apply",
                "应用参数",
                Some("check"),
                88.,
                26.,
                move |s, _| {
                    let edit = change(s);
                    if edit.apply_model_drawer(idx).is_ok() {
                        edit.status = "已更新模型参数，点击右上「保存」持久化".into();
                    }
                },
            ));
    }
    footer = footer.child(actions);

    el().key(format!("model-drawer-{idx}"))
        .role("dialog")
        .label(format!("编辑模型 {}", m.display_name()))
        .hit()
        .size(w, h)
        .fill(c(PANEL))
        .child(
            col()
                .size(inner, h - 10.)
                .absolute(pad, 0.)
                .gap(6.)
                .child(header)
                .child(widgets::hairline(inner, HAIRLINE))
                .child(body)
                .child(widgets::hairline(inner, HAIRLINE))
                .child(footer),
        )
}
