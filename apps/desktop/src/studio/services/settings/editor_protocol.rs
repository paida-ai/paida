//! Driver-required protocol configuration cards (ComfyUI workflow bindings,
//! custom HTTP request mapping, and restricted JS plugin preview/sandbox).
//! OpenAI-compatible and Tela providers return `None` to keep the main form minimal.
use super::super::{Field, Form, Studio, widgets};
pub(super) use super::editor_advanced::render_advanced_collapse;
use super::hints;
use paida_feature_settings::SettingsEvent;
use paida_generation::{Driver, Encoding};
use paida_ui::{controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, Tx, col, el, row};

const READONLY_TIP: &str = "部署配置为只读，请在配置文件中修改后重启拍嗒";

fn change(s: &mut Studio) -> &mut Form {
    s.gen_ui.editor.as_mut().expect("service editor open")
}

pub(super) fn proto_input(
    managed: bool,
    f: &Form,
    field: Field,
    key: &'static str,
    title_text: &'static str,
    hint_txt: &'static str,
    w: f32,
    h: f32,
    extra_error: Option<&str>,
) -> El {
    if managed {
        hints::readonly_field_box(
            key.into(),
            title_text,
            f.value(field),
            hint_txt,
            w,
            h,
            READONLY_TIP,
        )
    } else {
        let err = f.field_errors.get(&field).map(String::as_str).or(extra_error);
        widgets::settings_input_with_error(
            key.into(),
            &f.fields[field as usize],
            title_text,
            hint_txt,
            w,
            h,
            err,
            move |s| {
                s.gen_ui
                    .editor
                    .as_mut()
                    .map(|v| &mut v.fields[field as usize])
            },
        )
    }
}

/// Estimated card height when `Driver::Plugin` with a staged preview sits above `editor_basic`.
pub(super) fn driver_required_height_estimate(f: &Form, managed: bool) -> f32 {
    if f.profile.driver != Driver::Plugin {
        return 0.;
    }
    let mut h = 28. + 18.; // padding + header
    if let Some(ref preview) = f.settings_state.staged_plugin {
        let perms = preview.sandbox_permissions().len() as f32;
        h += 10. + 16. + 16. + 5. + 20. + 5. + (14. + perms * 16.) + 5. + 14.;
        if preview.is_reimport {
            h += 19.;
        }
        if !managed && f.staged_plugin_profile.is_some() {
            h += 33.;
        }
    }
    h += 10. + 30.; // actions row
    if f.profile.plugin.is_some() {
        h += 10. + 20. + 10. + 14.;
    } else if f.settings_state.staged_plugin.is_none() {
        h += 10. + 14.;
    }
    h
}

pub(super) fn render_driver_required(f: &Form, w: f32, managed: bool) -> Option<El> {
    let heading = match f.profile.driver {
        Driver::Openai | Driver::Tela => return None,
        Driver::Comfyui => "ComfyUI 工作流节点绑定",
        Driver::Custom => "自定义 HTTP 映射",
        Driver::Plugin => "受限 JS 插件 · 沙箱与权限",
    };

    let inner = (w - 28.).max(120.);
    let half = ((inner - 10.) * 0.5).max(50.);
    let mut card = col()
        .key("cfg-driver-section")
        .w(w)
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .fill(c(PANEL))
        .border(space::HAIR, c(EDGE_SOFT))
        .padding(14.)
        .gap(10.)
        .child(
            row()
                .key("cfg-driver-header")
                .w(inner)
                .shrink_by(0.)
                .items_center()
                .child(caption(heading, font::CAPTION, font::MEDIUM, INK))
                .child(el().grow(1.))
                .child(label(f.profile.driver.label(), font::DETAIL, MUTED)),
        );

    card = match f.profile.driver {
        Driver::Plugin => render_plugin_body(card, f, inner, managed),
        Driver::Comfyui => render_comfyui_body(card, f, inner, half, managed),
        Driver::Custom => render_custom_body(card, f, inner, half, managed),
        Driver::Openai | Driver::Tela => unreachable!(),
    };
    Some(card)
}

