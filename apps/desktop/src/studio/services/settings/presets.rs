//! Static media presets, chat presets, and explicit JS plugin import entry.
//! Zero credentials, zero network calls, zero automatic script execution.
use super::super::{Form, Studio, widgets};
use paida_feature_settings::CHAT_PRESETS;
use paida_generation::PROVIDER_PRESETS;
use paida_ui::{appearance::Elevation, controls::ButtonExt, paint::*, tokens::*};
use rune::{Cursor, El, Tx, col, el, row};

pub(super) fn overlay(_s: &Studio, w: f32, h: f32, anchor_x: f32, anchor_y: f32) -> El {
    let pw = 376_f32.min(w - 32.);
    let ph = 496_f32.min(h - 32.);
    let px = anchor_x.clamp(16., (w - pw - 16.).max(16.));
    let py = anchor_y.clamp(16., (h - ph - 16.).max(16.));
    let inner = pw - 24.;
    let cw = (inner - 8.) * 0.5;
    let scroll_h = (ph - 62.).max(120.);

    let mut scroll = col()
        .key("preset-picker-scroll")
        .size(inner, scroll_h)
        .absolute(12., 54.)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.)
        .gap(8.);

    // 1. Chat presets (`paida-feature-settings::CHAT_PRESETS`)
    scroll = scroll.child(
        label("对话模型预设", font::DETAIL, MUTED)
            .h(16.)
            .shrink_by(0.),
    );
    let mut r = 0;
    while r * 2 < CHAT_PRESETS.len() {
        let mut line = row().w(inner).shrink_by(0.).gap(8.);
        for ci in 0..2 {
            if let Some(preset) = CHAT_PRESETS.get(r * 2 + ci) {
                let id = preset.id;
                line = line.child(
                    el().key(format!("cfg-add-chat-preset-{id}"))
                        .label(preset.name.to_owned())
                        .button_role()
                        .size(cw, 44.)
                        .shrink_by(0.)
                        .radius(radius::ELEMENT)
                        .fill(c(PANEL))
                        .border(space::HAIR, c(EDGE_SOFT))
                        .hover(c(ROW.hover))
                        .press(c(ROW.pressed))
                        .cursor(Cursor::Pointer)
                        .child(
                            caption(preset.name, font::BODY, font::MEDIUM, INK)
                                .truncate()
                                .size(cw - 16., 18.)
                                .absolute(9., 6.),
                        )
                        .child(
                            label(preset.protocol.label(), font::DETAIL, MUTED)
                                .truncate()
                                .size(cw - 16., 14.)
                                .absolute(9., 24.),
                        )
                        .on_press(move |s: &mut Studio, tx: &mut Tx| {
                            s.gen_ui.editor = Some(Form::from_chat_preset(id));
                            s.gen_ui.preset_menu = false;
                            tx.instant();
                        }),
                );
            }
        }
        scroll = scroll.child(line);
        r += 1;
    }

    // 2. Existing 11 media generation presets (keys preserved for tests)
    scroll = scroll.child(
        label("图像与视频预设", font::DETAIL, MUTED)
            .h(18.)
            .pt(4.)
            .shrink_by(0.),
    );
    let mut mr = 0;
    while mr * 2 < PROVIDER_PRESETS.len() {
        let mut line = row().w(inner).shrink_by(0.).gap(8.);
        for ci in 0..2 {
            if let Some(preset) = PROVIDER_PRESETS.get(mr * 2 + ci) {
                let id = preset.id;
                line = line.child(
                    el().key(format!("cfg-add-preset-{id}"))
                        .label(preset.name.to_owned())
                        .button_role()
                        .size(cw, 44.)
                        .shrink_by(0.)
                        .radius(radius::ELEMENT)
                        .fill(c(PANEL))
                        .border(space::HAIR, c(EDGE_SOFT))
                        .hover(c(ROW.hover))
                        .press(c(ROW.pressed))
                        .cursor(Cursor::Pointer)
                        .child(
                            caption(preset.name, font::BODY, font::MEDIUM, INK)
                                .truncate()
                                .size(cw - 16., 18.)
                                .absolute(9., 6.),
                        )
                        .child(
                            label(preset.driver.label(), font::DETAIL, MUTED)
                                .truncate()
                                .size(cw - 16., 14.)
                                .absolute(9., 24.),
                        )
                        .on_press(move |s: &mut Studio, tx: &mut Tx| {
                            s.gen_ui.editor = Some(Form::from_preset(id));
                            s.gen_ui.preset_menu = false;
                            tx.instant();
                        }),
                );
            }
        }
        scroll = scroll.child(line);
        mr += 1;
    }

    // 3. Explicit restricted JS plugin import + blank custom provider
    scroll = scroll
        .child(widgets::soft_btn(
            "cfg-import-plugin-new",
            "导入受限 JS 插件…",
            Some("import"),
            inner,
            34.,
            |s, tx| s.import_plugin_script(false, tx),
        ))
        .child(widgets::soft_btn(
            "cfg-add-blank",
            "空白自定义服务",
            Some("add"),
            inner,
            34.,
            |s, _| {
                s.gen_ui.editor = Some(Form::blank());
                s.gen_ui.preset_menu = false;
            },
        ));

    let panel = el()
        .key("preset-picker")
        .role("dialog")
        .label("选择供应商预设")
        .size(pw, ph)
        .absolute(px, py)
        .radius(radius::MENU)
        .fill(c(MENU))
        .border(space::HAIR, c(OUTLINE))
        .elevation(POPOVER_SHADOW)
        .child(title("添加供应商", font::CONTROL, 16., 12.))
        .child(
            widgets::icon_btn(
                "preset-close",
                "close",
                "关闭预设菜单",
                false,
                |s, _| {
                    s.gen_ui.preset_menu = false;
                },
            )
            .absolute(pw - 40., 6.),
        )
        .child(label("仅预填接口地址与建议能力，不含密钥", font::DETAIL, LESS).absolute(16., 33.))
        .child(scroll);

    el().size(w, h)
        .absolute(0., 0.)
        .child(
            el().size(w, h)
                .absolute(0., 0.)
                .fill(c(SCRIM).alpha(0.08))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.gen_ui.preset_menu = false;
                    tx.instant();
                }),
        )
        .child(panel)
}
