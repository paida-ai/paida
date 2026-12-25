//! Adaptive missing-file / decode-failure overlay across all video card sizes.
use super::super::*;
use super::layout::{BadgeLayout, Tier};
use rune::{col, row};

#[allow(clippy::too_many_arguments)]
fn media_recovery_button(
    key: String,
    title: &str,
    display: &str,
    w: f32,
    h: f32,
    font_size: f32,
    primary: bool,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let fill = if primary {
        c(tone::MEDIA_BUTTON)
    } else {
        c(tone::MEDIA).alpha(0.76)
    };
    let hover = if primary {
        c(tone::MEDIA_BUTTON).alpha(0.92)
    } else {
        c(tone::MEDIA).alpha(0.94)
    };
    let btn = el()
        .key(key.clone())
        .button_role()
        .focus_ring(1.5, 1., c(tone::ON_MEDIA))
        .label(title.to_owned())
        .size(w, h)
        .center()
        .radius((h * 0.34).clamp(6., 10.))
        .fill(fill)
        .hover(hover)
        .press(c(tone::MEDIA_BUTTON))
        .press_scale(tone::duration::PRESS_SCALE)
        .cursor(Cursor::Pointer)
        .child(
            label(display, font_size, tone::ON_MEDIA)
                .single_line()
                .max_w((w - 8.).max(1.))
                .truncate(),
        )
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            tx.instant();
            s.shell.clear_hints();
            act(s, tx);
        });
    if display != title {
        paida_ui::hint::<Studio>(btn, &key, title)
    } else {
        btn
    }
}

