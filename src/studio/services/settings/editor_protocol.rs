//! Collapsible advanced protocol mapping, ComfyUI workflow import, and request options.
use super::super::{Field, Form, Studio, widgets};
use paida_generation::{Driver, Encoding};
use paida_ui::{controls::ButtonExt, paint::*, tokens::*};
use rune::{Cursor, El, Tx, col, el, row};

fn change(s: &mut Studio) -> &mut Form {
    s.gen_ui.editor.as_mut().expect("service editor open")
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

    let header = row()
        .w(inner)
        .shrink_by(0.)
        .items_center()
        .child(caption("接口映射与工作流", font::CAPTION, font::MEDIUM, INK))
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
        Driver::Comfyui => {
            let count = f
                .profile
                .workflow
                .as_ref()
                .and_then(|wf| wf.graph.as_object())
                .map_or(0, |g| g.len());
            let top = row()
                .w(inner)
                .shrink_by(0.)
                .gap(10.)
                .items_center()
                .child(widgets::soft_btn(
                    "load-mapping",
                    "导入 API 工作流",
                    Some("folder"),
                    138.,
                    30.,
                    Studio::import_binding,
                ))
                .child(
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
                        .child(widgets::settings_input(
                            "cfg-bind-prompt".into(),
                            &f.fields[Field::Prompt as usize],
                            "正面提示词",
                            "6.text",
                            half,
                            32.,
                            |s| {
                                s.gen_ui
                                    .editor
                                    .as_mut()
                                    .map(|v| &mut v.fields[Field::Prompt as usize])
                            },
                        ))
                        .child(widgets::settings_input(
                            "cfg-bind-seed".into(),
                            &f.fields[Field::Seed as usize],
                            "随机种子",
                            "3.seed",
                            half,
                            32.,
                            |s| {
                                s.gen_ui
                                    .editor
                                    .as_mut()
                                    .map(|v| &mut v.fields[Field::Seed as usize])
                            },
                        )),
                )
                .child(
                    row()
                        .w(inner)
                        .shrink_by(0.)
                        .gap(10.)
                        .child(widgets::settings_input(
                            "cfg-bind-image".into(),
                            &f.fields[Field::Image as usize],
                            "参考图片",
                            "10.image",
                            half,
                            32.,
                            |s| {
                                s.gen_ui
                                    .editor
                                    .as_mut()
                                    .map(|v| &mut v.fields[Field::Image as usize])
                            },
                        ))
                        .child(widgets::settings_input(
                            "cfg-bind-mask".into(),
                            &f.fields[Field::Mask as usize],
                            "蒙版",
                            "11.image",
                            half,
                            32.,
                            |s| {
                                s.gen_ui
                                    .editor
                                    .as_mut()
                                    .map(|v| &mut v.fields[Field::Mask as usize])
                            },
                        )),
                )
                .child(widgets::settings_input(
                    "cfg-output".into(),
                    &f.fields[Field::Output as usize],
                    "保存结果节点 ID",
                    "有多个输出节点时必填",
                    inner,
                    32.,
                    |s| {
                        s.gen_ui
                            .editor
                            .as_mut()
                            .map(|v| &mut v.fields[Field::Output as usize])
                    },
                ));
        }
        Driver::Custom => {
            let multipart = f
                .profile
                .http
                .as_ref()
                .is_some_and(|x| x.encoding == Encoding::Multipart);
            let mut top = row()
                .w(inner)
                .shrink_by(0.)
                .gap(8.)
                .items_center()
                .child(widgets::soft_btn(
                    "load-mapping",
                    "导入映射文件",
                    Some("folder"),
                    124.,
                    30.,
                    Studio::import_binding,
                ))
                .child(el().grow(1.));
            for (i, (caption_text, val)) in
                [("JSON", Encoding::Json), ("表单", Encoding::Multipart)]
                    .into_iter()
                    .enumerate()
            {
                let active = (i == 1) == multipart;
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
            box_col = box_col
                .child(top)
                .child(
                    row()
                        .w(inner)
                        .shrink_by(0.)
                        .gap(10.)
                        .child(widgets::settings_input(
                            "cfg-post".into(),
                            &f.fields[Field::Url as usize],
                            "提交路径",
                            "/generate",
                            half,
                            32.,
                            |s| {
                                s.gen_ui
                                    .editor
                                    .as_mut()
                                    .map(|v| &mut v.fields[Field::Url as usize])
                            },
                        ))
                        .child(widgets::settings_input(
                            "cfg-poll".into(),
                            &f.fields[Field::Poll as usize],
                            "轮询路径（同步留空）",
                            "/tasks/{id}",
                            half,
                            32.,
                            |s| {
                                s.gen_ui
                                    .editor
                                    .as_mut()
                                    .map(|v| &mut v.fields[Field::Poll as usize])
                            },
                        )),
                )
                .child(widgets::settings_input(
                    "cfg-body".into(),
                    &f.fields[Field::Body as usize],
                    "请求体 JSON · 支持 {{prompt}}/{{model}}/{{image}}",
                    "填写请求映射",
                    inner,
                    32.,
                    |s| {
                        s.gen_ui
                            .editor
                            .as_mut()
                            .map(|v| &mut v.fields[Field::Body as usize])
                    },
                ))
                .child(
                    row()
                        .w(inner)
                        .shrink_by(0.)
                        .gap(10.)
                        .child(widgets::settings_input(
                            "cfg-result-url".into(),
                            &f.fields[Field::Result as usize],
                            "结果 URL 字段",
                            "/data/0/url",
                            half,
                            32.,
                            |s| {
                                s.gen_ui
                                    .editor
                                    .as_mut()
                                    .map(|v| &mut v.fields[Field::Result as usize])
                            },
                        ))
                        .child(widgets::settings_input(
                            "cfg-result-b64".into(),
                            &f.fields[Field::Base64 as usize],
                            "结果 Base64 字段",
                            "/data/0/b64_json",
                            half,
                            32.,
                            |s| {
                                s.gen_ui
                                    .editor
                                    .as_mut()
                                    .map(|v| &mut v.fields[Field::Base64 as usize])
                            },
                        )),
                );
        }
        _ => {
            let mut routes = col().w(inner).shrink_by(0.).gap(5.);
            for (tag, path) in [
                ("图片生成", "POST /v1/images/generations"),
                ("编辑 / 全景", "POST /v1/images/edits"),
                ("视频生成", "POST /v1/videos"),
                ("轮询 / 取回", "GET /v1/videos/{id} · /content"),
            ] {
                routes = routes.child(
                    row()
                        .w(inner)
                        .shrink_by(0.)
                        .gap(10.)
                        .child(label(tag, font::DETAIL, LESS).w(86.))
                        .child(label(path, font::DETAIL, INK).truncate()),
                );
            }
            box_col = box_col.child(routes);
        }
    }

    // Shared defaults row: width / height / seconds / reference limit
    let quarter = ((inner - 24.) / 4.).max(40.);
    box_col = box_col.child(
        row()
            .w(inner)
            .shrink_by(0.)
            .gap(8.)
            .child(widgets::settings_input(
                "cfg-width".into(),
                &f.fields[Field::Width as usize],
                "默认宽",
                "自动",
                quarter,
                30.,
                |s| {
                    s.gen_ui
                        .editor
                        .as_mut()
                        .map(|v| &mut v.fields[Field::Width as usize])
                },
            ))
            .child(widgets::settings_input(
                "cfg-height".into(),
                &f.fields[Field::Height as usize],
                "默认高",
                "自动",
                quarter,
                30.,
                |s| {
                    s.gen_ui
                        .editor
                        .as_mut()
                        .map(|v| &mut v.fields[Field::Height as usize])
                },
            ))
            .child(widgets::settings_input(
                "cfg-seconds".into(),
                &f.fields[Field::Seconds as usize],
                "秒数",
                "自动",
                quarter,
                30.,
                |s| {
                    s.gen_ui
                        .editor
                        .as_mut()
                        .map(|v| &mut v.fields[Field::Seconds as usize])
                },
            ))
            .child(widgets::settings_input(
                "cfg-limit".into(),
                &f.fields[Field::Limit as usize],
                "参考上限",
                "默认",
                quarter,
                30.,
                |s| {
                    s.gen_ui
                        .editor
                        .as_mut()
                        .map(|v| &mut v.fields[Field::Limit as usize])
                },
            )),
    );

    // Auth header selector
    let mut hdr_row = row().w(inner).shrink_by(0.).gap(6.).items_center();
    hdr_row = hdr_row.child(label("请求头", font::DETAIL, LESS).w(46.));
    for (i, h) in ["Authorization", "X-API-Key", "api-key"]
        .into_iter()
        .enumerate()
    {
        let on = f.profile.auth_header.eq_ignore_ascii_case(h);
        hdr_row = hdr_row.child(
            el().key(format!("header-{i}"))
                .label(h)
                .button_role()
                .a11y_selected(on)
                .size(76., 24.)
                .radius(radius::SMALL)
                .fill(c(if on { RAIL_ACTIVE } else { PANEL }))
                .border(space::HAIR, c(if on { EDGE_STRONG } else { EDGE_SOFT }))
                .hover(c(ROW.hover))
                .cursor(Cursor::Pointer)
                .center()
                .child(caption(
                    if i == 0 { "Bearer" } else { h },
                    font::DETAIL,
                    if on { font::MEDIUM } else { font::NORMAL },
                    if on { INK } else { LESS },
                ))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    change(s).profile.auth_header = h.into();
                    tx.instant();
                }),
        );
    }
    box_col = box_col.child(hdr_row);

    box_col = box_col.child(widgets::settings_input(
        "cfg-origins".into(),
        &f.fields[Field::Origins as usize],
        "额外授权下载来源（HTTPS，英文逗号分隔）",
        "默认仅从原服务下载",
        inner,
        30.,
        |s| {
            s.gen_ui
                .editor
                .as_mut()
                .map(|v| &mut v.fields[Field::Origins as usize])
        },
    ));

    if matches!(f.profile.driver, Driver::Openai | Driver::Tela) {
        box_col = box_col.child(widgets::settings_input(
            "cfg-options".into(),
            &f.fields[Field::Extra as usize],
            "额外请求参数 JSON（禁止填密钥/模型/提示词）",
            "{}",
            inner,
            30.,
            |s| {
                s.gen_ui
                    .editor
                    .as_mut()
                    .map(|v| &mut v.fields[Field::Extra as usize])
            },
        ));
    }

    if managed {
        box_col.inert()
    } else {
        box_col
    }
}
