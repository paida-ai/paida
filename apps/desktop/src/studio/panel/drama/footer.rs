use super::*;
use crate::studio::services::shot_ui;
use composer::{ResolvedMedia, resolve_media};
use draw::{action, item_text, symbol, toggle};
use paida_core::render::VideoMode;
use paida_generation::{AudioControl, Capability};

pub(super) fn supports_mode(s: &Studio, n: &Node, rm: &ResolvedMedia<'_>, mode: VideoMode) -> bool {
    s.draft
        .prefs_for(n.id)
        .and_then(|p| p.alternate.as_ref())
        .is_some_and(|p| p.settings.video_mode == mode)
        || rm
            .profile
            .zip(rm.model.as_ref())
            .is_some_and(|(p, m)| shot_ui::mode_available(p, &m.id, mode))
}

pub(super) fn toggle_audio(s: &mut Studio, id: Id) {
    let Some(n) = s.board.get(id) else {
        return;
    };
    let rm = resolve_media(s, n);
    if n.kind != Kind::Video || !rm.audio_toggle() {
        return;
    }
    let next = !rm.tuple.generate_audio.unwrap_or(false);
    s.pin_node_model(id);
    s.draft.prefs_mut(id).generate_audio = Some(next);
}

fn blocked(s: &Studio, n: &Node, rm: &ResolvedMedia<'_>) -> Option<&'static str> {
    let id = n.id;
    if s.checking_media(id) {
        return Some("正在检查参考素材");
    }
    let empty =
        composer::prompt_text(s, n).trim().is_empty() && s.session.linked_texts(id).is_empty();
    if n.kind == Kind::Video && s.session.jobs.generating_all(id).len() >= 4 {
        return Some("已有四个候选在生成");
    }
    if n.kind == Kind::Video
        && let Some(reason) = composer::keyframes::invalid_frame(s, n.id)
    {
        return Some(reason);
    }
    if empty && n.image.is_none() && s.session.linked_images(id).is_empty() {
        return Some("请输入提示词或添加参考素材");
    }
    if rm.model.is_none() {
        return Some("请先选择可用模型");
    }
    if rm.typed() && rm.spec.is_none() {
        return Some("当前模型不支持这组参考，请调整素材或更换模型");
    }
    if let Some(issue) = s.director_reuse_issue(id) {
        return Some(issue);
    }
    if matches!(
        rm.cap,
        Capability::FirstLastFrame | Capability::ImageToVideo
    ) && s
        .draft
        .prefs_for(id)
        .is_some_and(|p| p.video_mode == VideoMode::FirstLastFrame)
    {
        if composer::keyframes::has_missing_first_frame(s, id) {
            return Some("请先选择首帧");
        }
        if rm.typed() && rm.cap == Capability::FirstLastFrame && rm.counts.images < 2 {
            return Some("当前模型还需要尾帧");
        }
    }
    if rm.typed()
        && rm.cap == Capability::ReferenceToVideo
        && rm.counts.images + rm.counts.videos + rm.counts.audios == 0
    {
        return Some("请添加图片、视频或音频参考");
    }
    None
}

pub(super) fn trigger(
    s: &Studio,
    key: &str,
    title: &str,
    width: f32,
    which: NodePopover,
    compact: bool,
) -> El {
    let active = s.draft.popover == Some(which);
    let mut line = row().size(width, metrics::HIT).gap(space::XXS).center();
    let cap = if compact { width - 8. } else { width - 24. };
    let visible = if which == NodePopover::Model {
        shot_ui::model_caption(title, cap / 0.89)
    } else {
        title.to_owned()
    };
    line = line.child(item_text(visible, font::CAPTION, ink::INK).max_w(cap));
    if !compact {
        line = line.child(symbol("down-small", font::CONTROL, ink::INK));
    }
    action(
        key,
        title,
        width,
        metrics::HIT,
        active,
        None,
        move |s, tx| toggle(s, which, tx),
    )
    .child(line)
}

fn menu_tool(s: &Studio, menu: Menu, icon: &str, title: &str) -> El {
    let which = NodePopover::Drama(menu);
    action(
        menu.key(),
        title,
        34.,
        metrics::HIT,
        s.draft.popover == Some(which),
        None,
        move |s, tx| toggle(s, which, tx),
    )
    .center()
    .child(symbol(icon, font::TITLE, ink::INK))
}

pub(super) fn format_label(s: &Studio, id: Id, rm: &ResolvedMedia<'_>) -> String {
    let mut parts = Vec::new();
    let ratio = s
        .draft
        .prefs_for(id)
        .and_then(|p| p.aspect_ratio.as_deref())
        .or(rm.inherited_ratio)
        .or_else(|| {
            (!rm.cap.video())
                .then_some(rm.tuple.aspect_ratio.as_deref())
                .flatten()
        });
    parts.push(ratio.unwrap_or("自动").to_owned());
    if let Some(res) = &rm.tuple.resolution {
        parts.push(res.to_uppercase());
    } else if let Some(d) = rm.spec.as_ref().and_then(|f| f.dimensions) {
        parts.push(format!("{}×{}", d.width, d.height));
    }
    if let Some(seconds) = rm.tuple.seconds {
        parts.push(format!("{seconds}s"));
    }
    if !rm.typed() && rm.count > 1 {
        parts.push(format!("{}份", rm.count));
    }
    if parts.len() == 1 && rm.model.is_none() {
        return "镜头参数".into();
    }
    parts.join(" · ")
}

pub(super) fn audio_status(rm: &ResolvedMedia<'_>) -> (bool, Option<&'static str>) {
    let enabled = rm.audio_toggle();
    let on = rm.tuple.generate_audio.unwrap_or_else(|| {
        rm.model
            .as_ref()
            .is_some_and(|model| model.audio_control == AudioControl::AlwaysOn)
    });
    let why = if enabled {
        None
    } else {
        Some(
            match rm
                .spec
                .as_ref()
                .map(|x| x.audio)
                .or_else(|| rm.model.as_ref().map(|x| x.audio_control))
            {
                Some(AudioControl::AlwaysOn) => "成片固定有声，参考声音另选",
                Some(AudioControl::Unsupported) => "模型不支持生成声音",
                _ if on => "成片声音已由模型开启",
                _ => "声音由模型决定，无法独立切换",
            },
        )
    };
    (on, why)
}
fn audio(n: &Node, rm: &ResolvedMedia<'_>, small: bool) -> El {
    let id = n.id;
    let (on, why) = audio_status(rm);
    let enabled = why.is_none();
    let color = if enabled || on { ink::INK } else { ink::MUTED };
    let width = if small { 34. } else { 62. };
    let mut line = row()
        .size(width, metrics::HIT)
        .gap(space::XXS)
        .center()
        .child(symbol(
            if on { "volume" } else { "mute" },
            font::TITLE,
            color,
        ));
    if !small {
        line = line.child(item_text("音频", font::CAPTION, color));
    }
    let label = if !enabled {
        "成片声音"
    } else if on {
        "关闭成片声音"
    } else {
        "开启成片声音"
    };
    action(
        "node-audio-toggle",
        label,
        width,
        metrics::HIT,
        false,
        why,
        move |s, _| toggle_audio(s, id),
    )
    .a11y_selected(on)
    .child(line)
}

pub(in crate::studio::panel) fn footer(
    s: &Studio,
    n: &Node,
    pw: f32,
    ph: f32,
    mut panel: El,
) -> El {
    let y = ph - metrics::HIT - gap(ph);
    let id = n.id;
    let rm = resolve_media(s, n);
    let model = rm
        .model
        .as_ref()
        .map(|m| m.display_name())
        .unwrap_or("选择模型");
    let format = format_label(s, id, &rm);
    let video = n.kind == Kind::Video;
    let mode = s
        .draft
        .prefs_for(id)
        .map(|p| p.video_mode)
        .unwrap_or_default();
    let character = n.role() == crate::canvas::AssetRole::Character;
    let dense = if !video { pw < 700. } else { pw < 788. };
    let tiny = pw < 580.;
    let micro = pw < 425.;
    let x = if tiny { space::XS } else { 17. };
    let submit_x = pw - x - metrics::HIT;
    let mut line = row()
        .key("drama-shot-footer")
        .size(submit_x - x - space::XXS, metrics::HIT)
        .absolute(x, y)
        .items_center();
    if !micro {
        let anchored = video && mode == VideoMode::FirstLastFrame;
        line = line.child(
            action(
                "node-ref-mention",
                "引用画布素材",
                metrics::HIT,
                metrics::HIT,
                s.draft.popover == Some(NodePopover::RefPicker),
                anchored.then_some("首尾帧请使用上方首帧和尾帧位置"),
                move |s, tx| toggle(s, NodePopover::RefPicker, tx),
            )
            .center()
            .child(symbol(
                "at",
                font::TITLE,
                if anchored { ink::PLACEHOLDER } else { ink::INK },
            )),
        );
    }
    let style = s.drama_style().unwrap_or("风格");
    let style_width = if dense {
        78.
    } else {
        (paida_ui::tabs::measure(style) * 0.89 + 13.).clamp(85., 96.)
    };
    if !tiny {
        let width = style_width;
        let which = NodePopover::Drama(Menu::Style);
        line = line.child(
            action(
                Menu::Style.key(),
                "选择提示词风格",
                width,
                metrics::HIT,
                s.draft.popover == Some(which),
                None,
                move |s, tx| toggle(s, which, tx),
            )
            .center()
            .child(item_text(style, font::CAPTION, ink::INK).max_w(width - space::XXS)),
        );
        if s.drama_style().is_some() {
            line = line.child(
                action(
                    "node-style-clear",
                    "清除提示词风格",
                    20.,
                    metrics::HIT,
                    false,
                    None,
                    |s, _| s.set_drama_style(None),
                )
                .center()
                .child(symbol("close", font::BODY, ink::MUTED)),
            );
        } else {
            line = line.child(el().size(20., metrics::HIT).center().child(symbol(
                "down-small",
                font::BODY,
                ink::MUTED,
            )));
        }
    }
    let mode_width = if tiny { 60. } else { 84. };
    let fixed = if tiny {
        if micro && video {
            mode_width + 34.
        } else if micro {
            74.
        } else if video {
            metrics::HIT + mode_width + 34.
        } else {
            66.
        }
    } else if dense {
        if video { 282. } else { 164. }
    } else {
        32. + style_width
            + 20.
            + 102.
            + if video {
                146.
            } else if character {
                94.
            } else {
                0.
            }
    };
    let room = submit_x - x - space::XXS - fixed;
    let desired = (paida_ui::tabs::measure(&format) + 24.).clamp(134., 170.);
    let fw = if micro {
        88.
    } else if tiny {
        (desired - 18.).min((room - 90.).max(100.))
    } else {
        desired.min((room - 106.).max(112.))
    };
    let natural = (paida_ui::tabs::measure(model) * 0.89 + 26.).clamp(122., 214.);
    let mw = natural.min((room - fw).max(54.));
    line = line
        .child(trigger(
            s,
            "pick-provider",
            model,
            mw,
            NodePopover::Model,
            tiny,
        ))
        .child(trigger(
            s,
            "node-params-trigger",
            &format,
            fw,
            NodePopover::Params,
            tiny,
        ));
    if video {
        line = line.child(trigger(
            s,
            "node-video-mode-trigger",
            mode.label(),
            mode_width,
            NodePopover::VideoMode,
            tiny,
        ));
        if !tiny {
            line = line.child(audio(n, &rm, dense));
        }
    }
    if !dense && character {
        let index = super::character::active_board(&s.draft.input.text);
        line = line.child(trigger(
            s,
            Menu::Board.key(),
            super::character::BOARDS[index].0,
            94.,
            NodePopover::Drama(Menu::Board),
            false,
        ));
    }
    if dense {
        line = line.child(menu_tool(s, Menu::Extra, "more", "更多镜头工具"));
    } else {
        if video {
            line = line
                .child(menu_tool(s, Menu::Camera, "camera-box", "运镜提示词"))
                .child(menu_tool(
                    s,
                    Menu::Prompt,
                    "caption-edit",
                    "提示词与模型设置",
                ));
        } else {
            line = line
                .child(menu_tool(s, Menu::Prompt, "book", "提示词与模型设置"))
                .child(menu_tool(s, Menu::Camera, "camera-box", "视角与构图"));
        }
        line = line.child(menu_tool(s, Menu::Polish, "prompt-pen", "补充画面提示词"));
    }
    let stop = !video && s.session.jobs.generating(id).is_some();
    let why = if stop { None } else { blocked(s, n, &rm) };
    let send = submit(
        "generate",
        if stop {
            "停止生成"
        } else {
            if video {
                "生成视频"
            } else {
                "生成图片"
            }
        },
        stop,
        why,
        move |s, _| {
            if s.current() == Some(id) && (video || s.session.jobs.generating(id).is_some() == stop)
            {
                s.canvas_generation_action(id, stop);
            }
        },
    );
    if !tiny && room >= mw + fw + 84. {
        let text = if rm.model.is_none() {
            "未选模型"
        } else if rm.typed() {
            "费用未知"
        } else {
            "查看费用"
        };
        let fee = row()
            .size(82., metrics::HIT)
            .gap(space::XXS)
            .items_center()
            .child(symbol("price", font::CONTROL, ink::INK))
            .child(item_text(text, font::CAPTION, ink::INK));
        panel = panel.child(
            action(
                "shot-price",
                "查看本次生成参数与预计费用",
                82.,
                metrics::HIT,
                false,
                s.checking_media(id).then_some("正在检查参考素材"),
                move |s, tx| {
                    s.open_generation_options(id);
                    tx.instant();
                },
            )
            .child(fee)
            .absolute(submit_x - 83., y),
        );
    }
    panel.child(line).child(send.absolute(submit_x, y))
}

pub(super) fn submit(
    key: &str,
    title: &str,
    stop: bool,
    why: Option<&str>,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    action(key, title, metrics::HIT, metrics::HIT, false, why, run)
        .fill(c(if why.is_some() {
            ink::SEND_DISABLED
        } else {
            ink::INK
        }))
        .radius(radius::TILE)
        .center()
        .child(symbol(
            if stop { "close" } else { "send" },
            font::TITLE,
            if why.is_some() {
                ink::PLACEHOLDER
            } else {
                ink::BAR
            },
        ))
}
