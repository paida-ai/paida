use super::*;
use form::{Auth, Field};
use paida_generation::{Credential, Driver, Encoding};
use rune::secret_input;
const LIGHT: tone::Swatch = tone::INK;
const QUIET: tone::Swatch = tone::LESS;
const LINE: tone::Swatch = tone::EDGE;

fn change(s: &mut Studio) -> &mut Form {
    s.gen_ui.editor.as_mut().expect("service editor open")
}
fn field(f: &Form, k: Field, key: &str, caption: &str, hint: &str, w: f32) -> El {
    let bg = el()
        .size(w, 36.)
        .absolute(0., 21.)
        .fill(c(tone::BG))
        .border(1., c(LINE))
        .radius(9.);
    let input = if matches!(k, Field::Key) && f.auth == Auth::Password {
        secret_input(&f.password, TextStyle::new(14., 400.))
            .on_secret_edit_opt(|s: &mut Studio| s.gen_ui.editor.as_mut().map(|v| &mut v.password))
    } else {
        text_input(&f.fields[k as usize], TextStyle::new(14., 400.)).on_edit_opt(
            move |s: &mut Studio| s.gen_ui.editor.as_mut().map(|v| &mut v.fields[k as usize]),
        )
    };
    el().size(w, 57.)
        .child(label(caption, 12., QUIET).absolute(0., 0.))
        .child(
            bg.child(
                input
                    .key(format!("cfg-{key}"))
                    .label(caption.to_owned())
                    .color(c(LIGHT))
                    .placeholder(hint.to_owned(), c(tone::MUTED))
                    .caret(c(tone::BLUE), c(tone::SELECTION))
                    .size(w - 20., 28.)
                    .absolute(10., 4.),
            ),
        )
}

