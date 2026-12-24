//! Collapsible advanced protocol mapping, ComfyUI workflow import, restricted
//! JS plugin import/re-import/preview (name, permissions, digest, explicit confirm),
//! and custom auth header configuration.
use super::super::{Field, Form, Studio, widgets};
use super::hints;
use paida_feature_settings::{AUTH_HEADER_PRESETS, SettingsEvent, validate_auth_header};
use paida_generation::{Driver, Encoding};
use paida_ui::{controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, Tx, col, el, row};

const READONLY_TIP: &str = "部署配置为只读，请在配置文件中修改后重启拍嗒";

fn change(s: &mut Studio) -> &mut Form {
    s.gen_ui.editor.as_mut().expect("service editor open")
}

fn proto_input(
    managed: bool,
    f: &Form,
    field: Field,
    key: &'static str,
    title_text: &'static str,
    hint_txt: &'static str,
    w: f32,
    h: f32,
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
        widgets::settings_input(
            key.into(),
            &f.fields[field as usize],
            title_text,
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

pub(super) fn render(f: &Form, w: f32, managed: bool) -> El {
    let inner = (w - 24.).max(120.);
    let half = ((inner - 10.) * 0.5).max(50.);
    let mut box_col = col()
        .key("cfg-advanced-section")
        .w(w)
        .shrink_by(0.)
        .radius(radius::CONTROL)
        .fill(c(INPUT))
        .border(space::HAIR, c(EDGE_SOFT))
        .padding(12.)
        .gap(10.);

    let heading = if f.profile.driver == Driver::Plugin {
        "受限 JS 插件 · 沙箱与权限"
    } else {
        "接口映射与工作流"
    };
    let header = row()
        .key("cfg-proto-header")
        .w(inner)
        .shrink_by(0.)
        .items_center()
        .child(caption(heading, font::CAPTION, font::MEDIUM, INK))
        .child(el().grow(1.))
        .child(if f.show_advanced {
            el().key("cfg-advanced-close")
                .label("收起高级设置")
                .button_role()
                .size(44., 22.)
                .radius(radius::SMALL)
                .hover(c(ROW.hover))
                .cursor(Cursor::Pointer)
                .center()
                .child(label("收起", font::DETAIL, LESS))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    change(s).show_advanced = false;
                    tx.instant();
                })
        } else {
            label(f.profile.driver.label(), font::DETAIL, MUTED)
        });
    box_col = box_col.child(header);

    match f.profile.driver {
        Driver::Plugin => {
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
                    .gap(2.);
                perms = perms.child(caption("权限边界", font::DETAIL, font::MEDIUM, LESS));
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
                    .fill(c(PANEL))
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
                                CARD,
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
                        .key("cfg-plugin-hint"),
                    );
            } else if f.settings_state.staged_plugin.is_none() {
                box_col = box_col.child(
                    label(
                        "选择受限 JS 插件（≤128 KiB），导入仅解析名称、权限与 SHA-256 摘要，不联网。",
                        font::DETAIL,
                        WARNING,
                    )
                    .key("cfg-plugin-empty-hint"),
                );
            }
        }
        Driver::Comfyui => {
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
            box_col = box_col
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
                            "cfg-bind-prompt",
                            "正面提示词",
                            "6.text",
                            half,
                            32.,
                        ))
                        .child(proto_input(
                            managed,
                            f,
                            Field::Seed,
                            "cfg-bind-seed",
                            "随机种子",
                            "3.seed",
                            half,
                            32.,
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
                            "cfg-bind-image",
                            "参考图片",
                            "10.image",
                            half,
                            32.,
                        ))
                        .child(proto_input(
                            managed,
                            f,
                            Field::Mask,
                            "cfg-bind-mask",
                            "蒙版",
                            "11.image",
                            half,
                            32.,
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
                ));
        }
        Driver::Custom => {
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
            for (i, (caption_text, val)) in
                [("JSON", Encoding::Json), ("表单", Encoding::Multipart)]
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
                                tx.instant();
                            }),
                    );
                }
            }
            box_col = box_col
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
                        )),
                );
        }
        Driver::Openai | Driver::Tela => {
            let mut routes = col().w(inner).shrink_by(0.).gap(5.);
            for (tag, path) in [
                ("对话协议", "按协议追加路径，已有 /v1 不重复"),
                ("图片生成", "POST {prefix}/images/generations"),
                ("编辑 / 全景", "POST {prefix}/images/edits"),
                ("视频生成", "POST {prefix}/videos"),
                ("独立语音", "POST {prefix}/audio/speech"),
                ("轮询 / 取回", "GET {prefix}/videos/{id} · /content"),
            ] {
                routes = routes.child(
                    row()
                        .w(inner)
                        .shrink_by(0.)
                        .gap(10.)
                        .child(label(tag, font::DETAIL, LESS).w(78.))
                        .child(
                            label(path, font::DETAIL, if managed { MUTED } else { INK })
                                .size((inner - 88.).max(40.), 15.)
                                .truncate(),
                        ),
                );
            }
            box_col = box_col.child(routes);
        }
    }

    // Shared defaults row: width / height / seconds / reference limit
    let quarter = ((inner - 24.) / 4.).max(40.);
    box_col = box_col.child(
        row()
            .key("cfg-proto-defaults")
            .w(inner)
            .shrink_by(0.)
            .gap(8.)
            .child(proto_input(
                managed,
                f,
                Field::Width,
                "cfg-width",
                "默认宽",
                "自动",
                quarter,
                30.,
            ))
            .child(proto_input(
                managed,
                f,
                Field::Height,
                "cfg-height",
                "默认高",
                "自动",
                quarter,
                30.,
            ))
            .child(proto_input(
                managed,
                f,
                Field::Seconds,
                "cfg-seconds",
                "秒数",
                "自动",
                quarter,
                30.,
            ))
            .child(proto_input(
                managed,
                f,
                Field::Limit,
                "cfg-limit",
                "参考上限",
                "默认",
                quarter,
                30.,
            )),
    );

    // Auth header preset selector + custom X-* header input
    let mut hdr_row = row()
        .key("cfg-proto-hdr-row")
        .w(inner)
        .shrink_by(0.)
        .gap(6.)
        .items_center();
    hdr_row =
        hdr_row.child(label("请求头", font::DETAIL, if managed { MUTED } else { LESS }).w(46.));
    let chip_w = ((inner - 70.) / 3.).clamp(52., 76.);
    for (i, &(_, h, disp)) in AUTH_HEADER_PRESETS.iter().enumerate() {
        let on = f.value(Field::AuthHeader).eq_ignore_ascii_case(h);
        if managed {
            hdr_row = hdr_row.child(
                el().key(format!("header-{i}"))
                    .label(format!("{h}（只读）"))
                    .disabled(true)
                    .a11y_selected(on)
                    .size(chip_w, 24.)
                    .radius(radius::SMALL)
                    .fill(c(if on { CARD } else { PANEL }))
                    .border(space::HAIR, c(EDGE_SOFT))
                    .center()
                    .child(caption(
                        disp,
                        font::DETAIL,
                        if on { font::MEDIUM } else { font::NORMAL },
                        if on { MUTED } else { DISABLED },
                    )),
            );
        } else {
            hdr_row = hdr_row.child(
                el().key(format!("header-{i}"))
                    .label(h)
                    .button_role()
                    .a11y_selected(on)
                    .size(chip_w, 24.)
                    .radius(radius::SMALL)
                    .fill(c(if on { RAIL_ACTIVE } else { PANEL }))
                    .border(space::HAIR, c(if on { EDGE_STRONG } else { EDGE_SOFT }))
                    .hover(c(ROW.hover))
                    .cursor(Cursor::Pointer)
                    .center()
                    .child(caption(
                        disp,
                        font::DETAIL,
                        if on { font::MEDIUM } else { font::NORMAL },
                        if on { INK } else { LESS },
                    ))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        change(s).set_auth_header(h);
                        tx.instant();
                    }),
            );
        }
    }
    box_col = box_col.child(hdr_row).child(
        proto_input(
            managed,
            f,
            Field::AuthHeader,
            "cfg-auth-header",
            "自定义鉴权请求头（仅支持 Authorization / api-key / X-*）",
            "Authorization",
            inner,
            30.,
        )
        .key("cfg-proto-auth-hdr"),
    );
    if !f.value(Field::AuthHeader).is_empty()
        && let Err(err) = validate_auth_header(f.value(Field::AuthHeader))
    {
        box_col = box_col.child(label(err, font::DETAIL, WARNING).key("cfg-proto-hdr-err"));
    }

    box_col = box_col.child(
        proto_input(
            managed,
            f,
            Field::Origins,
            "cfg-origins",
            "额外授权下载来源（HTTPS，英文逗号分隔）",
            "默认仅从原服务下载",
            inner,
            30.,
        )
        .key("cfg-proto-origins"),
    );

    if matches!(f.profile.driver, Driver::Openai | Driver::Tela) {
        box_col = box_col.child(
            proto_input(
                managed,
                f,
                Field::Extra,
                "cfg-options",
                "额外请求参数 JSON（禁止填密钥/模型/提示词）",
                "{}",
                inner,
                30.,
            )
            .key("cfg-proto-options"),
        );
    }

    box_col
}
