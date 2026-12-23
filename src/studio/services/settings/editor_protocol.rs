//! Provider settings tab 2: Custom HTTP mapping, ComfyUI workflow import, and advanced params.
use super::super::{Field, Form, Studio, widgets};
use paida_generation::{Driver, Encoding};
use paida_ui::{paint::*, tokens::*};
use rune::El;

fn change(s: &mut Studio) -> &mut Form {
    s.gen_ui.editor.as_mut().expect("service editor open")
}

pub(super) fn render(f: &Form, w: f32, room: f32, mut panel: El) -> El {
    let left = 18.;
    let unit = (w - 10.) * 0.5;
    let step = 58. + ((room - 440.) / 8.).clamp(0., 12.);
    let mut y = 54.;
    match f.profile.driver {
        Driver::Comfyui | Driver::Custom => {
            let flow = f.profile.driver == Driver::Comfyui;
            let btn_name = if flow {
                "导入 API 工作流"
            } else {
                "导入映射文件"
            };
            panel = panel.child(
                widgets::primary("load-mapping", btn_name, "folder", 154., Studio::import_binding)
                    .absolute(left, y),
            );
            if flow {
                let count = f
                    .profile
                    .workflow
                    .as_ref()
                    .and_then(|wf| wf.graph.as_object())
                    .map_or(0, |g| g.len());
                panel = panel.child(
                    label(
                        if count == 0 {
                            "选择 API 格式 JSON 文件".into()
                        } else {
                            format!("已读取 {count} 个节点")
                        },
                        font::BODY,
                        LESS,
                    )
                    .absolute(left + 166., y + 10.),
                );
                y += 46.;
                for (i, (prop, id, caption_text, hint)) in [
                    (Field::Prompt, "bind-prompt", "正面提示词", "自动识别或 6.text"),
                    (Field::Seed, "bind-seed", "随机种子", "例如 3.seed"),
                    (Field::Image, "bind-image", "参考图片", "自动识别或 10.image"),
                    (Field::Mask, "bind-mask", "蒙版", "自动识别或 11.image"),
                ]
                .into_iter()
                .enumerate()
                {
                    panel = panel.child(
                        widgets::input_field(
                            format!("cfg-{id}"),
                            &f.fields[prop as usize],
                            caption_text,
                            hint,
                            unit,
                            move |s| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[prop as usize]),
                        )
                        .absolute(left + (i % 2) as f32 * (unit + 10.), y + (i / 2) as f32 * step),
                    );
                }
                y += step * 2.;
                panel = panel.child(
                    widgets::input_field(
                        "cfg-output".into(),
                        &f.fields[Field::Output as usize],
                        "保存结果节点 ID",
                        "有多个输出节点时必填",
                        unit,
                        |s| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[Field::Output as usize]),
                    )
                    .absolute(left, y),
                );
                y += step;
            } else {
                let multipart = f
                    .profile
                    .http
                    .as_ref()
                    .is_some_and(|x| x.encoding == Encoding::Multipart);
                for (i, (caption_text, val)) in [("JSON", Encoding::Json), ("表单", Encoding::Multipart)]
                    .into_iter()
                    .enumerate()
                {
                    panel = panel.child(
                        widgets::chip(
                            &format!("format-{i}"),
                            caption_text,
                            74.,
                            (i == 1) == multipart,
                            move |s| {
                                if let Some(map) = change(s).profile.http.as_mut() {
                                    map.encoding = val;
                                }
                            },
                        )
                        .absolute(left + 166. + i as f32 * 80., y + 2.),
                    );
                }
                y += 46.;
                panel = panel
                    .child(
                        widgets::input_field(
                            "cfg-post".into(),
                            &f.fields[Field::Url as usize],
                            "提交路径",
                            "/generate",
                            unit,
                            |s| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[Field::Url as usize]),
                        )
                        .absolute(left, y),
                    )
                    .child(
                        widgets::input_field(
                            "cfg-poll".into(),
                            &f.fields[Field::Poll as usize],
                            "轮询路径 · 同步接口留空",
                            "/tasks/{id}",
                            unit,
                            |s| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[Field::Poll as usize]),
                        )
                        .absolute(left + unit + 10., y),
                    )
                    .child(
                        widgets::input_field(
                            "cfg-body".into(),
                            &f.fields[Field::Body as usize],
                            "请求体 JSON · 支持 {{prompt}}/{{model}}/{{image}} 等",
                            "填写请求映射",
                            w,
                            |s| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[Field::Body as usize]),
                        )
                        .absolute(left, y + step),
                    )
                    .child(
                        widgets::input_field(
                            "cfg-result-url".into(),
                            &f.fields[Field::Result as usize],
                            "结果 URL 字段",
                            "/data/0/url",
                            unit,
                            |s| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[Field::Result as usize]),
                        )
                        .absolute(left, y + step * 2.),
                    )
                    .child(
                        widgets::input_field(
                            "cfg-result-b64".into(),
                            &f.fields[Field::Base64 as usize],
                            "结果 Base64 字段",
                            "/data/0/b64_json",
                            unit,
                            |s| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[Field::Base64 as usize]),
                        )
                        .absolute(left + unit + 10., y + step * 2.),
                    );
                y += step * 3.;
            }
        }
        _ => {
            for (i, (tag, path)) in [
                ("图片生成", "POST /v1/images/generations"),
                ("编辑 / 重绘 / 全景", "POST /v1/images/edits"),
                ("视频生成", "POST /v1/videos"),
                ("轮询任务", "GET /v1/videos/{id}"),
                ("取回视频", "GET /v1/videos/{id}/content"),
            ]
            .into_iter()
            .enumerate()
            {
                panel = panel
                    .child(label(tag, font::CAPTION, LESS).absolute(left, y + 6. + i as f32 * 28.))
                    .child(label(path, font::BODY, INK).absolute(left + 152., y + 6. + i as f32 * 28.));
            }
            y += 152.;
        }
    }

    // Advanced parameters section
    let stride = (w + 8.) / 4.;
    for (i, (k, id, title, hint)) in [
        (Field::Width, "width", "默认宽度", "自动"),
        (Field::Height, "height", "默认高度", "自动"),
        (Field::Seconds, "seconds", "视频秒数", "自动"),
        (Field::Limit, "limit", "参考上限", "按协议"),
    ]
    .into_iter()
    .enumerate()
    {
        panel = panel.child(
            widgets::input_field(
                format!("cfg-{id}"),
                &f.fields[k as usize],
                title,
                hint,
                stride - 8.,
                move |s| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[k as usize]),
            )
            .absolute(left + stride * i as f32, y),
        );
    }
    y += 60.;
    panel = panel.child(label("凭据请求头", font::CAPTION, LESS).absolute(left, y));
    for (i, h) in ["Authorization", "X-API-Key", "api-key"]
        .into_iter()
        .enumerate()
    {
        panel = panel.child(
            widgets::chip(
                &format!("header-{i}"),
                if i == 0 { "Bearer" } else { h },
                104.,
                f.profile.auth_header.eq_ignore_ascii_case(h),
                move |s| {
                    change(s).profile.auth_header = h.into();
                },
            )
            .absolute(left + i as f32 * 110., y + 18.),
        );
    }
    y += 58.;
    panel = panel.child(
        widgets::input_field(
            "cfg-origins".into(),
            &f.fields[Field::Origins as usize],
            "额外授权下载来源（仅 HTTPS，英文逗号分隔）",
            "默认仅从原服务下载",
            w,
            |s| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[Field::Origins as usize]),
        )
        .absolute(left, y),
    );
    if y + 116. <= room + 40. && matches!(f.profile.driver, Driver::Openai | Driver::Tela) {
        panel = panel.child(
            widgets::input_field(
                "cfg-options".into(),
                &f.fields[Field::Extra as usize],
                "额外请求参数 JSON（禁止填密钥/模型/提示词）",
                "{}",
                w,
                |s| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[Field::Extra as usize]),
            )
            .absolute(left, y + 60.),
        );
    }
    panel
}