fn basics(f: &Form, w: f32, room: f32, mut panel: El) -> El {
    let width = (w - 21.) / 4.;
    let gap = ((room - 436.) * 0.17).clamp(0., 28.);
    for (i, driver) in [
        Driver::Openai,
        Driver::Custom,
        Driver::Comfyui,
        Driver::Tela,
    ]
    .into_iter()
    .enumerate()
    {
        panel = panel.child(
            chip(
                &format!("driver-{i}"),
                driver.label(),
                width,
                f.profile.driver == driver,
                move |s| change(s).switch(driver),
            )
            .absolute(21. + i as f32 * (width + 7.), 59.),
        );
    }
    let unit = (w - 12.) * 0.5;
    let y = 102. + gap;
    panel = panel
        .child(field(f, Field::Name, "name", "服务名称", "例如，工作室生图", unit).absolute(21., y))
        .child(
            field(
                f,
                Field::Model,
                "model",
                "模型 ID",
                match f.profile.driver {
                    Driver::Tela => "可留空，沿用 Tela 当前模型",
                    Driver::Comfyui => "可留空，在工作流中选定",
                    _ => "服务提供的模型标识",
                },
                unit,
            )
            .absolute(33. + unit, y),
        );
    let y = y + 63. + gap;
    panel = panel.child(
        field(
            f,
            Field::Address,
            "address",
            "服务地址",
            "https://api.example.com 或内网地址",
            w,
        )
        .absolute(21., y),
    );
    let y = y + 64. + gap;
    let cred_w = (w * 0.43).min(260.);
    for (i, (mode, caption)) in [
        (Auth::Password, "密钥"),
        (Auth::Environment, "变量"),
        (Auth::File, "文件"),
        (Auth::None, "无"),
    ]
    .into_iter()
    .enumerate()
    {
        panel = panel.child(
            chip(
                &format!("auth-{i}"),
                caption,
                cred_w / 4. - 4.,
                f.auth == mode,
                move |s| {
                    let edit = change(s);
                    edit.auth = mode;
                    edit.password.clear_and_hide();
                    edit.fields[Field::Key as usize] = TextEdit::new("");
                },
            )
            .absolute(21. + i as f32 * (cred_w / 4.), y + 22.),
        );
    }
    panel = panel.child(label("鉴权方式", 12., QUIET).absolute(21., y));
    let (cap, hint) = match f.auth {
        Auth::Password if matches!(f.profile.credential, Some(Credential::Keychain(_))) => {
            ("系统凭据管理器", "留空则保留原密钥")
        }
        Auth::Password => ("API Key · 保存到系统凭据管理器", "输入服务密钥"),
        Auth::Environment => ("密钥环境变量名", "PAIDA_STUDIO_KEY"),
        Auth::File => ("密钥文件的绝对路径", "仅在当前设备读取"),
        Auth::None => ("", ""),
    };
    if f.auth == Auth::None {
        panel = panel.child(label("不发送身份凭据", 13., QUIET).absolute(34. + cred_w, y + 28.));
    } else {
        panel = panel.child(
            field(f, Field::Key, "secret", cap, hint, w - cred_w - 12.).absolute(33. + cred_w, y),
        );
    }
    let y = y + 67. + gap;
    panel = panel
        .child(label("开放能力  ·  只选当前模型或工作流支持的操作", 12., QUIET).absolute(21., y));
    let stride = (w + 6.) / 3.;
    for (i, capa) in Capability::ALL.into_iter().enumerate() {
        let on = f.profile.capabilities.contains(&capa);
        panel = panel.child(
            chip(
                &format!("cap-{i}"),
                capa.label(),
                stride - 6.,
                on,
                move |s| {
                    let list = &mut change(s).profile.capabilities;
                    if list.contains(&capa) {
                        list.retain(|c| *c != capa)
                    } else {
                        list.push(capa);
                    }
                },
            )
            .absolute(
                21. + (i % 3) as f32 * stride,
                y + 20. + (i / 3) as f32 * 38.,
            ),
        );
    }
    let y = y + 100. + gap;
    panel
        .child(
            chip(
                "cfg-enabled",
                if f.profile.enabled {
                    "已启用"
                } else {
                    "未启用"
                },
                85.,
                f.profile.enabled,
                |s| {
                    let p = &mut change(s).profile;
                    p.enabled = !p.enabled;
                },
            )
            .absolute(21., y),
        )
        .child(
            chip(
                "cfg-default",
                if f.default_for {
                    "默认服务  ✓"
                } else {
                    "设为默认服务"
                },
                132.,
                f.default_for,
                |s| {
                    let f = change(s);
                    f.default_for = !f.default_for;
                    f.changed_default = true;
                },
            )
            .absolute(114., y),
        )
}
fn protocol(f: &Form, w: f32, room: f32, mut panel: El) -> El {
    let unit = (w - 12.) * 0.5;
    let step = 62. + ((room - 425.) / 6.).clamp(0., 24.);
    let left = 21.;
    match f.profile.driver {
        Driver::Comfyui | Driver::Custom => {
            let flow = f.profile.driver == Driver::Comfyui;
            let name = if flow {
                "导入 API 工作流"
            } else {
                "导入映射文件"
            };
            panel = panel.child(
                primary("load-mapping", name, "folder", 155., Studio::import_binding)
                    .absolute(left, 62.),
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
                        13.,
                        QUIET,
                    )
                    .absolute(left + 169., 72.),
                );
                let y = 119.;
                for (i, (prop, id, title, hint)) in [
                    (
                        Field::Prompt,
                        "bind-prompt",
                        "正面提示词",
                        "自动识别或 6.text",
                    ),
                    (Field::Seed, "bind-seed", "随机种子", "例如 3.seed"),
                    (
                        Field::Image,
                        "bind-image",
                        "参考图片",
                        "自动识别或 10.image",
                    ),
                    (Field::Mask, "bind-mask", "蒙版", "自动识别或 11.image"),
                ]
                .into_iter()
                .enumerate()
                {
                    panel = panel.child(field(f, prop, id, title, hint, unit).absolute(
                        left + (i % 2) as f32 * (unit + 12.),
                        y + step * (i / 2) as f32,
                    ));
                }
                panel = panel
                    .child(
                        field(
                            f,
                            Field::Output,
                            "output",
                            "保存结果的节点 ID",
                            "有多个输出节点时必填",
                            unit,
                        )
                        .absolute(left, y + step * 2.),
                    )
                    .child(
                        label(
                            "绑定格式为节点编号.输入名，多个位置用英文逗号分隔。",
                            12.,
                            QUIET,
                        )
                        .absolute(left, y + step * 3. + 8.),
                    )
                    .child(
                        label(
                            "仅使用可信工作流。路径、模型和节点类型保留在设备配置中。",
                            12.,
                            QUIET,
                        )
                        .absolute(left, y + step * 3. + 32.),
                    );
            } else {
                let multipart = f
                    .profile
                    .http
                    .as_ref()
                    .is_some_and(|x| x.encoding == Encoding::Multipart);
                for (i, (caption, val)) in [("JSON", Encoding::Json), ("表单", Encoding::Multipart)]
                    .into_iter()
                    .enumerate()
                {
                    panel = panel.child(
                        chip(
                            &format!("format-{i}"),
                            caption,
                            78.,
                            (i == 1) == multipart,
                            move |s| {
                                if let Some(map) = change(s).profile.http.as_mut() {
                                    map.encoding = val;
                                }
                            },
                        )
                        .absolute(left + 170. + i as f32 * 84., 64.),
                    )
                }
                let y = 111.;
                panel = panel
                    .child(
                        field(f, Field::Url, "post", "提交路径", "/generate", unit)
                            .absolute(left, y),
                    )
                    .child(
                        field(
                            f,
                            Field::Poll,
                            "poll",
                            "轮询路径 · 同步接口留空",
                            "/tasks/{id}",
                            unit,
                        )
                        .absolute(left + unit + 12., y),
                    )
                    .child(
                        field(
                            f,
                            Field::Body,
                            "body",
                            "请求体 JSON · 使用 {{prompt}}、{{model}}、{{image}} 等占位符",
                            "填写请求映射",
                            w,
                        )
                        .absolute(left, y + step),
                    )
                    .child(
                        field(
                            f,
                            Field::Result,
                            "result-url",
                            "结果 URL 字段",
                            "/data/0/url",
                            unit,
                        )
                        .absolute(left, y + step * 2.),
                    )
                    .child(
                        field(
                            f,
                            Field::Base64,
                            "result-b64",
                            "结果 Base64 字段",
                            "/data/0/b64_json",
                            unit,
                        )
                        .absolute(left + unit + 12., y + step * 2.),
                    )
                    .child(
                        label(
                            "默认用 /id、/status 跟踪任务，其他字段可导入完整映射。",
                            12.,
                            QUIET,
                        )
                        .absolute(left, y + step * 3. + 12.),
                    )
                    .child(
                        label("直接返回媒体文件的接口可将两个结果字段留空。", 12., QUIET)
                            .absolute(left, y + step * 3. + 37.),
                    );
            }
        }
        _ => {
            for (i, (tag, path)) in [
                ("图片生成", "POST /v1/images/generations"),
                ("图片编辑 · 重绘 · 全景", "POST /v1/images/edits"),
                ("视频生成", "POST /v1/videos"),
                ("查询任务", "GET /v1/videos/{id}"),
                ("取回视频", "GET /v1/videos/{id}/content"),
            ]
            .into_iter()
            .enumerate()
            {
                panel = panel
                    .child(label(tag, 13., QUIET).absolute(left, 75. + i as f32 * step))
                    .child(label(path, 14., LIGHT).absolute(left + 168., 75. + i as f32 * step))
                    .child(
                        el().size(w, 1.)
                            .fill(c(LINE))
                            .absolute(left, 113. + i as f32 * step),
                    );
            }
            panel = panel.child(
                label(
                    if f.profile.driver == Driver::Tela {
                        "请连接已运行的 tela serve。拍嗒只通过 HTTP 请求服务。"
                    } else {
                        "若供应商使用不同路径或字段，请选择「自定义 HTTP」。"
                    },
                    12.,
                    tone::BLUE,
                )
                .absolute(left, 65. + step * 5.),
            );
        }
    }
    panel
}
fn defaults(f: &Form, w: f32, room: f32, mut panel: El) -> El {
    let gap = 66. + ((room - 444.) / 6.).clamp(0., 26.);
    let stride = (w + 10.) / 4.;
    for (i, (k, id, title, hint)) in [
        (Field::Width, "width", "默认宽度", "自动"),
        (Field::Height, "height", "默认高度", "自动"),
        (Field::Seconds, "seconds", "视频秒数", "自动"),
        (Field::Limit, "limit", "参考图上限", "按协议"),
    ]
    .into_iter()
    .enumerate()
    {
        panel = panel.child(
            field(f, k, id, title, hint, stride - 10.).absolute(21. + stride * i as f32, 69.),
        );
    }
    let y = 69. + gap;
    panel = panel.child(label("凭据请求头", 12., QUIET).absolute(21., y));
    for (i, h) in ["Authorization", "X-API-Key", "api-key"]
        .into_iter()
        .enumerate()
    {
        panel = panel.child(
            chip(
                &format!("header-{i}"),
                if i == 0 { "Bearer" } else { h },
                118.,
                f.profile.auth_header.eq_ignore_ascii_case(h),
                move |s| {
                    change(s).profile.auth_header = h.into();
                },
            )
            .absolute(21. + i as f32 * 126., y + 20.),
        );
    }
    panel = panel.child(
        field(
            f,
            Field::Origins,
            "origins",
            "额外授权的下载来源 · 仅限 HTTPS，多个来源用英文逗号分隔",
            "默认仅从原服务下载",
            w,
        )
        .absolute(21., y + gap),
    );
    if matches!(f.profile.driver, Driver::Openai | Driver::Tela) {
        panel = panel.child(
            field(
                f,
                Field::Extra,
                "options",
                "额外请求参数 · JSON 对象，不要填写密钥",
                "{}",
                w,
            )
            .absolute(21., y + 2. * gap),
        );
    }
    panel.child(
        label(
            "每次提交前会显示目标服务和引用内容。实际费用由服务商决定。",
            12.,
            QUIET,
        )
        .absolute(21., y + 3. * gap + 13.),
    )
}
pub(in crate::studio) fn settings_view(s: &Studio, w: f32, h: f32) -> El {
    let editor = s.gen_ui.editor.as_ref().unwrap();
    let reg = &s.session.services;
    let managed = reg.managed || reg.issue.is_some();
    let width = (w - 40.).min(1136.);
    let outer = (h - 22.).min(821.);
    let x = (w - width) * 0.5;
    let y = (h - outer) * 0.5;
    // On short displays, put the upper row between the native window controls.
    let title_row = s.shell.enabled && y < tone::metrics::TITLE_BAR;
    let sx = if title_row { x.max(92.) } else { x };
    let end = if title_row {
        (x + width).min(w - 148.)
    } else {
        x + width
    };
    let side = (width * 0.237).clamp(186., 252.);
    let body = width - side - 16.;
    let inner = body - 42.;
    let height = outer - 58.;
    let room = height - 39.;
    let mut page = el().key("service-settings").size(w, h).fill(c(tone::BG));
    page = page
        .child(
            chip(
                "cfg-close",
                if s.shell.home_visible {
                    "返回首页"
                } else if s.gen_ui.review.is_some() {
                    "返回确认"
                } else {
                    "返回画布"
                },
                95.,
                false,
                Studio::close_service_dialog,
            )
            .absolute(sx, y + 5.),
        )
        .child(label("生成服务", 19., LIGHT).absolute(sx + 115., y + 9.))
        .child(
            label(
                if end - sx < 632. {
                    ""
                } else if managed {
                    "部署配置  ·  只读"
                } else {
                    "设备设置  /  不随项目分享"
                },
                12.,
                QUIET,
            )
            .absolute(sx + 219., y + 14.),
        );
    if !managed {
        page = page
            .child(
                el().key("cfg-test")
                    .label("测试连接")
                    .button_role()
                    .size(102., 37.)
                    .absolute(end - 246., y + 3.)
                    .radius(11.)
                    .fill(c(tone::PAPER))
                    .hover(c(tone::OUTLINE))
                    .cursor(Cursor::Pointer)
                    .center()
                    .child(label("测试连接", 13., LIGHT))
                    .on_press(|s: &mut Studio, tx: &mut Tx| {
                        s.apply_connection(SettingsAction::Test, tx)
                    }),
            )
            .child(
                primary("cfg-save", "保存服务", "check", 132., |s, tx| {
                    s.apply_connection(SettingsAction::Save, tx)
                })
                .absolute(end - 132., y + 3.),
            );
    }
    let mut list = el()
        .size(side, height)
        .absolute(x, y + 58.)
        .radius(15.)
        .fill(c(tone::PANEL))
        .border(1., c(LINE));
    let count = reg.profiles().len();
    let visible = ((height - 161.) / 63.).floor().max(2.) as usize;
    let top = s.gen_ui.top.min(count.saturating_sub(visible));
    list = list.child(label(format!("已连接的服务  ·  {count}"), 13., QUIET).absolute(14., 16.));
    if !managed {
        list = list.child(choice_new(side - 24.).absolute(12., 47.));
    }
    if count == 0 {
        list = list
            .child(label("尚未配置服务", 14., LIGHT).absolute(17., 122.))
            .child(label("离线编辑和播放可照常使用", 12., QUIET).absolute(17., 149.));
    }
    for (i, service) in reg.profiles().iter().skip(top).take(visible).enumerate() {
        let id = service.id.clone();
        let selected = editor.profile.id == id;
        list = list.child(
            el().key(format!("service-entry-{i}"))
                .label(service.name.clone())
                .button_role()
                .absolute(10., 99. + i as f32 * 63.)
                .size(side - 20., 57.)
                .radius(11.)
                .fill(c(if selected {
                    tone::ACCENT_SOFT
                } else {
                    tone::PANEL
                }))
                .hover(c(tone::ROW.hover))
                .cursor(Cursor::Pointer)
                .child(
                    label(
                        &service.name,
                        14.,
                        if selected { tone::BLUE } else { LIGHT },
                    )
                    .size(side - 55., 21.)
                    .absolute(12., 7.)
                    .truncate(),
                )
                .child(
                    label(
                        if service.enabled {
                            service.driver.label()
                        } else {
                            "已停用"
                        },
                        12.,
                        QUIET,
                    )
                    .absolute(12., 31.),
                )
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.edit_service(id.clone());
                    tx.instant();
                }),
        );
    }
    if count > visible {
        list = list
            .child(
                icon("cfg-prev", "left", "前一页", false, move |s, _| {
                    s.gen_ui.top = top.saturating_sub(visible)
                })
                .absolute(10., height - 44.),
            )
            .child(
                icon("cfg-next", "right", "后一页", false, move |s, _| {
                    s.gen_ui.top = (top + visible).min(count - visible)
                })
                .absolute(49., height - 44.),
            );
    }
    let mut form = el()
        .absolute(x + side + 16., y + 58.)
        .size(body, height)
        .radius(16.)
        .fill(c(tone::PANEL))
        .border(1., c(LINE));
    for (i, title) in ["连接与能力", "接口映射", "请求参数"]
        .into_iter()
        .enumerate()
    {
        form = form.child(
            chip(
                &format!("cfg-tab-{i}"),
                title,
                104.,
                editor.tab == i,
                move |s| change(s).tab = i,
            )
            .absolute(21. + i as f32 * 111., 13.),
        );
    }
    if editor.existing && !managed {
        form = form.child(
            el().key("cfg-delete")
                .label("删除服务")
                .button_role()
                .absolute(body - 113., 11.)
                .size(94., 32.)
                .radius(9.)
                .center()
                .cursor(Cursor::Pointer)
                .hover(c(tone::DANGER_BG))
                .child(label(
                    if editor.deleting {
                        "确认删除"
                    } else {
                        "删除服务"
                    },
                    13.,
                    tone::DANGER,
                ))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.apply_connection(SettingsAction::Remove, tx)
                }),
        );
    }
    form = match editor.tab {
        1 => protocol(editor, inner, room, form),
        2 => defaults(editor, inner, room, form),
        _ => basics(editor, inner, room, form),
    };
    let status = reg.issue.as_deref().unwrap_or(&editor.status);
    let note = if !status.is_empty() {
        status.into()
    } else if reg.managed {
        "由服务配置文件管理，修改后重新启动拍嗒。".to_owned()
    } else if editor.existing {
        format!("服务 ID   {}", editor.profile.id)
    } else {
        "支持连接已有服务。拍嗒不会下载模型或启动推理进程。".into()
    };
    if managed {
        form = form.child(
            el().absolute(0., 50.)
                .size(body, height - 50.)
                .hit()
                .fill(c(tone::SHADE).alpha(0.22)),
        );
    }
    form = form.child(
        label(
            note,
            12.,
            if status.is_empty() {
                QUIET
            } else {
                tone::WARNING
            },
        )
        .size(inner, 25.)
        .truncate()
        .absolute(21., height - 32.),
    );
    page = page.child(list).child(form);
    if s.gen_ui.saving.is_some() {
        page = page.child(
            el().absolute(0., 0.)
                .size(w, h)
                .hit()
                .center()
                .fill(c(tone::SHADE).alpha(0.46))
                .child(label("正在处理服务设置…", 15., tone::BLUE)),
        );
    }
    page
}
fn choice_new(w: f32) -> El {
    row()
        .key("cfg-new")
        .label("新建服务")
        .button_role()
        .center()
        .size(w, 37.)
        .gap(8.)
        .fill(c(tone::PAPER))
        .border(1., c(tone::EDGE_STRONG))
        .radius(10.)
        .hover(c(tone::ROW.hover))
        .cursor(Cursor::Pointer)
        .child(glyph("plus", 15., tone::BLUE))
        .child(label("新建服务", 13., tone::BLUE))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            s.gen_ui.editor = Some(Form::blank());
            tx.instant();
        })
}
