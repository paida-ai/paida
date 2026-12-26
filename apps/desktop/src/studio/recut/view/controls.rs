use super::*;

fn track(field: Field, value: u32, limits: (u32, u32), width: f32, enabled: bool) -> El {
    let (low, high) = limits;
    let active = enabled && low < high;
    let key = field.key();
    let padding = space::XS;
    let usable = width - 2. * padding;
    let u = (value - low) as f32 / (high - low).max(1) as f32;
    let color = if !active {
        tone::DISABLED
    } else if field == Field::Source {
        tone::LESS
    } else {
        tone::BLUE
    };
    let bar = el()
        .key(format!("recut-{key}-slider"))
        .role("slider")
        .label(format!("{}，以帧为单位", field.label()))
        .size(width, 22.)
        .radius(radius::SMALL)
        .disabled(!active)
        .focusable(active)
        .keyboard_focus_only()
        .focus_ring(1.5, 1., c(tone::TOOL.focus))
        .range_value(f64::from(value), f64::from(low), f64::from(high))
        .range_step(1.)
        .child(rect(padding, 10., usable, 3., 1.5, tone::OUTLINE))
        .child(rect(padding, 10., usable * u, 3., 1.5, color))
        .child(rect(padding + usable * u - 5., 6., 10., 10., 5., color));
    if !active {
        return bar;
    }
    bar.cursor(Cursor::Pointer)
        .hover(c(tone::ROW.hover))
        .press(c(tone::ROW.pressed))
        .on_set_value(move |s: &mut Studio, v, tx| {
            s.recut_set(field, v.round() as u32, None);
            tx.instant();
        })
        .on_drag(move |s: &mut Studio, d, tx| {
            let ratio = ((d.x - padding) / usable).clamp(0., 1.);
            let new_value = low + (ratio * (high - low) as f32).round() as u32;
            s.recut_set(field, new_value, Some(d));
            tx.instant();
        })
}

fn field_row(t: &Timing, field: Field, w: f32, enabled: bool, airy: bool) -> El {
    let Some(mark) = t.current() else { return el() };
    let Some((low, high)) = t.limits(field) else {
        return el();
    };
    let key = field.key();
    let value = mark.value(field);
    let accent = if matches!(field, Field::Output | Field::Bridge) {
        tone::BLUE
    } else {
        tone::INK
    };
    let frame = format!("{value} 帧");
    let read = format!("{:.3} s", t.seconds(value));
    let fh = metrics::PROMPT_TOOL;
    let button = |next: bool| {
        let (direction, icon, tip, ok, step) = if next {
            ("next", "＋", "增加一帧", value < high, 1)
        } else {
            ("prev", "−", "减少一帧", value > low, -1)
        };
        let name = format!("{} · {tip}", field.label());
        let id = format!("recut-{key}-{direction}");
        let button = small(&id, icon, fh, enabled && ok, move |s| {
            s.recut_nudge(field, step)
        })
        .label(name.clone());
        paida_ui::hint::<Studio>(button, &id, &name)
    };
    let start = w - 2. * fh - 120.;
    el().size(w, if airy { 62. } else { 51. })
        .child(text(field.label(), font::BODY, tone::SECONDARY, start).absolute(0., 5.))
        .child(button(false).absolute(start, 0.))
        .child(
            center(&frame, font::BODY, accent, 58., fh)
                .key(format!("recut-{key}-value"))
                .role("status")
                .label(format!("{} {frame} · {read}", field.label()))
                .absolute(start + fh, 0.),
        )
        .child(center(&read, font::CAPTION, tone::LESS, 62., fh).absolute(start + fh + 55., 0.))
        .child(button(true).absolute(w - fh, 0.))
        .child(
            track(field, value, (low, high), w, enabled).absolute(0., if airy { 35. } else { fh }),
        )
}

fn offset(t: &Timing) -> String {
    let Some(m) = t.current() else {
        return String::new();
    };
    if m.source == m.output {
        return "该动作保持原时点".into();
    }
    let direction = if m.source > m.output {
        "提前"
    } else {
        "推迟"
    };
    let delta = m.output.abs_diff(m.source);
    format!("{direction} {delta} 帧  ·  {:.3} 秒", t.seconds(delta))
}

