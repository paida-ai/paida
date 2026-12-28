//! A fixed left reference and a browsable right candidate. Either pane may
//! contain the main take, and neither has to be the main take.
use super::*;
use actions::{Action, CHOOSE_W, RECUT_W, RETAKE_W};
use rune::SurfaceFit;

fn filmstrip(
    s: &Studio,
    node: &crate::canvas::Node,
    left: Target,
    right: Target,
    w: f32,
    y: f32,
) -> El {
    let clips: Vec<_> = node.roll.iter().enumerate().collect();
    let main_id = node.roll.main().map(|clip| clip.id);
    let tw = 88.;
    let th = 50.;
    let gap = tone::space::XS;
    let arrow_reserve = if w < 900. { 184. } else { 204. };
    let avail = (w - arrow_reserve - 40.).max(tw);
    let max_visible = ((avail + gap) / (tw + gap)).floor().max(1.) as usize;
    let active_pos = clips
        .iter()
        .position(|(_, c)| c.id == right.take)
        .unwrap_or(0);
    let start = active_pos
        .saturating_sub(max_visible / 2)
        .min(clips.len().saturating_sub(max_visible));
    let slice = &clips[start..(start + max_visible).min(clips.len())];
    let strip_w = slice.len() as f32 * tw + slice.len().saturating_sub(1) as f32 * gap;
    let mut strip = row()
        .gap(gap)
        .items_center()
        .size(strip_w, th + 14.)
        .absolute((w - strip_w) * 0.5, 0.);

    for &(orig_idx, clip) in slice {
        let take = clip.id;
        let target = Target {
            node: node.id,
            take,
        };
        let fixed = target == left;
        let current = target == right;
        let tag = if Some(take) == main_id {
            " 主"
        } else if fixed {
            " 参照"
        } else {
            ""
        };
        let name = format!("V{}{tag}", orig_idx + 1);
        let mut tile = el()
            .key(format!("compare-strip-{take}"))
            .label(format!("{name}{}", if fixed { " · 左侧参照" } else { "" }))
            .size(tw, th)
            .radius(tone::radius::ELEMENT)
            .clip_rounded(tone::radius::ELEMENT)
            .fill(c(tone::MEDIA_TILE))
            .border(
                if current || fixed {
                    2.
                } else {
                    tone::space::HAIR
                },
                c(if current {
                    tone::BLUE
                } else if fixed {
                    tone::LINK
                } else {
                    tone::EDGE
                }),
            );
        if let Some(poster) = s.video_poster(clip) {
            tile = tile.child(
                el().size(tw, th)
                    .absolute(0., 0.)
                    .pixels_fit(&poster, SurfaceFit::Fill),
            );
        } else {
            tile = tile.center().child(glyph("video", 16., tone::MEDIA_DIM));
        }
        tile = tile.child(
            row()
                .h(16.)
                .px(5.)
                .radius(4.)
                .fill(c(tone::MEDIA).alpha(0.76))
                .center()
                .absolute(4., th - 20.)
                .child(caption(
                    name,
                    tone::font::DETAIL,
                    tone::font::MEDIUM,
                    if Some(take) == main_id {
                        tone::MEDIA_ACTIVE
                    } else {
                        tone::ON_MEDIA
                    },
                )),
        );
        if fixed {
            tile = tile.role("img");
        } else {
            tile = tile
                .button_role()
                .a11y_selected(current)
                .cursor(Cursor::Pointer)
                .press_scale(tone::duration::PRESS_SCALE)
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if !current {
                        set_pair(s, left, target);
                        tx.instant();
                    }
                });
        }
        strip = strip.child(tile);
    }

    let mut footer = el().size(w, th + 14.).absolute(0., y).child(strip);
    let others = alternatives(node, left.take);
    let n = others.len();
    if let Some(cur) = others.iter().position(|(_, c)| c.id == right.take) {
        for (key, text, index, x) in [
            ("prev-take", "上一版", (cur + n - 1) % n, tone::space::LG),
            ("next-take", "下一版", (cur + 1) % n, w - 102.),
        ] {
            let next = Target {
                node: node.id,
                take: others[index].1.id,
            };
            let control = kit::button(
                key,
                text,
                82.,
                tone::metrics::HIT,
                false,
                n > 1,
                move |s: &mut Studio, _| {
                    set_pair(s, left, next);
                },
            );
            footer = footer.child(control.absolute(x, (th + 14. - tone::metrics::HIT) * 0.5));
        }
    }
    footer
}

const PIN_W: f32 = 92.;

fn pin_button(reference: Target, candidate: Target, restore: bool) -> El {
    let (key, text, hint) = if restore {
        (
            "compare-reference-main".to_string(),
            "主片作参照",
            "将当前主视频放回左侧，选片不变",
        )
    } else {
        (
            format!("compare-reference-{}-{}", reference.node, reference.take),
            "设为参照",
            "固定在左侧，再从下方选择对比版本。主视频不变",
        )
    };
    let button = kit::button(
        &key,
        text,
        PIN_W,
        tone::metrics::HIT,
        false,
        true,
        move |s: &mut Studio, _| {
            set_pair(s, reference, candidate);
        },
    )
    .radius(tone::radius::TILE);
    paida_ui::hint::<Studio>(button, &key, hint)
}

