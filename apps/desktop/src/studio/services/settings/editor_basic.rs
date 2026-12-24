//! Vertical provider editor fields:
//! Base URL -> API 格式 dropdown -> single API Key password box with reveal/clear.
use super::super::{ApiFormat, Auth, Field, Form, Studio, widgets};
use super::hints;
use paida_generation::{Driver, ProviderKind, chat::ChatProtocol};
use paida_ui::{appearance::Elevation, controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, TextStyle, Tx, col, el, row, secret_input};

const READONLY_TIP: &str = "部署配置为只读，请在配置文件中修改后重启拍嗒";
const LABEL_GAP: f32 = 4.;
const SECRET_H: f32 = 34.;
const CLEAR_BTN_W: f32 = 46.;
const EYE_BTN_W: f32 = 24.;

fn change(s: &mut Studio) -> &mut Form {
    s.gen_ui.editor.as_mut().expect("service editor open")
}

pub(super) fn driver_display(f: &Form) -> &'static str {
    f.api_format().label()
}

fn driver_hint(f: &Form) -> &'static str {
    f.api_format().hint()
}

/// Computes the vertical offset of the bottom edge of `cfg-driver-select` inside `editor_basic`.
pub(super) fn driver_dropdown_y_offset(f: &Form, w: f32, input_h: f32, compact: bool, managed: bool) -> f32 {
    let field_gap = if compact { 8. } else { 12. };
    let addr_err = !managed && f.field_errors.contains_key(&Field::Address);
    let mut url_h = if managed {
        16. + 5. + input_h
    } else {
        16. + LABEL_GAP + input_h
    };
    if addr_err {
        url_h += LABEL_GAP + 16.;
    } else if hints::endpoint_banner(
        f.profile.driver,
        f.value(Field::Address),
        f.active_protocol(),
        w,
    )
    .is_some()
    {
        url_h += LABEL_GAP + 24.;
    }
    url_h + field_gap + 16. + if managed { 5. } else { LABEL_GAP } + input_h + 4.
}

pub(super) fn render(f: &Form, w: f32, input_h: f32, compact: bool, managed: bool) -> El {
    let field_gap = if compact { 8. } else { 12. };
    let mut stack = col()
        .key("cfg-basic-section")
        .w(w)
        .shrink_by(0.)
        .gap(field_gap);

    // 1. Base URL (editable for presets & custom; read-only only when managed)
    let addr_error = f.field_errors.get(&Field::Address).map(String::as_str);
    let mut url_block = col()
        .key("cfg-url-block")
        .w(w)
        .shrink_by(0.)
        .gap(LABEL_GAP);
    if managed {
        url_block = url_block.child(hints::readonly_field_box(
            "cfg-address".into(),
            "Base URL",
            f.value(Field::Address),
            "未配置服务地址",
            w,
            input_h,
            READONLY_TIP,
        ));
    } else {
        url_block = url_block.child(widgets::settings_input_with_error(
            "cfg-address".into(),
            &f.fields[Field::Address as usize],
            "Base URL",
            match (f.domain, f.active_protocol()) {
                (ProviderKind::Text, Some(ChatProtocol::AnthropicMessages)) => {
                    "https://api.anthropic.com（已有 /v1 不重复）"
                }
                (ProviderKind::Text, _) => "https://api.openai.com/v1（支持自定义前缀）",
                (ProviderKind::Media, _) => {
                    "https://api.example.com/v1 或 http://127.0.0.1:8188/api"
                }
            },
            w,
            input_h,
            addr_error,
            |s| {
                s.gen_ui
                    .editor
                    .as_mut()
                    .map(|v| &mut v.fields[Field::Address as usize])
            },
        ));
    }
    if addr_error.is_none()
        && let Some(banner) = hints::endpoint_banner(
            f.profile.driver,
            f.value(Field::Address),
            f.active_protocol(),
            w,
        )
    {
        url_block = url_block.child(banner.key("cfg-endpoint-banner"));
    }
    stack = stack.child(url_block);

    // 2. API 格式 (Text) / 接入方式 (Media) dropdown
    let fmt_field_label = match f.domain {
        ProviderKind::Text => "API 格式",
        ProviderKind::Media => "接入方式",
    };
    if managed {
        stack = stack.child(hints::readonly_field_box(
            "cfg-driver-select".into(),
            fmt_field_label,
            driver_display(f),
            "",
            w,
            input_h,
            READONLY_TIP,
        ));
    } else {
        let d_label = driver_display(f);
        let d_tip = driver_hint(f);
        let dropdown = row()
            .key("cfg-driver-select")
            .label(format!("{fmt_field_label}：{d_label}"))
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
                caption(d_label, font::BODY, font::NORMAL, INK)
                    .size((w - 44.).max(40.), 18.)
                    .truncate(),
            )
            .child(el().grow(1.))
            .child(icon(if f.driver_menu { "up" } else { "drop" }, 14., MUTED))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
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
                .gap(LABEL_GAP)
                .child(label(fmt_field_label, font::CAPTION, LESS).h(16.))
                .child(paida_ui::hint::<Studio>(
                    dropdown,
                    "cfg-driver-select",
                    d_tip,
                )),
        );
    }

    // 3. Single API Key input (no 4-way auth mode tabs)
    stack = stack.child(render_api_key(f, w, managed));
    stack
}

