//! All consent surfaces display exactly the outbound text in a separate,
//! untruncated scroll view. The footer stays visible even for long prompts.
use crate::studio::Studio;
use paida_ui::{appearance::Elevation, controls, paint::*, tokens::*};
use rune::{El, Tx, col, el};

pub(in crate::studio::services) fn wire_sheet(
    prefix: &'static str,
    prompt: &str,
    summary: Option<&str>,
    w: f32,
    h: f32,
    back: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let width = 720_f32.min(w - 2. * space::XL);
    let height = 676_f32.min(h - 2. * space::XL);
    let inner = width - 2. * space::XL;
    let count = prompt.chars().count();
    let mut scroll = col()
        .key(format!("{prefix}-scroll"))
        .size(inner, height - 147.)
        .absolute(space::XL, 71.)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .gap(space::SM)
        .clip_rounded(radius::ELEMENT)
        .child(
            el().size(inner, 1.)
                .shrink_by(0.)
                .key(format!("{prefix}-top")),
        );
    if let Some(summary) = summary {
        scroll = scroll
            .child(
                label(summary, font::CAPTION, LESS)
                    .w(inner - space::SM)
                    .wrap_anywhere()
                    .shrink_by(0.),
            )
            .child(
                el().size(inner, space::HAIR)
                    .fill(c(EDGE_SOFT))
                    .shrink_by(0.),
            );
    }
    let scroll = scroll
        .child(
            label(prompt, font::CONTROL, INK)
                .key(format!("{prefix}-body"))
                .label(prompt)
                .w(inner - space::SM)
                .wrap_anywhere()
                .shrink_by(0.),
        )
        .child(
            label(format!("提示词结束 · 共 {count} 字"), font::CAPTION, LESS)
                .key(format!("{prefix}-end"))
                .w(inner)
                .h(30.)
                .shrink_by(0.),
        );
    let mut sheet = el()
        .key(format!("{prefix}-card"))
        .role("dialog")
        .label("实际发送的提示词全文")
        .size(width, height)
        .radius(radius::PANEL)
        .fill(c(PANEL))
        .elevation(WINDOW_SHADOW)
        .child(title("实际发送的提示词", font::TITLE, space::XL, space::LG))
        .child(
            label(format!("{count} 字 · 可滚动查看全文"), font::CAPTION, LESS)
                .absolute(space::XL, 44.),
        )
        .child(scroll)
        .child(
            controls::button(
                format!("{prefix}-back"),
                "返回预检",
                108.,
                metrics::ROW,
                false,
                true,
                back,
            )
            .absolute(width - 108. - space::XL, height - metrics::ROW - space::LG),
        );
    for (idx, (key, text, dest)) in [("start", "回到开头", "top"), ("finish", "查看末尾", "end")]
        .into_iter()
        .enumerate()
    {
        let target = format!("{prefix}-{dest}");
        sheet = sheet.child(
            controls::action(
                format!("{prefix}-{key}"),
                text,
                88.,
                metrics::ROW,
                move |_: &mut Studio, tx| {
                    tx.scroll_center(&target);
                    tx.instant();
                },
            )
            .radius(radius::ELEMENT)
            .hover_fill(c(ROW.hover))
            .press_fill(c(ROW.pressed))
            .center()
            .child(label(text, font::CAPTION, BLUE))
            .absolute(
                space::XL + idx as f32 * 94.,
                height - metrics::ROW - space::LG,
            ),
        );
    }
    el().size(w, h)
        .fill(c(SCRIM).alpha(0.6))
        .center()
        .child(sheet)
}