fn pane(
    s: &Studio,
    target: Target,
    clip: &Clip,
    version: usize,
    title: &str,
    is_main: bool,
    pin: Option<El>,
    [w, h]: [f32; 2],
) -> El {
    let top = tone::metrics::COMMAND;
    let meta_w = if is_main {
        w
    } else {
        w - CHOOSE_W - tone::space::SM
    };
    // Keep the time range and sound indicator intact when the adoption
    // button leaves too little room for dimensions and whole-take length.
    let meta = if meta_w < 340.
        && let Some(short) = retake_meta(clip)
    {
        short
    } else {
        clip_meta(s, clip)
    };
    let tag = format!("{title} · V{version}");
    let recut_x = w - RECUT_W;
    let retake_x = recut_x - RETAKE_W - tone::space::XS;
    let pin_x = retake_x - PIN_W - tone::space::XS;
    let label_end = if pin.is_some() { pin_x } else { retake_x };
    let mut card = el()
        .size(w, top + h + tone::metrics::COMMAND)
        .child(
            caption(
                &tag,
                tone::font::CONTROL,
                tone::font::MEDIUM,
                if is_main { tone::BLUE } else { tone::INK },
            )
            .key(format!("compare-title-{}-{}", target.node, target.take))
            .label(tag)
            .single_line()
            .max_w(label_end - tone::space::XS)
            .truncate_fade()
            .absolute(0., tone::space::XS),
        )
        .child(
            Action::Retake
                .button(s, target, version, false)
                .absolute(retake_x, 0.),
        )
        .child(
            Action::Recut
                .button(s, target, version, false)
                .absolute(recut_x, 0.),
        )
        .child(movie(s, target, w, h, false).absolute(0., top))
        .child(
            label(meta, tone::font::CAPTION, tone::LESS)
                .max_w(meta_w)
                .single_line()
                .truncate_fade()
                .absolute(0., top + h + 15.),
        );
    if let Some(button) = pin {
        card = card.child(button.absolute(pin_x, 0.));
    }
    if !is_main {
        card = card.child(
            Action::Choose
                .button(s, target, version, false)
                .absolute(w - CHOOSE_W, top + h + tone::space::XS),
        );
    }
    card
}

pub(super) fn ab_view(
    s: &Studio,
    id: u64,
    index: usize,
    node: &crate::canvas::Node,
    w: f32,
    h: f32,
    pending: usize,
    recoverable: usize,
    mut root: El,
) -> El {
    let left_clip = left_clip(s, node);
    let others = left_clip
        .map(|clip| alternatives(node, clip.id))
        .unwrap_or_default();
    let chosen_pair = (!others.is_empty()).then(|| others[index % others.len()]);
    let panel =
        chosen_pair.and_then(|(_, other)| context::Panel::from_clips(node, left_clip?, other));

    let top_reserve = 64. + 46.;
    let bottom_reserve = if panel.is_some() {
        172. + context::ROW_H
    } else if chosen_pair.is_some() {
        172.
    } else {
        52.
    };
    let avail_h = (h - top_reserve - bottom_reserve).max(140.);
    let cw = ((w - 64.) * 0.5).min(avail_h * 16. / 9.);
    let ch = cw * 9. / 16.;
    let gap = tone::space::LG;
    let start_x = (w - 2. * cw - gap) * 0.5;
    let rx = start_x + cw + gap;
    let y = top_reserve + (avail_h - ch) * 0.5;
    let title_y = y - tone::metrics::COMMAND;
    let placeholder = |root: El, title: &str, x| {
        let progress = (pending > 0).then(|| tasks::LiveProgress::for_node(&s.session.jobs, id));
        root.child(
            caption(title, tone::font::CONTROL, tone::font::MEDIUM, tone::LESS)
                .absolute(x, y - 30.),
        )
        .child(placeholder_card(id, cw, ch, pending, recoverable, progress).absolute(x, y))
    };

    let (Some(main), Some(source)) = (node.roll.main(), left_clip) else {
        return placeholder(root, "当前主视频", start_x);
    };
    let main = Target {
        node: id,
        take: main.id,
    };
    let left = Target {
        node: id,
        take: source.id,
    };
    let version = node
        .roll
        .iter()
        .position(|clip| clip.id == source.id)
        .unwrap_or(0)
        + 1;
    let right = chosen_pair.map(|(_, clip)| Target {
        node: id,
        take: clip.id,
    });
    let restore = right
        .filter(|_| left != main)
        .map(|right| pin_button(main, if right == main { left } else { right }, true));
    root = root.child(
        pane(
            s,
            left,
            source,
            version,
            if left == main {
                "当前主视频"
            } else {
                "左侧参照"
            },
            left == main,
            restore,
            [cw, ch],
        )
        .absolute(start_x, title_y),
    );

    let (Some((orig_idx, other)), Some(right)) = (chosen_pair, right) else {
        return placeholder(root, "新候选", rx);
    };
    let pin = (node.roll.len() >= 3 && right != main).then(|| pin_button(right, left, false));
    let title = if right == main {
        "当前主视频"
    } else {
        "对比候选"
    };
    let strip_y = (h - 74.).max(y + ch + 88.);
    if let Some(panel) = panel {
        root =
            root.child(context::controls(s, panel, w).absolute(0., strip_y - 44. - context::ROW_H));
    }
    root.child(
        pane(
            s,
            right,
            other,
            orig_idx + 1,
            title,
            right == main,
            pin,
            [cw, ch],
        )
        .absolute(rx, title_y),
    )
    .child(matching::controls(s, left, right, w).absolute(0., strip_y - 44.))
    .child(filmstrip(s, node, left, right, w, strip_y))
}