pub(super) fn view(ed: &Editor, t: &Timing, w: f32, h: f32) -> El {
    let airy = h >= 267.;
    let pad = if airy { space::LG } else { space::SM };
    let inner = w - 2. * pad;
    let n = t.marks.len();
    let i = t.selected;
    let enabled = ed.editable();
    let title = if ed.splice {
        "跳剪与补帧"
    } else {
        "动作时点"
    };
    let mut panel = el()
        .key("recut-timing")
        .size(w, h)
        .radius(radius::TILE)
        .fill(c(tone::PANEL))
        .child(caption(title, font::LEAD, font::MEDIUM, tone::INK).absolute(pad, pad + 3.));
    if n == 0 {
        let hint = if t.frames < 4 {
            "原片不足 4 帧，仅支持替换环境声。"
        } else {
            "在左侧找到动作，点「添加时点」开始调整。"
        };
        return panel
            .child(center(hint, font::BODY, tone::LESS, inner, 32.).absolute(pad, h * 0.5 - 16.));
    }
    let rx = w - pad;
    let fields = if ed.splice {
        [Field::Skip, Field::Bridge]
    } else {
        [Field::Source, Field::Output]
    };
    let bottom = h - pad - metrics::PROMPT_TOOL;
    let ty = pad + metrics::PROMPT_TOOL + if airy { space::LG } else { space::XS };
    let step = (bottom - ty - if airy { space::MD } else { space::XXS }) * 0.5;
    let extra = step >= 93.;
    panel = panel
        .child(
            arrow(
                "recut-mark-prev",
                "上一个动作时点",
                false,
                enabled && i > 0,
                move |s| s.recut_mark(i.saturating_sub(1)),
            )
            .absolute(rx - 174., pad),
        )
        .child(
            center(
                format!("{} / {n}", i + 1),
                font::CAPTION,
                tone::SECONDARY,
                48.,
                metrics::PROMPT_TOOL,
            )
            .key("recut-mark-index")
            .absolute(rx - 146., pad),
        )
        .child(
            arrow(
                "recut-mark-next",
                "下一个动作时点",
                true,
                enabled && i + 1 < n,
                move |s| s.recut_mark(i + 1),
            )
            .absolute(rx - 98., pad),
        )
        .child(
            small("recut-remove", "删除", 58., enabled, |s| {
                s.recut_change(Timing::remove)
            })
            .label("删除当前动作时点")
            .absolute(rx - 58., pad),
        );
    for (row, field) in fields.into_iter().enumerate() {
        let y = ty + row as f32 * step;
        panel = panel.child(field_row(t, field, inner, enabled, airy).absolute(pad, y));
        if extra {
            let hint = match field {
                Field::Source => "把原片时点对准需要调整的动作",
                Field::Output => "重剪时点决定这个动作在新片中何时出现",
                Field::Skip => "在当前动作之后跳过一段原片",
                Field::Bridge => "用新画面衔接两段，最长 1 秒",
            };
            panel =
                panel.child(text(hint, font::CAPTION, tone::MUTED, inner).absolute(pad, y + 62.));
        }
    }
    let mark = t.current().unwrap();
    let has_gap = mark.skip > 0 || mark.bridge > 0;
    let message = if ed.splice {
        format!("从原片第 {} 帧接续", mark.source + 1 + mark.skip)
    } else {
        offset(t)
    };
    let toggle = if ed.splice {
        "返回调时"
    } else if has_gap {
        "已设跳剪"
    } else {
        "设置跳剪"
    };
    panel
        .child(
            text(
                message,
                font::BODY,
                if has_gap { tone::BLUE } else { tone::SECONDARY },
                inner - 102.,
            )
            .absolute(pad, bottom + 5.),
        )
        .child(
            small("recut-splice", toggle, 88., enabled, |s| {
                if let Some(ed) = s.recut.as_mut().filter(|e| e.editable()) {
                    ed.splice = !ed.splice;
                }
            })
            .absolute(rx - 88., bottom),
        )
}
