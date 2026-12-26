//! The comparison workspace keeps its own title bar and 05 review controls.
//! Extra vertical space goes to the original picture, not to bigger buttons.
use super::*;
use paida_ui::{
    controls::{self as kit, Style},
    paint::{caption, center, rect},
};
use tone::{font, metrics, radius, space};

mod controls;
mod film;
mod sounds;

fn text(value: impl Into<String>, size: f32, color: tone::Swatch, width: f32) -> El {
    caption(value, size, font::NORMAL, color)
        .single_line()
        .max_w(width.max(1.))
        .truncate_fade()
}

fn small(
    key: impl Into<String>,
    name: &str,
    w: f32,
    enabled: bool,
    action: impl Fn(&mut Studio) + 'static,
) -> El {
    kit::button(
        key,
        name,
        w,
        metrics::PROMPT_TOOL,
        false,
        enabled,
        move |s: &mut Studio, _| action(s),
    )
    .radius(radius::MENU)
}

fn arrow(
    key: &str,
    name: &str,
    right: bool,
    enabled: bool,
    action: impl Fn(&mut Studio) + 'static,
) -> El {
    kit::tool(
        key,
        if right { "right" } else { "left" },
        name,
        metrics::PROMPT_TOOL,
        metrics::PROMPT_TOOL,
        if enabled {
            Style::Plain
        } else {
            Style::Disabled
        },
        move |s: &mut Studio, _| action(s),
    )
}

fn header(s: &Studio, ed: &Editor, w: f32, insets: rune::ChromeInsets) -> El {
    let pad = space::LG;
    let left = insets
        .leading
        .max(if cfg!(target_os = "macos") { 90. } else { pad });
    let right = w - insets.trailing.max(if cfg!(target_os = "windows") {
        184.
    } else {
        pad
    });
    let mut bar = el()
        .size(w, 64.)
        .child(rect(0., 63., w, space::HAIR, 0., tone::EDGE_SOFT));
    let controls_w = 222.;
    let x = left + 110.;
    let previous = ed.previous(s).filter(|_| ed.timeline.is_some());
    let extra = if previous.is_some() { 120. } else { 0. };
    let title_w = (right - controls_w - x - space::MD - extra).max(100.);
    let node = s.board.get(ed.target.node);
    let index = node
        .and_then(|n| n.roll.iter().position(|c| c.id == ed.target.take))
        .unwrap_or(0)
        + 1;
    let title = node.map_or("", |n| n.title.as_str());
    let title = ed.reuse.as_ref().map_or_else(
        || title.to_string(),
        |previous| format!("沿用 V{} 剪法", previous.version),
    );
    let meta = ed.timeline.as_ref().map_or_else(
        || "核验原片".into(),
        |line| {
            let t = &line.draft.timing;
            format!(
                "{} × {}   ·   {} fps   ·   {} 帧   ·   {:.3} s",
                ed.original.width,
                ed.original.height,
                t.fps,
                t.frames,
                t.seconds(t.frames)
            )
        },
    );
    let back = kit::button(
        "recut-back",
        "返回对比",
        92.,
        metrics::HIT,
        false,
        ed.pending.is_none() && !ed.discard,
        Studio::back_from_recut,
    )
    .radius(radius::TILE);
    bar = bar
        .child(back.absolute(left, space::MD))
        .child(
            caption(
                format!("本地重剪   ·   V{index}   {title}"),
                font::SECTION,
                font::MEDIUM,
                tone::INK,
            )
            .single_line()
            .max_w(title_w)
            .truncate_fade()
            .absolute(x, 10.),
        )
        .child(text(meta, font::CAPTION, tone::LESS, title_w).absolute(x, 35.));
    if let Some(line) = &ed.timeline {
        if let Some((_, version)) = previous {
            let active = ed.editable() && !line.edited();
            let tip = if active {
                "回到这版的原片，恢复已保存的时点和环境声。继续保存会再添一版。"
            } else {
                "请先撤销当前修改，再从原片重调。"
            };
            let label = format!("从 V{version} 重调");
            let button = small("recut-reuse", &label, 112., active, Studio::reuse_recut);
            bar = bar.child(
                paida_ui::hint::<Studio>(button, "recut-reuse", tip)
                    .absolute(right - controls_w - extra, 18.),
            );
        }
        for (name, key, redo, dx) in [
            ("撤销", "recut-undo", false, 0.),
            ("重做", "recut-redo", true, 64.),
        ] {
            bar = bar.child(
                small(
                    key,
                    name,
                    56.,
                    ed.editable() && line.history.available(redo),
                    move |s| {
                        s.recut_history(redo);
                    },
                )
                .absolute(right - controls_w + dx, 18.),
            );
        }
        bar = bar.child(
            small(
                "recut-reset",
                "重置时点",
                94.,
                ed.editable()
                    && line.draft.timing != Timing::new(line.source.frames, line.source.fps),
                |s| s.recut_change(|timing| *timing = Timing::new(timing.frames, timing.fps)),
            )
            .absolute(right - 94., 18.),
        );
    }
    bar
}

