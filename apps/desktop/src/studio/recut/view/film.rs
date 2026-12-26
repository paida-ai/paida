use super::*;

fn timeline(ed: &Editor, t: &Timing, frame: u32, output: bool, w: f32, h: f32) -> El {
    let max = t.frames - 1;
    let pad = space::XS;
    let track_w = w - 2. * pad;
    let pos = |i| pad + i as f32 / max as f32 * track_w;
    let active = ed.editable() && (!output || t.current().is_some());
    let value = if output {
        t.current().map_or(0, |m| m.output)
    } else {
        frame
    };
    let (low, high) = if output {
        t.limits(Field::Output).unwrap_or((0, 0))
    } else {
        (0, max)
    };
    let center = h * 0.5;
    let accent = if output { tone::BLUE } else { tone::SECONDARY };
    let mut row = el()
        .key(if output {
            "recut-mapped-track"
        } else {
            "recut-source-track"
        })
        .size(w, h)
        .radius(radius::ELEMENT)
        .role("slider")
        .label(if output {
            "调整选中动作的重剪帧"
        } else {
            "定位原片帧"
        })
        .range_value(f64::from(value), f64::from(low), f64::from(high))
        .range_step(1.)
        .focusable(active)
        .keyboard_focus_only()
        .focus_ring(1.5, 1., c(tone::FOCUS))
        .disabled(!active)
        .child(rect(pad, center - 3., track_w, 6., 3., tone::PAPER));
    for (i, m) in t.marks.iter().enumerate() {
        let (at, gap) = if output {
            (m.output, m.bridge)
        } else {
            (m.source, m.skip)
        };
        let x = pos(at);
        let selected = i == t.selected;
        if gap > 0 {
            row = row.child(rect(
                x,
                center - 4.,
                pos(at + gap) - x,
                8.,
                2.,
                if output {
                    tone::ACCENT_ACTIVE
                } else {
                    tone::WARNING_BG
                },
            ));
        }
        let d = if selected { space::SM } else { space::XS };
        row = row.child(rect(
            x - 0.5 * d,
            center - 0.5 * d,
            d,
            d,
            d * 0.5,
            if selected { tone::BLUE } else { accent },
        ));
    }
    for i in 0..=8 {
        let x = pad + track_w * (i as f32 / 8.);
        row = row.child(rect(x, center + 7., space::HAIR, 4., 0., tone::EDGE_STRONG));
    }
    if !output {
        row = row.child(rect(pos(frame) - 1., center - 10., 2., 20., 1., tone::INK));
    }
    if !active {
        return row;
    }
    row.cursor(Cursor::Pointer)
        .hover(c(tone::ROW.hover))
        .press(c(tone::ROW.pressed))
        .on_set_value(move |s: &mut Studio, value, tx| {
            let v = value.round() as u32;
            if output {
                s.recut_set(Field::Output, v, None)
            } else {
                s.recut_seek(v, false)
            }
            tx.instant();
        })
        .on_drag(move |s: &mut Studio, d, tx| {
            let ratio = ((d.x - pad) / track_w).clamp(0., 1.);
            let v = (ratio * max as f32).round() as u32;
            if output {
                s.recut_set(Field::Output, v, Some(d));
            } else {
                if d.phase == Phase::Down {
                    d.data = frame as f32;
                }
                let v = if d.cancelled() { d.data as u32 } else { v };
                s.recut_seek(v, d.phase != Phase::Up);
            }
            tx.instant();
        })
}

pub(super) fn view(s: &Studio, ed: &Editor, t: &Timing, w: f32, h: f32) -> El {
    let compact = h < 515.;
    let pad = if compact { space::SM } else { space::LG };
    let gap = if compact { space::SM } else { space::MD };
    let strip = if compact { 143. } else { 180. };
    let mh = h - strip - gap;
    let frame = ed.frame(s);
    let shot = movie(s, ed.target, w, mh, false);
    let info = format!("原片   ·   {frame} 帧   /   {:.3} s", t.seconds(frame));
    let enabled = ed.editable();
    let inner = w - pad * 2.;
    let buttons_x = w - pad - 248.;
    let mut panel = el()
        .key("recut-transport")
        .size(w, strip)
        .fill(c(tone::PANEL))
        .radius(radius::TILE)
        .child(
            text(&info, font::BODY, tone::INK, buttons_x - pad - 4.)
                .key("recut-cursor")
                .role("status")
                .label(info)
                .absolute(pad, pad + 5.),
        )
        .child(
            small(
                "recut-step-prev",
                "上一帧",
                66.,
                enabled && frame > 0,
                |s| s.recut_step(-1),
            )
            .absolute(buttons_x, pad),
        )
        .child(
            small(
                "recut-step-next",
                "下一帧",
                66.,
                enabled && frame + 1 < t.frames,
                |s| s.recut_step(1),
            )
            .absolute(buttons_x + 72., pad),
        )
        .child(
            small(
                "recut-add",
                "添加时点",
                100.,
                enabled && t.can_add(frame),
                move |s| s.recut_change(|timing| timing.add(frame)),
            )
            .absolute(buttons_x + 148., pad),
        );
    let th = if compact { 28. } else { 36. };
    let top = if compact { 44. } else { 56. };
    for (i, name) in ["原片", "重剪"].into_iter().enumerate() {
        let y = top + i as f32 * th;
        let value = if i == 0 {
            Some(frame)
        } else {
            t.current().map(|m| m.output)
        };
        let value = value.map_or_else(|| "—".into(), |v| format!("{v} 帧"));
        let color = if i == 0 { tone::LESS } else { tone::BLUE };
        panel = panel
            .child(center(name, font::CAPTION, color, 30., th).absolute(pad, y))
            .child(timeline(ed, t, frame, i == 1, inner - 96., th).absolute(pad + 38., y))
            .child(center(value, font::CAPTION, color, 51., th).absolute(w - pad - 51., y));
    }
    let hint = if t.frames < 4 {
        "画面保留原时点，可在右侧替换环境声。"
    } else if t.marks.len() == 31 {
        "已达 31 个时点，删除后可重新添加。"
    } else if !t.can_add(frame) && t.marks.iter().all(|m| m.source != frame) {
        "此处不能添加时点，两侧各需保留至少 2 帧。"
    } else if w >= 620. {
        "拖动原片定位，按 M 标记动作。拖动重剪行或按 Shift + ← / → 调时，保存后对看。"
    } else {
        "拖动原片定位，按 M 标记。拖动重剪行调时，保存后对看。"
    };
    panel =
        panel.child(text(hint, font::CAPTION, tone::LESS, inner).absolute(pad, strip - pad - 19.));
    el().size(w, h)
        .child(shot.absolute(0., 0.))
        .child(panel.absolute(0., mh + gap))
}
