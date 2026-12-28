//! Up to three independently playable candidates, in their original order.
use super::*;
use actions::{Action, CHOOSE_SMALL, EDIT_SMALL};
use paida_ui::{appearance::Elevation, controls::Style, paint::center};

pub(super) fn grid_view(
    s: &Studio,
    id: u64,
    index: usize,
    node: &crate::canvas::Node,
    w: f32,
    h: f32,
    mut root: El,
) -> El {
    let clips: Vec<(usize, &Clip)> = node.roll.iter().enumerate().collect();
    if clips.is_empty() {
        return root;
    }
    let main_id = node.roll.main().map(|c| c.id).unwrap_or(0);
    let shown = clips.len().clamp(1, 3);
    let max_offset = clips.len().saturating_sub(3);
    let offset = index.min(max_offset);
    let pad = 28.;
    let gap = 16.;
    let avail_w = (w - pad * 2. - gap * (shown - 1) as f32).max(160.);
    let heading = tone::metrics::STUDIO_HEAD + tone::metrics::TITLE_BAR;
    let avail_h = (h - heading - 68. - 72.).max(140.);
    let cw = (avail_w / shown as f32).min(avail_h * 16. / 9.);
    let ch = cw * 9. / 16.;
    let total_w = cw * shown as f32 + gap * (shown - 1) as f32;
    let start_x = (w - total_w) * 0.5;
    let y = heading + (avail_h - ch) * 0.5;

    root = root.child(
        label(
            "点击画面预览，重剪后会新增候选。选为主版本后仍保留其他候选。",
            tone::font::CAPTION,
            tone::LESS,
        )
        .key("compare-grid-tip")
        .absolute(start_x, y - 28.),
    );

    for (slot, &(orig_idx, clip)) in clips.iter().skip(offset).take(shown).enumerate() {
        let cx = start_x + slot as f32 * (cw + gap);
        let target = Target {
            node: id,
            take: clip.id,
        };
        let is_main = clip.id == main_id;
        let mut meta = clip_meta(s, clip);
        if s.compare_reference == Some(target) {
            meta.insert_str(0, "左侧参照 · ");
        }
        // Preserve three full hit targets at the 840-point minimum. The
        // version and provenance share the first line, actions the second.
        let action_y = ch + tone::space::XXL;
        let choose_x = cw - CHOOSE_SMALL - tone::space::XS;
        let gap = if cw < 264. {
            tone::space::XXS
        } else {
            tone::space::XS
        };
        let recut_x = choose_x - gap - EDIT_SMALL;
        let retake_x = recut_x - gap - EDIT_SMALL;
        let mut card = el()
            .size(cw, ch + 68.)
            .radius(tone::radius::MENU)
            .fill(c(tone::PANEL))
            .border(
                tone::space::HAIR,
                c(if is_main { tone::BLUE } else { tone::EDGE }),
            )
            .elevation(tone::BUTTON_SHADOW)
            .child(movie(s, target, cw, ch, false).absolute(0., 0.))
            .child(
                caption(
                    format!("V{}", orig_idx + 1),
                    tone::font::BODY,
                    tone::font::MEDIUM,
                    tone::INK,
                )
                .single_line()
                .max_w(38.)
                .truncate_fade()
                .absolute(10., ch + tone::space::XS),
            )
            .child(
                Action::Retake
                    .button(s, target, orig_idx + 1, true)
                    .absolute(retake_x, action_y),
            )
            .child(
                Action::Recut
                    .button(s, target, orig_idx + 1, true)
                    .absolute(recut_x, action_y),
            )
            .child(
                label(meta, tone::font::MICRO, tone::MUTED)
                    .max_w((cw - 60.).max(60.))
                    .single_line()
                    .truncate_fade()
                    .absolute(50., ch + 10.),
            );
        if is_main {
            card = card.child(
                el().h(24.)
                    .px(9.)
                    .radius(12.)
                    .fill(c(tone::ACCENT_SOFT))
                    .center()
                    .absolute(choose_x + tone::space::XS, action_y + 2.)
                    .child(caption(
                        "主版本",
                        tone::font::CAPTION,
                        tone::font::MEDIUM,
                        tone::BLUE,
                    )),
            );
        } else {
            card = card.child(
                Action::Choose
                    .button(s, target, orig_idx + 1, true)
                    .absolute(choose_x, action_y),
            );
        }
        root = root.child(card.absolute(cx, y));
    }

    let fy = h - 54.;
    for (key, icon, label, next, x) in [
        (
            "prev-take",
            "left",
            "前一组",
            offset.saturating_sub(1),
            w * 0.5 - 92.,
        ),
        (
            "next-take",
            "right",
            "后一组",
            (offset + 1).min(max_offset),
            w * 0.5 + 58.,
        ),
    ] {
        let style = if next != offset {
            Style::Plain
        } else {
            Style::Disabled
        };
        root = root.child(
            kit::tool(
                key,
                icon,
                label,
                34.,
                tone::metrics::HIT,
                style,
                move |s: &mut Studio, _| {
                    s.compare = Some((id, next));
                    s.deck.stop();
                    s.reconcile();
                },
            )
            .absolute(x, fy),
        );
    }
    root.child(
        center(
            format!("{} – {} / {}", offset + 1, offset + shown, clips.len()),
            tone::font::CAPTION,
            tone::LESS,
            92.,
            tone::metrics::HIT,
        )
        .absolute(w * 0.5 - 46., fy),
    )
}
