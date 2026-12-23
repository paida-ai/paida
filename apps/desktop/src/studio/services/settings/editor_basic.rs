//! Vertical provider editor fields styled after Reference Screenshot 1:
//! Base URL -> API 格式 dropdown (incl. Plugin) -> API Key + inline auth mode &
//! header quick selector -> optional inline name & default capabilities.
use super::super::{Auth, Field, Form, Studio, widgets};
use super::hints;
use paida_feature_settings::{AUTH_HEADER_PRESETS, validate_auth_header};
use paida_generation::{Capability, Credential, Driver};
use paida_ui::{appearance::Elevation, controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, TextEdit, TextStyle, Tx, col, el, row, secret_input, text_input};

fn change(s: &mut Studio) -> &mut Form {
    s.gen_ui.editor.as_mut().expect("service editor open")
}

pub(super) fn driver_display(d: Driver) -> &'static str {
    match d {
        Driver::Openai => "OpenAI 兼容 (/chat, /images, /videos)",
        Driver::Custom => "自定义 HTTP 映射",
        Driver::Comfyui => "ComfyUI API 工作流",
        Driver::Tela => "Tela 服务",
        Driver::Plugin => "脚本插件 (受限 JS)",
    }
}

pub(super) fn render(f: &Form, w: f32, input_h: f32, compact: bool) -> El {
    let field_gap = if compact { 10. } else { 14. };
    let mut stack = col()
        .key("cfg-basic-section")
        .w(w)
        .shrink_by(0.)
        .gap(field_gap);

    // 1. Base URL
    let mut url_block = col()
        .key("cfg-url-block")
        .w(w)
        .shrink_by(0.)
        .gap(if compact { 4. } else { 6. })
        .child(widgets::settings_input(
            "cfg-address".into(),
            &f.fields[Field::Address as usize],
            "Base URL",
            match f.active_protocol() {
                Some(paida_generation::chat::ChatProtocol::AnthropicMessages) => {
                    "https://api.anthropic.com（或自定义前缀）"
                }
                _ => "https://api.example.com/v1（支持自定义前缀）",
            },
            w,
            input_h,
            |s| {
                s.gen_ui
                    .editor
                    .as_mut()
                    .map(|v| &mut v.fields[Field::Address as usize])
            },
        ));
    if let Some(banner) = hints::endpoint_banner(
        f.profile.driver,
        f.value(Field::Address),
        f.active_protocol(),
        w,
    ) {
        url_block = url_block.child(banner.key("cfg-endpoint-banner"));
    }
    stack = stack.child(url_block);

    // 2. API 格式 dropdown button
    let dropdown = row()
        .key("cfg-driver-select")
        .label(format!("API 格式：{}", driver_display(f.profile.driver)))
        .button_role()
        .size(w, input_h)
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .fill(c(PANEL))
        .border(
            space::HAIR,
            c(if f.driver_menu { EDGE_STRONG } else { EDGE }),
        )
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .px(11.)
        .items_center()
        .cursor(Cursor::Pointer)
        .child(
            caption(
                driver_display(f.profile.driver),
                font::BODY,
                font::NORMAL,
                INK,
            )
            .size((w - 44.).max(40.), 18.)
            .truncate(),
        )
        .child(el().grow(1.))
        .child(icon(if f.driver_menu { "up" } else { "drop" }, 14., MUTED))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            s.gen_ui.preset_menu = false;
            if let Some(edit) = s.gen_ui.editor.as_mut() {
                edit.driver_menu = !edit.driver_menu;
                edit.overflow_menu = false;
            }
            tx.instant();
        });
    stack = stack.child(
        col()
            .key("cfg-driver-block")
            .w(w)
            .shrink_by(0.)
            .gap(if compact { 4. } else { 6. })
            .child(label("API 格式", font::CAPTION, LESS).h(16.))
            .child(dropdown),
    );

    // 3. API Key + right-aligned auth mode & compact header quick selector
    let mut auth_links = row().key("cfg-auth-modes").gap(4.).items_center();
    for (i, (mode, name)) in [
        (Auth::Password, "密钥"),
        (Auth::Environment, "变量"),
        (Auth::File, "文件"),
        (Auth::None, "无"),
    ]
    .into_iter()
    .enumerate()
    {
        let active = f.auth == mode;
        auth_links = auth_links.child(
            el().key(format!("auth-{i}"))
                .label(format!("鉴权方式：{name}"))
                .button_role()
                .a11y_selected(active)
                .size(34., 20.)
                .shrink_by(0.)
                .radius(radius::SMALL)
                .fill(c(if active { RAIL_ACTIVE } else { PANEL }))
                .hover(c(ROW.hover))
                .cursor(Cursor::Pointer)
                .center()
                .child(caption(
                    name,
                    font::DETAIL,
                    if active { font::MEDIUM } else { font::NORMAL },
                    if active { INK } else { MUTED },
                ))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    let edit = change(s);
                    edit.auth = mode;
                    edit.password.clear_and_hide();
                    edit.fields[Field::Key as usize] = TextEdit::new("");
                    tx.instant();
                }),
        );
    }

    let show_hdr_inline = f.auth != Auth::None && w >= 470. && !compact;
    let show_badge_inline =
        f.existing && !matches!(f.auth, Auth::None) && w >= 420. && !show_hdr_inline;
    let mut key_header = row()
        .key("cfg-key-header")
        .w(w)
        .h(20.)
        .shrink_by(0.)
        .items_center()
        .gap(6.)
        .child(label("API Key", font::CAPTION, LESS));
    if show_badge_inline {
        key_header = key_header.child(hints::credential_badge(f.cred_status).key("cfg-cred-badge"));
    }
    if show_hdr_inline {
        let mut hdr_quick = row().key("cfg-hdr-inline").gap(3.).items_center();
        for (i, &(_, hdr, disp)) in AUTH_HEADER_PRESETS.iter().enumerate() {
            let on = f.value(Field::AuthHeader).eq_ignore_ascii_case(hdr);
            let pill_w = if i == 0 { 46. } else { 58. };
            hdr_quick = hdr_quick.child(
                el().key(format!("cfg-hdr-quick-{i}"))
                    .label(format!("请求头：{hdr}"))
                    .button_role()
                    .a11y_selected(on)
                    .size(pill_w, 19.)
                    .shrink_by(0.)
                    .radius(radius::SMALL)
                    .fill(c(if on { RAIL_ACTIVE } else { CARD }))
                    .border(space::HAIR, c(if on { EDGE_STRONG } else { EDGE_SOFT }))
                    .hover(c(ROW.hover))
                    .cursor(Cursor::Pointer)
                    .center()
                    .child(caption(
                        disp,
                        font::DETAIL,
                        if on { font::MEDIUM } else { font::NORMAL },
                        if on { INK } else { MUTED },
                    ))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        change(s).set_auth_header(hdr);
                        tx.instant();
                    }),
            );
        }
        if f.is_custom_auth_header() {
            let ok = validate_auth_header(f.value(Field::AuthHeader)).is_ok();
            hdr_quick = hdr_quick.child(
                caption(
                    f.value(Field::AuthHeader),
                    font::DETAIL,
                    font::MEDIUM,
                    if ok { INK } else { WARNING },
                )
                .truncate(),
            );
        }
        key_header = key_header.child(hdr_quick);
    }
    key_header = key_header.child(el().grow(1.)).child(auth_links);

    let key_input = match f.auth {
        Auth::None => row()
            .key("cfg-secret")
            .size(w, input_h)
            .shrink_by(0.)
            .radius(radius::ELEMENT)
            .fill(c(INPUT))
            .border(space::HAIR, c(EDGE_SOFT))
            .px(11.)
            .items_center()
            .child(label("不发送身份凭据", font::BODY, MUTED)),
        Auth::Password => {
            let revealed = f.password.is_revealed();
            let hint_txt = if matches!(f.profile.credential, Some(Credential::Keychain(_))) {
                "留空则保留原密钥"
            } else {
                "输入服务 API Key（仅存系统凭据管理器）"
            };
            let tip = if revealed {
                "隐藏密钥"
            } else {
                "显示密钥"
            };
            let eye = paida_ui::hint::<Studio>(
                el().key("cfg-secret-toggle")
                    .label(tip)
                    .button_role()
                    .size(30., (input_h - 6.).max(24.))
                    .radius(radius::SMALL)
                    .hover(c(ROW.hover))
                    .cursor(Cursor::Pointer)
                    .center()
                    .child(icon("eye", 15., if revealed { BLUE } else { MUTED }))
                    .on_press(|s: &mut Studio, tx: &mut Tx| {
                        change(s).password.toggle_visibility();
                        tx.instant();
                    }),
                "cfg-secret-toggle",
                tip,
            );
            row()
                .key("cfg-secret-wrap")
                .size(w, input_h)
                .shrink_by(0.)
                .pl(11.)
                .pr(4.)
                .gap(4.)
                .items_center()
                .fill(c(PANEL))
                .border(
                    space::HAIR,
                    c(if f.password.is_focused() {
                        FIELD.focus
                    } else {
                        EDGE
                    }),
                )
                .radius(radius::ELEMENT)
                .child(
                    secret_input(&f.password, TextStyle::new(font::BODY, font::NORMAL))
                        .key("cfg-secret")
                        .label("API Key")
                        .on_secret_edit_opt(|s: &mut Studio| {
                            s.gen_ui.editor.as_mut().map(|v| &mut v.password)
                        })
                        .color(c(INK))
                        .placeholder(hint_txt, c(PLACEHOLDER))
                        .caret(c(BLUE), c(SELECTION))
                        .size((w - 50.).max(40.), 19.),
                )
                .child(eye)
        }
        Auth::Environment | Auth::File => {
            let hint_txt = if f.auth == Auth::Environment {
                "环境变量名，如 PAIDA_STUDIO_KEY"
            } else {
                "仅在本机读取的密钥文件绝对路径"
            };
            row()
                .key("cfg-secret-ref-wrap")
                .size(w, input_h)
                .shrink_by(0.)
                .px(11.)
                .items_center()
                .fill(c(PANEL))
                .border(
                    space::HAIR,
                    c(if f.fields[Field::Key as usize].focused {
                        FIELD.focus
                    } else {
                        EDGE
                    }),
                )
                .radius(radius::ELEMENT)
                .child(
                    text_input(
                        &f.fields[Field::Key as usize],
                        TextStyle::new(font::BODY, font::NORMAL),
                    )
                    .key("cfg-secret")
                    .label(if f.auth == Auth::Environment {
                        "密钥环境变量名"
                    } else {
                        "密钥文件路径"
                    })
                    .on_edit_opt(|s: &mut Studio| {
                        s.gen_ui
                            .editor
                            .as_mut()
                            .map(|v| &mut v.fields[Field::Key as usize])
                    })
                    .single_line()
                    .color(c(INK))
                    .placeholder(hint_txt, c(PLACEHOLDER))
                    .caret(c(BLUE), c(SELECTION))
                    .size((w - 22.).max(40.), 19.),
                )
        }
    };
    let mut key_block = col()
        .key("cfg-key-block")
        .w(w)
        .shrink_by(0.)
        .gap(if compact { 4. } else { 6. })
        .child(key_header)
        .child(key_input);
    if f.existing && !matches!(f.auth, Auth::None) && !show_badge_inline && !compact {
        key_block = key_block.child(
            row()
                .key("cfg-cred-row")
                .child(hints::credential_badge(f.cred_status)),
        );
    }
    stack = stack.child(key_block);

    // 4. Inline provider name & default capabilities section (open for new providers or via `···`)
    if f.editing_meta {
        let meta_pad = if compact { 8. } else { 12. };
        let meta_gap = if compact { 6. } else { 10. };
        let mut meta = col()
            .key("cfg-meta-section")
            .w(w)
            .shrink_by(0.)
            .radius(radius::CONTROL)
            .fill(c(INPUT))
            .border(space::HAIR, c(EDGE_SOFT))
            .padding(meta_pad)
            .gap(meta_gap);
        let inner = (w - meta_pad * 2.).max(120.);
        let field_w = ((inner - 10.) * 0.5).max(50.);
        meta = meta
            .child(
                row()
                    .key("cfg-meta-header")
                    .w(inner)
                    .shrink_by(0.)
                    .items_center()
                    .child(caption("名称与默认能力", font::CAPTION, font::MEDIUM, INK))
                    .child(el().grow(1.))
                    .child(
                        el().key("cfg-meta-close")
                            .label("收起名称与能力")
                            .button_role()
                            .size(44., 20.)
                            .radius(radius::SMALL)
                            .hover(c(ROW.hover))
                            .cursor(Cursor::Pointer)
                            .center()
                            .child(label("收起", font::DETAIL, LESS))
                            .on_press(|s: &mut Studio, tx: &mut Tx| {
                                change(s).editing_meta = false;
                                tx.instant();
                            }),
                    ),
            )
            .child(
                row()
                    .key("cfg-meta-fields")
                    .w(inner)
                    .shrink_by(0.)
                    .gap(10.)
                    .child(widgets::settings_input(
                        "cfg-name".into(),
                        &f.fields[Field::Name as usize],
                        "服务名称",
                        "例如，工作室生图",
                        field_w,
                        if compact { 28. } else { 32. },
                        |s| {
                            s.gen_ui
                                .editor
                                .as_mut()
                                .map(|v| &mut v.fields[Field::Name as usize])
                        },
                    ))
                    .child(widgets::settings_input(
                        "cfg-model".into(),
                        &f.fields[Field::Model as usize],
                        "默认模型 ID",
                        match f.profile.driver {
                            Driver::Tela => "可留空，沿用 Tela",
                            Driver::Comfyui => "可留空，工作流选定",
                            Driver::Plugin => "可留空，按模型列表选择",
                            Driver::Openai | Driver::Custom => "默认模型标识",
                        },
                        field_w,
                        if compact { 28. } else { 32. },
                        |s| {
                            s.gen_ui
                                .editor
                                .as_mut()
                                .map(|v| &mut v.fields[Field::Model as usize])
                        },
                    )),
            );
        if !compact {
            meta = meta.child(label(
                "开放能力（混合能力请在下方「模型列表」逐个声明）",
                font::DETAIL,
                MUTED,
            ));
        }
        let cols = if inner >= 300. { 4 } else { 2 };
        let cw = ((inner - (cols - 1) as f32 * 6.) / cols as f32).max(52.);
        let cap_h = if compact { 22. } else { 26. };
        let mut grid = col()
            .key("cfg-cap-grid")
            .w(inner)
            .shrink_by(0.)
            .gap(if compact { 4. } else { 6. });
        let mut r = 0;
        while r * cols < Capability::ALL.len() {
            let mut line = row()
                .key(format!("cfg-cap-row-{r}"))
                .w(inner)
                .shrink_by(0.)
                .gap(6.);
            for c_idx in 0..cols {
                let i = r * cols + c_idx;
                if let Some(&capa) = Capability::ALL.get(i) {
                    let on = f.profile.capabilities.contains(&capa);
                    line = line.child(
                        el().key(format!("cap-{i}"))
                            .label(capa.label())
                            .button_role()
                            .a11y_selected(on)
                            .size(cw, cap_h)
                            .shrink_by(0.)
                            .radius(radius::SMALL)
                            .fill(c(if on { RAIL_ACTIVE } else { PANEL }))
                            .border(space::HAIR, c(if on { EDGE_STRONG } else { EDGE_SOFT }))
                            .hover(c(ROW.hover))
                            .cursor(Cursor::Pointer)
                            .center()
                            .child(
                                caption(
                                    capa.label(),
                                    font::DETAIL,
                                    if on { font::MEDIUM } else { font::NORMAL },
                                    if on { INK } else { LESS },
                                )
                                .truncate(),
                            )
                            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                                let list = &mut change(s).profile.capabilities;
                                if list.contains(&capa) {
                                    list.retain(|c| *c != capa);
                                } else {
                                    list.push(capa);
                                }
                                tx.instant();
                            }),
                    );
                }
            }
            grid = grid.child(line);
            r += 1;
        }
        meta = meta.child(grid);
        stack = stack.child(meta);
    }

    stack
}