fn render_plugin_body(mut box_col: El, f: &Form, inner: f32, managed: bool) -> El {
    let reimport = f.profile.plugin.is_some();
    if let Some(ref preview) = f.settings_state.staged_plugin {
        let heading_note = if preview.is_reimport {
            if preview.fingerprint_changed() {
                format!("待应用更新 · {}（指纹已变更）", preview.name)
            } else {
                format!("重新导入 · {}（指纹未变）", preview.name)
            }
        } else {
            format!("待确认导入 · {}", preview.name)
        };
        let mut perms = col()
            .key("cfg-plugin-perms")
            .w((inner - 20.).max(80.))
            .shrink_by(0.)
            .gap(2.)
            .child(caption("权限边界", font::DETAIL, font::MEDIUM, LESS));
        for (pi, item) in preview.sandbox_permissions().iter().enumerate() {
            perms = perms.child(
                row()
                    .key(format!("cfg-plugin-perm-{pi}"))
                    .w((inner - 20.).max(80.))
                    .shrink_by(0.)
                    .gap(5.)
                    .items_center()
                    .child(icon("lock", 10., MUTED))
                    .child(
                        label(*item, font::DETAIL, SECONDARY)
                            .size((inner - 40.).max(60.), 14.)
                            .truncate(),
                    ),
            );
        }
        let mut preview_box = col()
            .key("cfg-plugin-preview")
            .w(inner)
            .shrink_by(0.)
            .padding(8.)
            .gap(5.)
            .radius(radius::SMALL)
            .fill(c(CARD))
            .border(space::HAIR, c(EDGE_STRONG))
            .child(
                caption(heading_note, font::CAPTION, font::MEDIUM, INK)
                    .key("cfg-plugin-preview-title")
                    .size((inner - 16.).max(80.), 16.)
                    .truncate(),
            )
            .child(
                row()
                    .key("cfg-plugin-preview-meta")
                    .w((inner - 16.).max(80.))
                    .shrink_by(0.)
                    .gap(6.)
                    .items_center()
                    .child(hints::fingerprint_badge(
                        "cfg-plugin-preview-digest",
                        &preview.sha256,
                    ))
                    .child(widgets::muted_tag(
                        &format!("{} 模型", preview.model_count),
                        LESS,
                        PANEL,
                    )),
            )
            .child(perms)
            .child(
                label(preview.network_policy(), font::DETAIL, MUTED)
                    .key("cfg-plugin-preview-net")
                    .size((inner - 16.).max(80.), 14.)
                    .truncate(),
            );
        if preview.is_reimport {
            preview_box = preview_box.child(
                label(
                    "更新保留原服务 ID、地址与凭据引用（改地址需重填凭据）",
                    font::DETAIL,
                    LESS,
                )
                .key("cfg-plugin-reimport-note")
                .size((inner - 16.).max(80.), 14.)
                .truncate(),
            );
        }
        if !managed && f.staged_plugin_profile.is_some() {
            let confirm_label = if preview.is_reimport {
                "应用更新"
            } else {
                "确认导入"
            };
            preview_box = preview_box.child(
                row()
                    .key("cfg-plugin-preview-actions")
                    .gap(8.)
                    .child(widgets::solid_action(
                        "cfg-plugin-apply",
                        confirm_label,
                        Some("check"),
                        92.,
                        28.,
                        |s, tx| {
                            s.dispatch_settings_event(
                                SettingsEvent::ApplyStagedPluginPreview,
                                tx,
                            );
                        },
                    ))
                    .child(widgets::soft_btn(
                        "cfg-plugin-cancel-preview",
                        "取消预览",
                        None,
                        84.,
                        28.,
                        |s, tx| {
                            s.dispatch_settings_event(
                                SettingsEvent::CancelStagedPluginPreview,
                                tx,
                            );
                        },
                    )),
            );
        }
        box_col = box_col.child(preview_box);
    }

    let mut actions = row()
        .key("cfg-plugin-actions")
        .w(inner)
        .shrink_by(0.)
        .gap(8.)
        .items_center();
    if !managed {
        actions = actions.child(paida_ui::hint::<Studio>(
            widgets::soft_btn(
                "cfg-plugin-import",
                if reimport {
                    "重新导入更新…"
                } else {
                    "导入 JS 插件…"
                },
                Some("import"),
                132.,
                30.,
                move |s, tx| {
                    s.dispatch_settings_event(
                        SettingsEvent::RequestImportPluginFile { reimport },
                        tx,
                    );
                },
            ),
            "cfg-plugin-import",
            "选择本地受限 JS 插件（≤128 KiB），先预览名称、权限与 SHA-256 摘要，不联网",
        ));
        if f.profile.plugin.is_some() {
            actions = actions.child(paida_ui::hint::<Studio>(
                widgets::soft_btn(
                    "cfg-plugin-refresh-models",
                    "刷新插件模型",
                    Some("refresh"),
                    116.,
                    30.,
                    |s, tx| {
                        s.dispatch_settings_event(
                            SettingsEvent::RequestRefreshPluginModels,
                            tx,
                        );
                    },
                ),
                "cfg-plugin-refresh-models",
                "仅在点击后发起元数据 GET 请求，不触发生成",
            ));
        }
    } else {
        actions = actions.child(hints::read_only_badge("cfg-plugin-readonly"));
    }
    box_col = box_col.child(actions);

    if let Some(ref plugin) = f.profile.plugin {
        box_col = box_col
            .child(
                row()
                    .key("cfg-plugin-digest-row")
                    .w(inner)
                    .shrink_by(0.)
                    .gap(8.)
                    .items_center()
                    .child(label("当前摘要", font::DETAIL, LESS))
                    .child(hints::fingerprint_badge("cfg-plugin-digest", &plugin.sha256)),
            )
            .child(
                label(
                    "仅在点击「刷新插件模型」时发起元数据 GET 请求；脚本永不接收密钥或系统权限。",
                    font::DETAIL,
                    MUTED,
                )
                .key("cfg-plugin-hint")
                .size(inner, 14.)
                .shrink_by(0.)
                .truncate(),
            );
    } else if f.settings_state.staged_plugin.is_none() {
        box_col = box_col.child(
            label(
                "选择受限 JS 插件（≤128 KiB），导入仅解析名称、权限与 SHA-256 摘要，不联网。",
                font::DETAIL,
                WARNING,
            )
            .key("cfg-plugin-empty-hint")
            .size(inner, 14.)
            .shrink_by(0.)
            .truncate(),
        );
    }
    box_col
}