fn footer(s: &Studio, ed: &Editor, w: f32) -> El {
    let pad = space::XL;
    let bar = el().size(w, 68.).fill(c(tone::PANEL)).child(rect(
        0.,
        0.,
        w,
        space::HAIR,
        0.,
        tone::EDGE_SOFT,
    ));
    let line =
        |message: &str, color| text(message, font::CONTROL, color, w - 270.).absolute(pad, 23.);
    if ed.discard {
        let (reason, button) = match ed.exit {
            Some(exit::Exit::Window) => ("放弃未保存的重剪草稿并关闭窗口？", "放弃并关闭"),
            Some(exit::Exit::App) => ("放弃未保存的重剪草稿并退出拍嗒？", "放弃并退出"),
            None => ("放弃本次调时和换声？已导入的音频会留在画布上。", "放弃草稿"),
        };
        return bar
            .child(line(reason, tone::INK).role("status").label(reason))
            .child(
                kit::button(
                    "recut-discard",
                    button,
                    96.,
                    metrics::ROW,
                    false,
                    true,
                    Studio::discard_recut,
                )
                .radius(radius::PANEL)
                .absolute(w - 238., 16.),
            )
            .child(
                kit::button(
                    "recut-continue",
                    "继续调整",
                    104.,
                    metrics::ROW,
                    true,
                    true,
                    Studio::resume_recut,
                )
                .radius(radius::PANEL)
                .absolute(w - pad - 104., 16.),
            );
    }
    if let Some(pending) = ed.pending {
        let stopping = s
            .jobs
            .receipt(pending.id())
            .is_some_and(|r| r.status == "stopping");
        let status = if stopping {
            "正在停止，已保留草稿"
        } else if ed.exit.is_some() {
            "本机任务还在处理，请等待完成或先停止，再关闭窗口。"
        } else if matches!(pending, Pending::Import(_)) {
            "正在导入环境声到当前画布…"
        } else {
            "正在本机重剪并核对音轨，完成后会打开对比页…"
        };
        return bar
            .child(
                line(status, tone::INK)
                    .key("recut-progress")
                    .role("status")
                    .label(status),
            )
            .child(
                kit::button(
                    "recut-stop",
                    "停止",
                    84.,
                    metrics::ROW,
                    false,
                    !stopping,
                    |s: &mut Studio, _| s.cancel_recut(),
                )
                .radius(radius::PANEL)
                .absolute(w - pad - 84., 16.),
            );
    }
    let result = ed.ready(s);
    let message = ed.error.as_ref().or_else(|| result.as_ref().err());
    let changed = ed
        .timeline
        .as_ref()
        .is_some_and(|line| line.draft.timing.changed());
    let summary = if changed {
        "已调整动作时点"
    } else {
        "原片时点不变"
    };
    let (message, color) = match message {
        Some(err) => (
            err.clone(),
            if ed.error.is_some() {
                tone::WARNING
            } else {
                tone::SECONDARY
            },
        ),
        None => {
            let name = ed
                .timeline
                .as_ref()
                .and_then(|line| line.draft.sound)
                .and_then(|v| s.board.get(v.node))
                .map_or("环境声", |n| n.title.as_str());
            (format!("{summary}，用「{name}」替换整条音轨"), tone::INK)
        }
    };
    bar.child(
        text(&message, font::CONTROL, color, w - 218.)
            .key("recut-status")
            .role("status")
            .label(message)
            .absolute(pad, 12.),
    )
    .child(
        text(
            "只在本机追加候选，确认选片后才会更换主片。",
            font::CAPTION,
            tone::LESS,
            w - 218.,
        )
        .absolute(pad, 37.),
    )
    .child(
        kit::button(
            "recut-save",
            "保存为新候选",
            144.,
            metrics::COMMAND,
            true,
            result.is_ok(),
            |s: &mut Studio, _| s.save_recut(),
        )
        .radius(radius::PANEL)
        .absolute(w - pad - 144., 14.),
    )
}