/// Floating driver selector menu rendered on top of the settings view.
pub(super) fn driver_menu_overlay(
    f: &Form,
    win_w: f32,
    win_h: f32,
    anchor_x: f32,
    anchor_y: f32,
    menu_w: f32,
) -> El {
    let mw = menu_w.clamp(220., (win_w - 32.).max(220.));
    let mh = 5. * 36. + 12.;
    let mx = anchor_x.clamp(12., (win_w - mw - 12.).max(12.));
    let my = anchor_y.clamp(12., (win_h - mh - 12.).max(12.));
    let mut panel = col()
        .key("driver-menu")
        .role("menu")
        .label("选择 API 格式")
        .size(mw, mh)
        .absolute(mx, my)
        .padding(6.)
        .gap(2.)
        .radius(radius::MENU)
        .fill(c(MENU))
        .border(space::HAIR, c(OUTLINE))
        .elevation(POPOVER_SHADOW);
    for (i, driver) in [
        Driver::Openai,
        Driver::Custom,
        Driver::Comfyui,
        Driver::Tela,
        Driver::Plugin,
    ]
    .into_iter()
    .enumerate()
    {
        let active = f.profile.driver == driver;
        panel = panel.child(
            row()
                .key(format!("driver-{i}"))
                .label(driver_display(driver))
                .button_role()
                .a11y_selected(active)
                .size(mw - 12., 34.)
                .shrink_by(0.)
                .radius(radius::ELEMENT)
                .fill(c(if active { RAIL_ACTIVE } else { MENU }))
                .hover(c(ROW.hover))
                .press(c(ROW.pressed))
                .px(10.)
                .items_center()
                .cursor(Cursor::Pointer)
                .child(
                    caption(
                        driver_display(driver),
                        font::BODY,
                        if active { font::MEDIUM } else { font::NORMAL },
                        if active { INK } else { SECONDARY },
                    )
                    .truncate(),
                )
                .child(el().grow(1.))
                .child(if active {
                    icon("check", 14., INK)
                } else {
                    el().size(14., 14.)
                })
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    let edit = change(s);
                    edit.switch(driver);
                    edit.driver_menu = false;
                    tx.instant();
                }),
        );
    }
    el().size(win_w, win_h)
        .absolute(0., 0.)
        .child(
            el().size(win_w, win_h)
                .absolute(0., 0.)
                .fill(c(SCRIM).alpha(0.01))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    if let Some(edit) = s.gen_ui.editor.as_mut() {
                        edit.driver_menu = false;
                    }
                    tx.instant();
                }),
        )
        .child(panel)
}
