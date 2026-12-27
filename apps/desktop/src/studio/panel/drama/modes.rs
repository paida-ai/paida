use super::*;
use draw::{action, item_text, symbol};
use paida_core::render::VideoMode;

pub(in crate::studio::panel) fn menu(s: &Studio, n: &Node, anchor_y: f32, h: f32) -> El {
    let id = n.id;
    let rm = composer::resolve_media(s, n);
    let current = s
        .draft
        .prefs_for(id)
        .map(|p| p.video_mode)
        .unwrap_or_default();
    let mut body = el()
        .key("node-video-mode-popover")
        .role("menu")
        .label("参考模式")
        .size(192., 80.)
        .radius(radius::MENU)
        .fill(c(ink::POPOVER))
        .elevation(tone::POPOVER_SHADOW)
        .child(panel_backing(192., 80.).on_press(|_: &mut Studio| {}));
    for (i, (mode, key)) in [
        (VideoMode::Reference, "video-mode-reference"),
        (VideoMode::FirstLastFrame, "video-mode-first_last_frame"),
    ]
    .into_iter()
    .enumerate()
    {
        let enabled = super::footer::supports_mode(s, n, &rm, mode);
        let active = mode == current;
        let color = if enabled { ink::INK } else { ink::PLACEHOLDER };
        let mut content = row()
            .size(184., metrics::ROW)
            .items_center()
            .gap(space::XXS)
            .px(space::SM)
            .child(item_text(mode.label(), font::BODY, color));
        if active {
            content = content.child(symbol("check", font::SECTION, color));
        }
        body = body.child(
            action(
                key,
                mode.label(),
                184.,
                metrics::ROW,
                false,
                (!enabled).then_some("当前模型不支持此模式，请选择其他模型"),
                move |s, _| {
                    if s.current() == Some(id) {
                        s.node_mode(id, mode);
                        s.draft.close_popover();
                    }
                },
            )
            .a11y_selected(active)
            .child(content)
            .absolute(space::XXS, space::XXS + i as f32 * metrics::ROW),
        );
    }
    let side = if anchor_y + metrics::HIT + space::XS + 80. <= h {
        rune::Side::Bottom
    } else {
        rune::Side::Top
    };
    body.anchored(
        "node-video-mode-trigger",
        side,
        rune::Align::Start,
        space::XS,
    )
    .anchored_in(super::MENU_FRAME)
    .anchored_round()
}
