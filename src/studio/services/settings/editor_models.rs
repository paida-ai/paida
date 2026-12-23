//! Provider settings tab 1: Multi-model list, /models catalog fetch preview,
//! manual capability & audio_control overrides, and unlisted badge.
use super::super::{Field, Form, SettingsAction, Studio, widgets};
use super::hints;
use paida_generation::{AudioControl, Capability, ModelModality, ModelSource};
use paida_ui::{controls::ButtonExt, paint::*, tokens::*};
use rune::{Cursor, El, Tx, el};

fn change(s: &mut Studio) -> &mut Form {
    s.gen_ui.editor.as_mut().expect("service editor open")
}

pub(super) fn render(f: &Form, w: f32, room: f32, mut panel: El) -> El {
    let left = 18.;
    let mut y = 54.;
    panel = panel
        .child(
            widgets::primary("cfg-fetch-models", "拉取模型目录", "refresh", 142., |s, tx| {
                s.apply_connection(SettingsAction::Catalog, tx);
            })
            .absolute(left, y),
        )
        .child(
            widgets::input_field(
                "cfg-add-model".into(),
                &f.fields[Field::NewModel as usize],
                "手动添加模型 ID",
                "输入模型标识后点击右侧添加",
                (w - 230.).max(120.),
                |s| {
                    s.gen_ui
                        .editor
                        .as_mut()
                        .map(|v| &mut v.fields[Field::NewModel as usize])
                },
            )
            .absolute(left + 150., y - 16.),
        )
        .child(
            widgets::secondary("cfg-add-model-btn", "添加", 68., 35., |s, _| {
                let edit = change(s);
                let id = edit.value(Field::NewModel).to_owned();
                if !id.is_empty() {
                    edit.add_model(id, ModelSource::Manual);
                    edit.fields[Field::NewModel as usize] = rune::TextEdit::new("");
                }
            })
            .absolute(left + w - 68., y + 4.),
        );
    y += 44.;

    if let Some(banner) = hints::probe_banner(&f.catalog_message, f.status_hint.as_deref(), w) {
        panel = panel.child(banner.absolute(left, y));
        y += 34.;
    }

    // Modality filter
    for (i, caption_text) in ["全部", "图片", "视频"].into_iter().enumerate() {
        panel = panel.child(
            widgets::small_chip(
                &format!("model-filter-{i}"),
                caption_text,
                64.,
                24.,
                f.model_filter == i,
                move |s| change(s).model_filter = i,
            )
            .absolute(left + i as f32 * 70., y),
        );
    }
    let catalog_count = f.catalog_models.len();
    if catalog_count > 0 {
        panel = panel.child(
            label(
                format!("目录返回 {catalog_count} 个模型（需手动添加并声明能力）"),
                font::DETAIL,
                LESS,
            )
            .absolute(left + 216., y + 5.),
        );
    }
    y += 32.;

    let list_w = (w * 0.42).clamp(160., 260.);
    let detail_x = left + list_w + 12.;
    let detail_w = w - list_w - 12.;
    let box_h = (room - y - 48.).max(150.);

    // Left: declared models + catalog quick-import
    let mut left_box = widgets::card_group(list_w, box_h).absolute(left, y);
    let mut row_y = 8.;
    for (idx, m) in f.profile.models.iter().enumerate() {
        let show = match f.model_filter {
            1 => m.modality == ModelModality::Image,
            2 => m.modality == ModelModality::Video,
            _ => true,
        };
        if !show || row_y + 42. > box_h - 4. {
            continue;
        }
        let selected = f.selected_model == idx;
        let badge = if m.unlisted {
            ("不在目录", WARNING, WARNING_BG)
        } else {
            (m.source.label(), LESS, PAPER)
        };
        left_box = left_box.child(
            el().key(format!("model-row-{idx}"))
                .label(m.display_name().to_owned())
                .button_role()
                .size(list_w - 12., 40.)
                .absolute(6., row_y)
                .radius(radius::ELEMENT)
                .fill(c(if selected { ACCENT_SOFT } else { CARD }))
                .hover(c(ROW.hover))
                .cursor(Cursor::Pointer)
                .child(
                    caption(
                        m.display_name(),
                        font::CAPTION,
                        font::MEDIUM,
                        if selected { BLUE } else { INK },
                    )
                    .size(list_w - 86., 16.)
                    .absolute(8., 5.)
                    .truncate(),
                )
                .child(
                    label(m.modality.label(), font::DETAIL, LESS).absolute(8., 22.),
                )
                .child(widgets::badge_chip(badge.0, badge.1, badge.2).absolute(list_w - 74., 10.))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    change(s).selected_model = idx;
                    tx.instant();
                }),
        );
        row_y += 44.;
    }
    if f.profile.models.is_empty() {
        left_box = left_box
            .child(label("尚未添加模型条目", font::BODY, INK).absolute(12., 14.))
            .child(
                label("留空时使用左侧默认模型 ID", font::CAPTION, LESS)
                    .absolute(12., 38.),
            );
    }
    // Show un-added catalog preview items below declared list
    for (ci, cm) in f.catalog_models.iter().enumerate() {
        if f.profile.models.iter().any(|m| m.id == cm.id) || row_y + 30. > box_h - 4. {
            continue;
        }
        let cid = cm.id.clone();
        left_box = left_box.child(
            widgets::small_chip(
                &format!("catalog-add-{ci}"),
                &format!("+ {}", cm.id),
                list_w - 12.,
                26.,
                false,
                move |s| change(s).add_model(cid.clone(), ModelSource::Catalog),
            )
            .absolute(6., row_y),
        );
        row_y += 30.;
    }
    panel = panel.child(left_box);

    // Right: manual override editor for selected model
    let mut detail = widgets::card_group(detail_w, box_h).absolute(detail_x, y);
    if let Some(model) = f.profile.models.get(f.selected_model) {
        let sel = f.selected_model;
        detail = detail
            .child(
                caption(model.display_name(), font::CONTROL, font::BOLD, INK)
                    .size(detail_w - 92., 22.)
                    .absolute(12., 10.)
                    .truncate(),
            )
            .child(
                widgets::small_chip("model-remove", "移除", 56., 24., false, move |s| {
                    let edit = change(s);
                    if sel < edit.profile.models.len() {
                        edit.profile.models.remove(sel);
                        edit.selected_model = edit.selected_model.saturating_sub(1);
                    }
                })
                .absolute(detail_w - 68., 10.),
            )
            .child(
                label(
                    format!("来源：{}", model.source.label()),
                    font::DETAIL,
                    LESS,
                )
                .absolute(12., 34.),
            );
        if model.unlisted {
            detail = detail.child(
                widgets::badge_chip("目录中未找到", WARNING, WARNING_BG)
                    .absolute(94., 32.),
            );
        }
        // Modality toggle
        for (mi, mod_val) in [ModelModality::Image, ModelModality::Video]
            .into_iter()
            .enumerate()
        {
            detail = detail.child(
                widgets::small_chip(
                    &format!("model-mod-{mi}"),
                    mod_val.label(),
                    66.,
                    24.,
                    model.modality == mod_val,
                    move |s| {
                        if let Some(m) = change(s).profile.models.get_mut(sel) {
                            m.modality = mod_val;
                        }
                    },
                )
                .absolute(12. + mi as f32 * 72., 58.),
            );
        }
        // Capabilities manual declaration
        detail = detail.child(label("声明能力", font::DETAIL, LESS).absolute(12., 90.));
        let cw = (detail_w - 30.) / 2.;
        for (ci, cap) in Capability::ALL.into_iter().enumerate() {
            let on = model.capabilities.contains(&cap);
            detail = detail.child(
                widgets::small_chip(
                    &format!("model-cap-{ci}"),
                    cap.label(),
                    cw,
                    24.,
                    on,
                    move |s| {
                        if let Some(m) = change(s).profile.models.get_mut(sel) {
                            if m.capabilities.contains(&cap) && m.capabilities.len() > 1 {
                                m.capabilities.retain(|c| *c != cap);
                            } else if !m.capabilities.contains(&cap) {
                                m.capabilities.push(cap);
                            }
                        }
                    },
                )
                .absolute(
                    12. + (ci % 2) as f32 * (cw + 6.),
                    108. + (ci / 2) as f32 * 28.,
                ),
            );
        }
        // AudioControl
        let ay = 224.;
        if ay + 48. <= box_h {
            detail = detail.child(
                label("音画控制（仅「可切换音频」发送 generate_audio）", font::DETAIL, LESS)
                    .absolute(12., ay),
            );
            let aw = (detail_w - 36.) / 4.;
            for (ai, ac) in [
                AudioControl::Unknown,
                AudioControl::Unsupported,
                AudioControl::AlwaysOn,
                AudioControl::Toggle,
            ]
            .into_iter()
            .enumerate()
            {
                detail = detail.child(
                    widgets::small_chip(
                        &format!("model-audio-{ai}"),
                        match ac {
                            AudioControl::Unknown => "未知",
                            AudioControl::Unsupported => "不支持",
                            AudioControl::AlwaysOn => "始终带",
                            AudioControl::Toggle => "可切换",
                        },
                        aw,
                        24.,
                        model.audio_control == ac,
                        move |s| {
                            if let Some(m) = change(s).profile.models.get_mut(sel) {
                                m.audio_control = ac;
                            }
                        },
                    )
                    .absolute(12. + ai as f32 * (aw + 4.), ay + 18.),
                );
            }
        }
    } else {
        detail = detail.child(
            label("添加或选择左侧模型以配置能力与音画参数", font::BODY, LESS)
                .absolute(14., 20.),
        );
    }
    panel.child(detail)
}