fn render_comfyui_body(box_col: El, f: &Form, inner: f32, half: f32, managed: bool) -> El {
    let count = f
        .profile
        .workflow
        .as_ref()
        .and_then(|wf| wf.graph.as_object())
        .map_or(0, |g| g.len());
    let mut top = row().w(inner).shrink_by(0.).gap(10.).items_center();
    if !managed {
        top = top.child(widgets::soft_btn(
            "load-mapping",
            "导入 API 工作流",
            Some("folder"),
            138.,
            30.,
            Studio::import_binding,
        ));
    }
    top = top.child(
        label(
            if count == 0 {
                "选择 API 格式 JSON 文件".into()
            } else {
                format!("已读取 {count} 个节点")
            },
            font::DETAIL,
            LESS,
        )
        .truncate(),
    );
    box_col
        .child(top)
        .child(
            row()
                .w(inner)
                .shrink_by(0.)
                .gap(10.)
                .child(proto_input(
                    managed,
                    f,
                    Field::Prompt,
                    "cfg-prompt",
                    "正面提示词",
                    "6.text",
                    half,
                    32.,
                    None,
                ))
                .child(proto_input(
                    managed,
                    f,
                    Field::Seed,
                    "cfg-seed",
                    "随机种子",
                    "3.seed",
                    half,
                    32.,
                    None,
                )),
        )
        .child(
            row()
                .w(inner)
                .shrink_by(0.)
                .gap(10.)
                .child(proto_input(
                    managed,
                    f,
                    Field::Image,
                    "cfg-image",
                    "参考图片",
                    "10.image",
                    half,
                    32.,
                    None,
                ))
                .child(proto_input(
                    managed,
                    f,
                    Field::Mask,
                    "cfg-mask",
                    "蒙版",
                    "11.image",
                    half,
                    32.,
                    None,
                )),
        )
        .child(proto_input(
            managed,
            f,
            Field::Output,
            "cfg-output",
            "保存结果节点 ID",
            "有多个输出节点时必填",
            inner,
            32.,
            None,
        ))
}