fn unavailable_reason(missing: bool, failure: Option<&str>) -> &'static str {
    if missing {
        "视频文件缺失"
    } else if cfg!(target_os = "linux")
        && failure.is_some_and(|e| {
            let e = e.to_lowercase();
            e.contains("plugin") || e.contains("gstreamer") || e.contains("decoder")
        })
    {
        if cfg!(feature = "bundled-media") {
            "内置解码组件异常，请重新安装拍嗒"
        } else {
            "请检查 GStreamer 解码插件"
        }
    } else {
        "视频解码失败"
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn overlay(
    t: Target,
    name: &str,
    w: f32,
    h: f32,
    large: bool,
    compare: bool,
    tier: Tier,
    takes: Option<BadgeLayout>,
    missing: bool,
    failure: Option<String>,
) -> El {
    let why = unavailable_reason(missing, failure.as_deref());
    let short_why = if missing {
        "文件缺失"
    } else {
        "解码失败"
    };
    let key = format!("missing-{name}");

    let mut backdrop = el()
        .key(key.clone())
        .role("status")
        .label(why.to_owned())
        .size(w, h)
        .absolute(0., 0.);
    if !large && !compare {
        backdrop = backdrop.on_drag(move |s: &mut Studio, d, tx| s.drag_node(t.node, d, tx));
    }

    // Reserve top space if a takes pill occupies the top-right on tight cards.
    let top_pad = takes
        .filter(|_| matches!(tier, Tier::Mini | Tier::Compact))
        .map_or(0., |tb| tb.rect[1] + tb.rect[3] + 1.);

    if matches!(tier, Tier::Micro | Tier::Thumbnail) {
        let icon_d = (w.min(h) * 0.42).clamp(11., 20.);
        let badge = el().size(w, h).center().child(paida_ui::glyph::scaled(
            "warning",
            icon_d,
            tone::MEDIA_WARNING,
        ));
        return paida_ui::hint::<Studio>(backdrop.child(badge), &key, why);
    }

    if matches!(tier, Tier::Mini) {
        let inner_h = (h - top_pad).max(1.);
        let show_actions = w >= 102. && inner_h >= 34.;
        let btn_h = if inner_h >= 40. { 20. } else { 18. };
        let status_key = format!("missing-why-{name}");
        let status_row = row()
            .key(status_key.clone())
            .items_center()
            .gap(4.)
            .child(paida_ui::glyph::scaled("warning", 12., tone::MEDIA_WARNING).shrink_by(0.))
            .child(
                label(short_why, 10.5, tone::ON_MEDIA)
                    .single_line()
                    .max_w((w - 26.).max(1.))
                    .truncate(),
            );
        let content = col()
            .size(w, inner_h)
            .center()
            .gap(if inner_h >= 40. { 4. } else { 2. })
            .absolute(0., top_pad)
            .child(if show_actions {
                paida_ui::hint::<Studio>(status_row, &status_key, why)
            } else {
                status_row
            });
        if show_actions {
            let bw = ((w - 16.) * 0.5).clamp(38., 46.);
            let actions = row()
                .gap(4.)
                .child(media_recovery_button(
                    format!("retry-{name}"),
                    "重新检查",
                    "重试",
                    bw,
                    btn_h,
                    10.,
                    false,
                    move |s, _| s.retry(t),
                ))
                .child(media_recovery_button(
                    format!("relink-{name}"),
                    "导入新候选",
                    "导入",
                    bw,
                    btn_h,
                    10.,
                    true,
                    move |s, tx| s.pick(Some(t.node), tx),
                ));
            return backdrop.child(content.child(actions));
        }
        return paida_ui::hint::<Studio>(backdrop.child(content), &key, why);
    }

    if matches!(tier, Tier::Compact | Tier::Medium) && (w < 230. || h < 126.) {
        let inner_h = (h - top_pad).max(1.);
        let compact_btns = w < 180.;
        let retry_w = if compact_btns { 52. } else { 70. };
        let relink_w = if compact_btns { 70. } else { 86. };
        let retry_text = if compact_btns {
            "重试"
        } else {
            "重新检查"
        };
        let relink_text = if compact_btns {
            "导入候选"
        } else {
            "导入新候选"
        };
        let btn_h = if inner_h < 68. { 24. } else { 26. };
        let mut content = col()
            .size(w, inner_h)
            .center()
            .gap(if inner_h < 72. { 5. } else { 7. })
            .absolute(0., top_pad)
            .child(
                row()
                    .items_center()
                    .gap(5.)
                    .child(
                        paida_ui::glyph::scaled("warning", 14., tone::MEDIA_WARNING).shrink_by(0.),
                    )
                    .child(
                        label(why, 12., tone::ON_MEDIA)
                            .single_line()
                            .max_w((w - 30.).max(1.))
                            .truncate(),
                    ),
            )
            .child(
                row()
                    .gap(6.)
                    .child(media_recovery_button(
                        format!("retry-{name}"),
                        "重新检查",
                        retry_text,
                        retry_w,
                        btn_h,
                        11.5,
                        false,
                        move |s, _| s.retry(t),
                    ))
                    .child(media_recovery_button(
                        format!("relink-{name}"),
                        "导入新候选",
                        relink_text,
                        relink_w,
                        btn_h,
                        11.5,
                        true,
                        move |s, tx| s.pick(Some(t.node), tx),
                    )),
            );
        if large {
            content = content.child(media_recovery_button(
                "collapse".into(),
                "返回原节点",
                "返回",
                64.,
                btn_h,
                11.5,
                false,
                |s, _| s.deck.collapse(),
            ));
        }
        return backdrop.child(content);
    }

    let mut message = col().size(w, h).center().gap(9.).absolute(0., 0.).child(
        row()
            .items_center()
            .gap(6.)
            .child(paida_ui::glyph::scaled("warning", 17., tone::MEDIA_WARNING).shrink_by(0.))
            .child(
                label(why, 14.5, tone::ON_MEDIA)
                    .single_line()
                    .max_w((w - 44.).max(1.))
                    .truncate(),
            ),
    );
    if h >= 146.
        && let Some(error) = failure
    {
        message = message.child(
            label(
                error.chars().take(46).collect::<String>(),
                12.,
                tone::MEDIA_DIM,
            )
            .single_line()
            .max_w((w - 32.).max(1.))
            .truncate(),
        );
    }
    let buttons = row()
        .gap(8.)
        .child(media_recovery_button(
            format!("retry-{name}"),
            "重新检查",
            "重新检查",
            86.,
            30.,
            13.,
            false,
            move |s, _| s.retry(t),
        ))
        .child(media_recovery_button(
            format!("relink-{name}"),
            "导入新候选",
            "导入新候选",
            110.,
            30.,
            13.,
            true,
            move |s, tx| s.pick(Some(t.node), tx),
        ));
    message = message.child(buttons);
    if large {
        message = message.child(media_recovery_button(
            "collapse".into(),
            "返回原节点",
            "返回",
            72.,
            30.,
            13.,
            false,
            |s, _| s.deck.collapse(),
        ));
    }
    backdrop.child(message)
}
