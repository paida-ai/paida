//! Static provider preset picker popover (zero credentials, zero network calls).
use super::super::{Form, Studio, widgets};
use paida_generation::PROVIDER_PRESETS;
use paida_ui::{appearance::Elevation, controls::ButtonExt, paint::*, tokens::*};
use rune::{Cursor, El, Tx, el};

pub(super) fn overlay(_s: &Studio, w: f32, h: f32, anchor_x: f32, anchor_y: f32) -> El {
    let pw = 360_f32.min(w - 40.);
    let ph = 420_f32.min(h - 48.);
    let px = anchor_x.clamp(16., (w - pw - 16.).max(16.));
    let py = anchor_y.clamp(16., (h - ph - 16.).max(16.));
    let mut panel = el()
        .key("preset-picker")
        .role("dialog")
        .label("选择供应商预设")
        .size(pw, ph)
        .absolute(px, py)
        .radius(radius::MENU)
        .fill(c(MENU))
        .border(space::HAIR, c(OUTLINE))
        .elevation(POPOVER_SHADOW)
        .child(title("添加供应商", font::CONTROL, 16., 13.))
        .child(
            widgets::icon_btn("preset-close", "close", "关闭预设菜单", false, |s, _| {
                s.gen_ui.preset_menu = false;
            })
            .absolute(pw - 40., 6.),
        )
        .child(
            label("仅预填接口地址与建议能力，不含密钥", font::DETAIL, LESS)
                .absolute(16., 35.),
        );
    let inner = pw - 24.;
    let cols = 2;
    let cw = (inner - 8.) / cols as f32;
    for (i, preset) in PROVIDER_PRESETS.iter().enumerate() {
        let col = i % cols;
        let row_idx = i / cols;
        let id = preset.id;
        panel = panel.child(
            el().key(format!("cfg-add-preset-{id}"))
                .label(preset.name.to_owned())
                .button_role()
                .size(cw, 44.)
                .absolute(12. + col as f32 * (cw + 8.), 58. + row_idx as f32 * 50.)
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
    let blank_y = 58. + ((PROVIDER_PRESETS.len() + 1) / 2) as f32 * 50. + 6.;
    if blank_y + 38. <= ph {
        panel = panel.child(
            widgets::soft_btn("cfg-add-blank", "空白自定义服务", Some("add"), inner, 34., |s, _| {
                s.gen_ui.editor = Some(Form::blank());
                s.gen_ui.preset_menu = false;
            })
            .absolute(12., blank_y),
        );
    }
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
