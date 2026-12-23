//! Split provider settings panes reused by both the standalone dialog
//! (`!shell.enabled` / review fallback) and the 3-column Settings modal.
mod editor_basic;
mod editor_models;
mod editor_protocol;
mod hints;
mod list_col;
mod presets;

use super::{SettingsAction, Studio, widgets};
use paida_ui::{controls::ButtonExt, paint::*, tokens::*};
use rune::{Cursor, El, Tx, el};

fn editor_card(s: &Studio, w: f32, h: f32, managed: bool) -> El {
    let editor = s.gen_ui.editor.as_ref().unwrap();
    let reg = &s.session.services;
    let inner = w - 36.;
    let room = h - 42.;
    let mut form = el()
        .size(w, h)
        .radius(radius::TILE)
        .fill(c(PANEL))
        .border(space::HAIR, c(EDGE));

    for (i, tab_name) in ["连接与鉴权", "模型与能力", "接口与高级"]
        .into_iter()
        .enumerate()
    {
        form = form.child(
            widgets::chip(
                &format!("cfg-tab-{i}"),
                tab_name,
                98.,
                editor.tab == i,
                move |s| {
                    if let Some(f) = s.gen_ui.editor.as_mut() {
                        f.tab = i;
                    }
                },
            )
            .absolute(18. + i as f32 * 104., 11.),
        );
    }
    if editor.existing && !managed {
        form = form.child(
            el().key("cfg-delete")
                .label("删除服务")
                .button_role()
                .absolute(w - 108., 11.)
                .size(90., 32.)
                .radius(radius::ELEMENT)
                .center()
                .cursor(Cursor::Pointer)
                .hover(c(DANGER_BG))
                .child(label(
                    if editor.deleting {
                        "确认删除"
                    } else {
                        "删除服务"
                    },
                    font::BODY,
                    DANGER,
                ))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.apply_connection(SettingsAction::Remove, tx);
                }),
        );
    }

    form = match editor.tab {
        1 => editor_models::render(editor, inner, room, form),
        2 => editor_protocol::render(editor, inner, room, form),
        _ => editor_basic::render(editor, inner, room, form),
    };

    if managed {
        form = form.child(
            el().absolute(0., 48.)
                .size(w, h - 48.)
                .hit()
                .fill(c(SHADE).alpha(0.22)),
        );
    }

    let status = reg.issue.as_deref().unwrap_or(&editor.status);
    let note = if !status.is_empty() {
        status.to_owned()
    } else if reg.managed {
        "由服务配置文件管理，修改后重启拍嗒。".to_owned()
    } else if editor.existing {
        format!("服务 ID  {}  ·  仅本机保存，不随项目分享", editor.profile.id)
    } else {
        "仅连接外部服务，拍嗒不下载模型或启动推理进程。".into()
    };
    form.child(
        label(
            note,
            font::CAPTION,
            if status.is_empty() { LESS } else { WARNING },
        )
        .size(inner, 22.)
        .truncate()
        .absolute(18., h - 28.),
    )
}

/// Embedded middle + right columns for `shell/preferences.rs` Settings modal.
pub(in crate::studio) fn providers_pane(s: &Studio, w: f32, h: f32) -> El {
    let reg = &s.session.services;
    let managed = reg.managed || reg.issue.is_some();
    let list_w = (w * 0.29).clamp(184., 254.);
    let body_w = (w - list_w - 44.).max(260.);
    let body_h = (h - 114.).max(300.);
    let mut pane = el()
        .key("providers-settings-pane")
        .size(w, h)
        .child(title("模型供应商", font::TITLE, 16., 22.))
        .child(
            label(
                if managed {
                    "部署配置 · 只读"
                } else {
                    "本机配置 / 绝不写入项目 JSON 或 MCP"
                },
                font::CAPTION,
                LESS,
            )
            .absolute(124., 27.),
        );
    if !managed {
        pane = pane
            .child(
                widgets::secondary("cfg-test", "测试连接", 96., 34., |s, tx| {
                    s.apply_connection(SettingsAction::Test, tx);
                })
                .absolute(w - 284., 18.),
            )
            .child(
                widgets::primary("cfg-save", "保存配置", "check", 122., |s, tx| {
                    s.apply_connection(SettingsAction::Save, tx);
                })
                .absolute(w - 180., 17.),
            );
    }
    pane = pane.child(list_col::render(s, list_w, body_h, managed).absolute(16., 66.));
    if s.gen_ui.editor.is_some() {
        pane = pane.child(editor_card(s, body_w, body_h, managed).absolute(list_w + 28., 66.));
    }
    if s.gen_ui.preset_menu {
        pane = pane.child(presets::overlay(s, w, h, list_w - 20., 140.));
    }
    if s.gen_ui.saving.is_some() {
        pane = pane.child(
            el().absolute(0., 0.)
                .size(w, h)
                .hit()
                .center()
                .fill(c(SHADE).alpha(0.42))
                .child(label("正在处理服务设置…", font::CONTROL, BLUE)),
        );
    }
    pane
}

/// Standalone full-window provider editor used by `Studio::demo()` and review return.
pub(in crate::studio) fn settings_view(s: &Studio, w: f32, h: f32) -> El {
    let reg = &s.session.services;
    let managed = reg.managed || reg.issue.is_some();
    let width = (w - 32.).min(1136.);
    let outer = (h - 20.).min(821.);
    let x = (w - width) * 0.5;
    let y = (h - outer) * 0.5;
    let title_row = s.shell.enabled && y < metrics::TITLE_BAR;
    let sx = if title_row { x.max(92.) } else { x };
    let end = if title_row {
        (x + width).min(w - 148.)
    } else {
        x + width
    };
    let side = (width * 0.24).clamp(186., 254.);
    let body = width - side - 14.;
    let height = outer - 56.;
    let mut page = el().key("service-settings").size(w, h).fill(c(BG));
    page = page
        .child(
            widgets::chip(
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
        .child(label("生成服务", font::TITLE, INK).absolute(sx + 112., y + 9.))
        .child(
            label(
                if end - sx < 632. {
                    ""
                } else if managed {
                    "部署配置  ·  只读"
                } else {
                    "设备设置  /  不随项目分享"
                },
                font::CAPTION,
                LESS,
            )
            .absolute(sx + 212., y + 14.),
        );
    if !managed {
        page = page
            .child(
                widgets::secondary("cfg-test", "测试连接", 102., 36., |s, tx| {
                    s.apply_connection(SettingsAction::Test, tx);
                })
                .absolute(end - 242., y + 4.),
            )
            .child(
                widgets::primary("cfg-save", "保存服务", "check", 132., |s, tx| {
                    s.apply_connection(SettingsAction::Save, tx);
                })
                .absolute(end - 132., y + 3.),
            );
    }
    page = page
        .child(list_col::render(s, side, height, managed).absolute(x, y + 54.))
        .child(editor_card(s, body, height, managed).absolute(x + side + 14., y + 54.));
    if s.gen_ui.preset_menu {
        page = page.child(presets::overlay(s, w, h, x + side - 20., y + 140.));
    }
    if s.gen_ui.saving.is_some() {
        page = page.child(
            el().absolute(0., 0.)
                .size(w, h)
                .hit()
                .center()
                .fill(c(SHADE).alpha(0.46))
                .child(label("正在处理服务设置…", font::CONTROL, BLUE)),
        );
    }
    page
}