fn render_api_key(f: &Form, w: f32, managed: bool) -> El {
    if managed {
        let shown = match f.auth {
            Auth::None => "不发送身份凭据",
            Auth::Password => "已由部署配置托管凭据",
            Auth::Environment => {
                if f.value(Field::Key).is_empty() {
                    "环境变量引用"
                } else {
                    f.value(Field::Key)
                }
            }
            Auth::File => {
                if f.value(Field::Key).is_empty() {
                    "本机密钥文件引用"
                } else {
                    f.value(Field::Key)
                }
            }
        };
        return hints::readonly_field_box(
            "cfg-secret".into(),
            "API Key",
            shown,
            "",
            w,
            SECRET_H,
            READONLY_TIP,
        );
    }

    let revealed = f.password.is_revealed();
    let key_error = f.field_errors.get(&Field::Key).map(String::as_str);
    let legacy_note = f.legacy_credential_note();
    let show_clear = f.has_any_saved_credential();
    let hint_txt = if f.has_saved_keychain() {
        "已保存密钥（输入新值以替换）"
    } else if legacy_note.is_some() {
        "输入新密钥以改为系统凭据保管"
    } else {
        "留空则不发送身份凭据"
    };
    let border_tone = if key_error.is_some() {
        DANGER
    } else if f.password.is_focused() {
        EDGE_STRONG
    } else {
        EDGE
    };
    let right_w = EYE_BTN_W + 4. + if show_clear { CLEAR_BTN_W + 4. } else { 0. };
    let input_w = (w - 16. - right_w).max(40.);

    let eye_tip = if revealed { "隐藏密钥" } else { "显示密钥" };
    let eye_btn = paida_ui::hint::<Studio>(
        el().key("cfg-secret-toggle")
            .label(eye_tip)
            .button_role()
            .size(EYE_BTN_W, 24.)
            .shrink_by(0.)
            .radius(radius::SMALL)
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .cursor(Cursor::Pointer)
            .center()
            .child(icon(
                if revealed { "eye-off" } else { "eye" },
                14.,
                if revealed { INK } else { LESS },
            ))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                change(s).password.toggle_visibility();
                tx.instant();
            }),
        "cfg-secret-toggle",
        eye_tip,
    );

    let mut wrap = row()
        .key("cfg-secret-wrap")
        .size(w, SECRET_H)
        .shrink_by(0.)
        .pl(11.)
        .pr(5.)
        .gap(4.)
        .items_center()
        .fill(c(PANEL))
        .border(space::HAIR, c(border_tone))
        .radius(radius::ELEMENT)
        .child(
            secret_input(&f.password, TextStyle::new(font::BODY, font::NORMAL))
                .key("cfg-secret")
                .label("API Key")
                .on_secret_edit_opt(|s: &mut Studio| {
                    s.gen_ui.editor.as_mut().map(|v| &mut v.password)
                })
                .on_submit(|s: &mut Studio, tx: &mut Tx| {
                    s.maybe_autosave(tx);
                })
                .color(c(INK))
                .placeholder(hint_txt, c(PLACEHOLDER))
                .caret(c(BLUE), c(SELECTION))
                .size(input_w, 19.),
        );

    if show_clear {
        let clear_btn = paida_ui::hint::<Studio>(
            el().key("cfg-secret-clear")
                .label("清除已保存密钥")
                .button_role()
                .size(CLEAR_BTN_W, 24.)
                .shrink_by(0.)
                .px(7.)
                .radius(radius::SMALL)
                .hover(c(DANGER_BG))
                .press(c(ROW.pressed))
                .cursor(Cursor::Pointer)
                .center()
                .child(caption("清除", font::CAPTION, font::NORMAL, LESS))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    change(s).clear_api_key();
                    s.maybe_autosave(tx);
                    tx.instant();
                }),
            "cfg-secret-clear",
            "清除已保存密钥，改为不发送身份凭据",
        );
        wrap = wrap.child(clear_btn);
    }
    wrap = wrap.child(eye_btn);

    let mut block = col()
        .key("cfg-key-block")
        .w(w)
        .shrink_by(0.)
        .gap(LABEL_GAP)
        .child(label("API Key", font::CAPTION, LESS).h(16.))
        .child(wrap);

    if let Some(err) = key_error {
        block = block.child(
            label(err, font::CAPTION, DANGER)
                .key("cfg-secret-error")
                .size(w, 16.)
                .shrink_by(0.)
                .truncate(),
        );
    } else if let Some(note) = legacy_note {
        block = block.child(
            label(note, font::CAPTION, MUTED)
                .key("cfg-secret-legacy-note")
                .size(w, 16.)
                .shrink_by(0.)
                .truncate(),
        );
    }
    block
}