fn render_custom_body(box_col: El, f: &Form, inner: f32, half: f32, managed: bool) -> El {
    let multipart = f
        .profile
        .http
        .as_ref()
        .is_some_and(|x| x.encoding == Encoding::Multipart);
    let mut top = row().w(inner).shrink_by(0.).gap(8.).items_center();
    if !managed {
        top = top.child(widgets::soft_btn(
            "load-mapping",
            "导入映射文件",
            Some("folder"),
            124.,
            30.,
            Studio::import_binding,
        ));
    }
    top = top.child(el().grow(1.));
    for (i, (caption_text, val)) in [("JSON", Encoding::Json), ("表单", Encoding::Multipart)]
        .into_iter()
        .enumerate()
    {
        let active = (i == 1) == multipart;
        if managed {
            top = top.child(
                el().key(format!("format-{i}"))
                    .label(format!("{caption_text}（只读）"))
                    .disabled(true)
                    .a11y_selected(active)
                    .size(54., 26.)
                    .radius(radius::SMALL)
                    .fill(c(if active { CARD } else { PANEL }))
                    .border(space::HAIR, c(EDGE_SOFT))
                    .center()
                    .child(caption(
                        caption_text,
                        font::DETAIL,
                        if active { font::MEDIUM } else { font::NORMAL },
                        if active { MUTED } else { DISABLED },
                    )),
            );
        } else {
            top = top.child(
                el().key(format!("format-{i}"))
                    .label(caption_text)
                    .button_role()
                    .a11y_selected(active)
                    .size(54., 26.)
                    .radius(radius::SMALL)
                    .fill(c(if active { RAIL_ACTIVE } else { PANEL }))
                    .border(space::HAIR, c(if active { EDGE_STRONG } else { EDGE_SOFT }))
                    .hover(c(ROW.hover))
                    .press(c(ROW.pressed))
                    .cursor(Cursor::Pointer)
                    .center()
                    .child(caption(
                        caption_text,
                        font::DETAIL,
                        if active { font::MEDIUM } else { font::NORMAL },
                        if active { INK } else { LESS },
                    ))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        if let Some(map) = change(s).profile.http.as_mut() {
                            map.encoding = val;
                        }
                        s.maybe_autosave(tx);
                        tx.instant();
                    }),
            );
        }
    }
    box_col
        .child(top)
        .child(
            row()
                .w(inner)
                .shrink_by(0.)
                .gap(10.)
                .child(proto_input(
                    managed,
                    f,
                    Field::Url,
                    "cfg-post",
                    "提交路径",
                    "/generate",
                    half,
                    32.,
                    None,
                ))
                .child(proto_input(
                    managed,
                    f,
                    Field::Poll,
                    "cfg-poll",
                    "轮询路径（同步留空）",
                    "/tasks/{id}",
                    half,
                    32.,
                    None,
                )),
        )
        .child(proto_input(
            managed,
            f,
            Field::Body,
            "cfg-body",
            "请求体 JSON · 支持 {{prompt}}/{{model}}/{{image}}",
            "填写请求映射",
            inner,
            32.,
            None,
        ))
        .child(
            row()
                .w(inner)
                .shrink_by(0.)
                .gap(10.)
                .child(proto_input(
                    managed,
                    f,
                    Field::Result,
                    "cfg-result-url",
                    "结果 URL 字段",
                    "/data/0/url",
                    half,
                    32.,
                    None,
                ))
                .child(proto_input(
                    managed,
                    f,
                    Field::Base64,
                    "cfg-result-b64",
                    "结果 Base64 字段",
                    "/data/0/b64_json",
                    half,
                    32.,
                    None,
                )),
        )
}