pub(in crate::studio) fn draw(
    s: &Studio,
    ed: &Editor,
    w: f32,
    h: f32,
    insets: rune::ChromeInsets,
) -> El {
    let compact = h < 690. || w < 960.;
    let pad = if compact { space::SM } else { space::XL };
    let gap = if compact { space::SM } else { space::MD };
    let width = (w - 2. * pad).min(1680.);
    let side = (width * 0.32).clamp(328., 426.);
    let left = width - gap - side;
    let x = (w - width) * 0.5;
    let y = 64. + gap;
    let body = h - 132. - gap * 2.;
    let mut page = el()
        .key("recut-editor")
        .size(w, h)
        .fill(c(tone::BG))
        .instant_changes()
        .child(header(s, ed, w, insets).absolute(0., 0.));
    let Some(line) = &ed.timeline else {
        let waiting = ed.probe.is_some();
        let label = ed
            .error
            .as_deref()
            .unwrap_or("正在核对原片的帧率和画面时间戳…");
        page = page.child(
            center(
                label,
                font::SECTION,
                if waiting { tone::LESS } else { tone::INK },
                width,
                36.,
            )
            .key(if waiting {
                "recut-probe"
            } else {
                "recut-unavailable"
            })
            .role("status")
            .label(label.to_owned())
            .absolute(x, h * 0.5 - 30.),
        );
        if !waiting {
            let target = ed.target;
            page = page.child(
                small("recut-retry", "重新核验", 112., true, move |s| {
                    let reuse = s.recut.as_mut().and_then(|e| e.reuse.take());
                    s.close_recut(true);
                    s.open_recut(target);
                    if let Some(ed) = &mut s.recut {
                        ed.reuse = reuse;
                    }
                })
                .absolute((w - 112.) * 0.5, h * 0.5 + 18.),
            );
        }
        return page;
    };
    let sound_h = ((body - gap) * 0.43).clamp(169., 278.);
    let control_h = (body - gap - sound_h).min(372.);
    let sx = x + left + gap;
    let sy = y + control_h + gap;
    page = page
        .child(film::view(s, ed, &line.draft.timing, left, body).absolute(x, y))
        .child(controls::view(ed, &line.draft.timing, side, control_h).absolute(sx, y))
        .child(sounds::view(s, ed, &line.draft, side, sound_h).absolute(sx, sy));
    if ed.pending.is_some() || ed.discard {
        page = el().size(w, h).child(page.inert()).child(
            el().size(w, h - 68.)
                .absolute(0., 0.)
                .hit()
                .fill(c(tone::BG).alpha(0.35)),
        );
    }
    page.child(footer(s, ed, w).absolute(0., h - 68.))
}