/// Floating driver selector menu rendered above the settings split card.
pub(super) fn driver_menu_overlay(
    f: &Form,
    win_w: f32,
    win_h: f32,
    anchor_x: f32,
    anchor_y: f32,
    menu_w: f32,
) -> El {
    let options = ApiFormat::options_for(f.domain);
    let mw = menu_w.clamp(280., (win_w - 32.).max(280.));
    let mh = options.len() as f32 * 28. + (options.len().saturating_sub(1)) as f32 * 2. + 8.;
    let mx = anchor_x.clamp(12., (win_w - mw - 12.).max(12.));
    let my = anchor_y.clamp(12., (win_h - mh - 12.).max(12.));
    let menu_label = match f.domain {
        ProviderKind::Text => "选择 API 格式",
        ProviderKind::Media => "选择接入方式",
    };
    let mut panel = col()
        .key("driver-menu")
        .role("menu")
        .label(menu_label)
        .hit()
        .size(mw, mh)
        .absolute(mx, my)
        .padding(4.)
        .gap(2.)
        .radius(radius::ELEMENT)
        .fill(c(MENU))
        .border(space::HAIR, c(OUTLINE))
        .elevation(POPOVER_SHADOW);
    let current = f.api_format();
    for (i, &fmt) in options.iter().enumerate() {
        let active = current == fmt;
        let name = fmt.label();
        let hint_txt = fmt.hint();
        panel = panel.child(
            row()
                .key(format!("driver-{i}"))
                .label(format!("{name}：{hint_txt}"))
                .button_role()
                .a11y_selected(active)
                .size(mw - 8., 28.)
                .shrink_by(0.)
                .radius(radius::SMALL)
                .fill(c(if active { RAIL_ACTIVE } else { MENU }))
                .hover(c(HOVER_SOFT))
                .press(c(ROW.pressed))
                .px(8.)
                .gap(8.)
                .items_center()
                .cursor(Cursor::Pointer)
                .child(
                    caption(
                        name,
                        font::BODY,
                        if active { font::MEDIUM } else { font::NORMAL },
                        if active { INK } else { SECONDARY },
                    )
                    .size((mw - 44.).max(80.), 18.)
                    .truncate(),
                )
                .child(el().grow(1.))
                .child(if active {
                    icon("check", 13., INK)
                } else {
                    el().size(13., 13.).shrink_by(0.)
                })
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    let should_save = {
                        let edit = change(s);
                        edit.switch_format(fmt);
                        edit.driver_menu = false;
                        let d = fmt.driver();
                        !(d == Driver::Comfyui && edit.profile.workflow.is_none())
                            && !(d == Driver::Plugin && edit.profile.plugin.is_none())
                    };
                    if should_save {
                        s.maybe_autosave(tx);
                    }
                    tx.instant();
                }),
        );
    }
    el().size(win_w, win_h)
        .absolute(0., 0.)
        .child(
            el().size(win_w, win_h)
                .absolute(0., 0.)
                .hit()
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