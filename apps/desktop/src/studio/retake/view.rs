//! Paida 05 review view: full-width chrome, large player and one property column.
use super::{controller::Field, *};
use paida_ui::{
    controls as kit,
    paint::{caption, center, label, rect, text_viewport},
};
use rune::text_input;
use tone::{font, metrics, radius, space};

mod monitor;

fn text(value: impl Into<String>, size: f32, tone: tone::Swatch, w: f32) -> El {
    label(value, size, tone)
        .single_line()
        .max_w(w.max(1.))
        .truncate_fade()
}
fn btn(key: &str, title: &str, w: f32, enabled: bool, run: impl Fn(&mut Studio) + 'static) -> El {
    kit::button(
        key,
        title,
        w,
        metrics::HIT,
        false,
        enabled,
        move |s: &mut Studio, _| run(s),
    )
    .radius(radius::ELEMENT)
}
fn option(
    key: &str,
    title: &str,
    w: f32,
    selected: bool,
    run: impl Fn(&mut Studio) + 'static,
) -> El {
    let accent = if selected {
        tone::ACCENT_SOFT
    } else {
        tone::PAPER
    };
    let over = if selected {
        tone::ACCENT_ACTIVE
    } else {
        tone::ROW.hover
    };
    let fg = if selected { tone::BLUE } else { tone::INK };
    kit::action(key, title, w, metrics::HIT, move |s: &mut Studio, _| run(s))
        .radius(radius::ELEMENT)
        .fill(c(accent))
        .hover_fill(c(over))
        .press_fill(c(tone::ROW.pressed))
        .label(if selected {
            format!("{title}，已选")
        } else {
            title.to_string()
        })
        .center()
        .child(caption(title, font::BODY, font::MEDIUM, fg))
}
fn header(s: &Studio, ed: &Editor, w: f32, insets: rune::ChromeInsets) -> El {
    let x = insets.leading.max(if cfg!(target_os = "macos") {
        90.
    } else {
        space::LG
    });
    let right = w - insets.trailing.max(if cfg!(target_os = "windows") {
        184.
    } else {
        space::LG
    });
    let v = ed.base.version(s);
    let name = &s.board.nodes[&ed.base.target.node].title;
    let summary = ed.base.info.as_ref().map_or_else(
        || "核对原片".to_owned(),
        |info| {
            format!(
                "{} × {}   ·   {} fps   ·   {:.3} 秒",
                ed.base.clip.width,
                ed.base.clip.height,
                info.fps,
                info.frames as f64 / info.fps as f64
            )
        },
    );
    let col = (right - x - 344.).max(130.);
    el().size(w, 64.)
        .child(rect(0., 63., w, space::HAIR, 0., tone::EDGE_SOFT))
        .child(
            btn("retake-back", "返回对比", 88., ed.ready(s), |s| {
                s.retake_back(false)
            })
            .absolute(x, space::MD),
        )
        .child(
            caption(
                format!("局部重拍   ·   V{v}   {name}"),
                font::SECTION,
                font::MEDIUM,
                tone::INK,
            )
            .max_w(col)
            .single_line()
            .truncate_fade()
            .absolute(x + 105., 10.),
        )
        .child(text(summary, font::CAPTION, tone::LESS, col).absolute(x + 105., 35.))
        .child(
            option(
                "retake-new",
                "新建补拍",
                101.,
                ed.page == Page::Prepare,
                |s| s.retake_switch(Page::Prepare),
            )
            .absolute(right - 221., space::MD),
        )
        .child(
            option(
                "retake-assemble",
                "使用已有素材",
                112.,
                ed.page == Page::Assemble,
                |s| s.retake_switch(Page::Assemble),
            )
            .absolute(right - 112., space::MD),
        )
}

fn field(ed: &Editor, which: Field, w: f32, h: f32) -> El {
    let f = match which {
        Field::First => &ed.base.marks.first,
        Field::Last => &ed.base.marks.last,
        Field::PatchFirst => &ed.patch.as_ref().unwrap().marks.first,
        Field::PatchLast => &ed.patch.as_ref().unwrap().marks.last,
        Field::Prompt => &ed.prompt,
    };
    let focus = if f.focused { tone::FOCUS } else { tone::PAPER };
    let long = which == Field::Prompt;
    let hint = if long {
        "描述要改变的动作、表情或镜头…"
    } else {
        "帧号"
    };
    let input = text_input(f, TextStyle::new(font::CONTROL, font::NORMAL))
        .key(which.key())
        .label(which.title().to_owned())
        .on_edit_opt(move |s: &mut Studio| which.field(s.retake.as_mut()?))
        .color(c(tone::INK))
        .caret(c(tone::BLUE), c(tone::SELECTION))
        .placeholder(hint, c(tone::PLACEHOLDER));
    let input = if long {
        text_viewport("retake-prompt-scroll", input, w - 22., h - 16.).absolute(11., 8.)
    } else {
        input
            .single_line()
            .size(w - 20., 20.)
            .absolute(10., (h - 20.) * 0.5)
    };
    el().size(w, h)
        .radius(radius::ELEMENT)
        .fill(c(tone::PAPER))
        .hover_fill(c(tone::ROW.hover))
        .border(space::HAIR, c(focus))
        .child(input)
}

fn heading(title: &str, w: f32) -> El {
    caption(title, font::CONTROL, font::MEDIUM, tone::INK)
        .max_w(w)
        .single_line()
}
fn selected_line(ed: &Editor, w: f32) -> El {
    let mut row = el()
        .size(w, 98.)
        .child(heading("原片替换范围", w * 0.51).absolute(0., 0.))
        .child(text("从 0 开始，含末帧", font::CAPTION, tone::LESS, 136.).absolute(w - 125., 0.));
    let bw = (w - 12.) * 0.5;
    for (i, which) in [Field::First, Field::Last].into_iter().enumerate() {
        let x = i as f32 * (bw + 12.);
        row = row
            .child(
                text(
                    if i == 0 { "起帧" } else { "末帧" },
                    font::BODY,
                    tone::SECONDARY,
                    34.,
                )
                .absolute(x, 40.),
            )
            .child(field(ed, which, bw - 38., 34.).absolute(x + 38., 31.));
    }
    let detail = ed.base.range().and_then(|(a, b)| {
        let fps = f64::from(ed.base.verified()?.fps);
        Ok(format!(
            "{:.3} – {:.3} 秒   ·   {} 帧   ·   {:.3} 秒",
            a as f64 / fps,
            b as f64 / fps,
            b - a,
            (b - a) as f64 / fps
        ))
    });
    let color = if detail.is_ok() {
        tone::BLUE
    } else {
        tone::WARNING
    };
    let msg = detail.unwrap_or_else(|err| err);
    row.child(
        text(&msg, font::BODY, color, w)
            .key("retake-span")
            .role("status")
            .label(msg)
            .absolute(0., 74.),
    )
}

fn toggle_chip(
    key: &str,
    title: &str,
    tip: &str,
    w: f32,
    on: bool,
    run: impl Fn(&mut Studio) + 'static,
) -> El {
    let fg = if on { tone::BLUE } else { tone::SECONDARY };
    let chip = kit::action(key, tip, w, 28., move |s: &mut Studio, _| run(s))
        .role("checkbox")
        .checked(on)
        .radius(radius::ELEMENT)
        .fill(c(if on { tone::ACCENT_SOFT } else { tone::PAPER }))
        .hover_fill(c(if on {
            tone::ACCENT_ACTIVE
        } else {
            tone::ROW.hover
        }))
        .press_fill(c(tone::ROW.pressed))
        .border(space::HAIR, c(if on { tone::BLUE } else { tone::EDGE }))
        .child(
            rune::row()
                .size(w, 28.)
                .px(space::XS)
                .gap(space::XXS)
                .items_center()
                .child(if on {
                    paida_ui::glyph::scaled("check", 12., tone::BLUE).shrink_by(0.)
                } else {
                    el().size(12., 12.)
                        .radius(3.)
                        .border(space::HAIR, c(tone::EDGE_STRONG))
                        .shrink_by(0.)
                })
                .child(
                    caption(title, font::CAPTION, font::MEDIUM, fg)
                        .max_w((w - 28.).max(24.))
                        .single_line()
                        .truncate_fade(),
                ),
        );
    paida_ui::hint::<Studio>(chip, key, tip)
}

fn draft(s: &Studio, ed: &Editor, w: f32, h: f32) -> El {
    let cell = (w - 12.) / 3.;
    let mut root = el()
        .size(w, h)
        .child(heading("提取画面参考", w).absolute(0., 0.));
    for (i, (value, key, name)) in [
        (Guide::Pair, "retake-pair", "首尾帧"),
        (Guide::First, "retake-first-only", "仅首帧"),
        (Guide::Reference, "retake-reference", "全能参考"),
    ]
    .into_iter()
    .enumerate()
    {
        root = root.child(
            option(key, name, cell, ed.guide == value, move |s| {
                if let Some(e) = &mut s.retake {
                    e.guide = value;
                    e.error = None;
                }
            })
            .absolute((cell + 6.) * i as f32, 26.),
        );
    }
    let span = ed.base.range().ok();
    let first = span.map_or(0, |r| r.0);
    let end = span.map_or(0, |r| r.1);
    let total = ed.base.info.as_ref().map_or(0, |s| s.frames);
    let half = (w - 8.) * 0.5;
    let head = if ed.use_previous && first > 0 {
        "前一帧"
    } else {
        "起帧"
    };
    let last = if ed.use_next && end < total {
        "后一帧"
    } else {
        "末帧"
    };
    if let Ok((a, b)) = ed.anchors() {
        let start = format!("{head} · {a}");
        root = root.child(
            paida_ui::hint::<Studio>(
                btn("retake-from-prev", &start, half, first > 0, |s| {
                    let chosen = if let Some(e) = s.retake.as_mut() {
                        e.use_previous = !e.use_previous;
                        e.anchors().ok().map(|v| v.0)
                    } else {
                        None
                    };
                    s.retake_show(false, chosen);
                }),
                "retake-from-prev",
                "切换补拍起帧与前一帧，预览实际参考图",
            )
            .absolute(0., 68.),
        );
        if let Some(b) = b {
            root = root.child(
                paida_ui::hint::<Studio>(
                    btn(
                        "retake-to-next",
                        &format!("{last} · {b}"),
                        half,
                        end < total,
                        |s| {
                            let chosen = if let Some(e) = s.retake.as_mut() {
                                e.use_next = !e.use_next;
                                e.anchors().ok().and_then(|v| v.1)
                            } else {
                                None
                            };
                            s.retake_show(false, chosen);
                        },
                    ),
                    "retake-to-next",
                    "切换补拍末帧与后一帧，预览实际参考图",
                )
                .absolute(half + 8., 68.),
            )
        }
    }
    let mut next_y = 104.;
    if ed.guide == Guide::Reference {
        root = root.child(
            toggle_chip(
                "retake-anchored-reference",
                "同时锁定起/收幅锚点",
                "在全能参考模式下同时锁定起/收幅构图，回画布可叠加锁定包与 3D 动作视频",
                w,
                ed.anchored_reference,
                |s| {
                    if let Some(e) = &mut s.retake {
                        e.anchored_reference = !e.anchored_reference;
                        e.dirty = true;
                        e.error = None;
                    }
                },
            )
            .absolute(0., next_y),
        );
        next_y += 32.;
    }
    let pack_tip = match ed.master_pack_name(s) {
        Some(name) => format!("继承原片锁定包「{name}」，保持角色、场景与道具连续性"),
        None => "原片若绑定一致性锁定包，补拍草稿将自动继承".into(),
    };
    root = root
        .child(
            toggle_chip(
                "retake-inherit-continuity",
                "继承原片锁定包",
                &pack_tip,
                half,
                ed.inherit_continuity,
                |s| {
                    if let Some(e) = &mut s.retake {
                        e.inherit_continuity = !e.inherit_continuity;
                        e.dirty = true;
                        e.error = None;
                    }
                },
            )
            .absolute(0., next_y),
        )
        .child(
            toggle_chip(
                "retake-no-onscreen-text",
                "防画面文字",
                "启用防误生文字双保险，避免补拍画面误生字幕或标题文字",
                half,
                ed.no_onscreen_text,
                |s| {
                    if let Some(e) = &mut s.retake {
                        e.no_onscreen_text = !e.no_onscreen_text;
                        e.dirty = true;
                        e.error = None;
                    }
                },
            )
            .absolute(half + 8., next_y),
        );
    next_y += 33.;
    let tip = match ed.guide {
        Guide::Pair => "点帧号可切换到相邻画面。请避开跨场切镜。",
        Guide::Reference if ed.anchored_reference => {
            "锁定起/收幅构图，回画布可叠加锁定包与 3D 动作视频。"
        }
        Guide::Reference => "画面只供参考，回画布可再添加人物或动作。",
        Guide::First => "约束起幅，接下来的动作由提示词引导。",
    };
    let track = s
        .board
        .get(ed.base.target.node)
        .and_then(|n| n.dialogue.as_deref())
        .filter(|t| !t.lines.is_empty());
    if let Some(track) = track {
        let mut dlg_col = rune::col()
            .w(w)
            .gap(space::XXS)
            .shrink_by(0.)
            .child(heading("按对白句快速定位区间", w));
        for (idx, line) in track.lines.iter().take(4).enumerate() {
            let lid = line.line_id;
            let active = ed.dialogue_line_id == Some(lid);
            let frames_hint = ed
                .dialogue_line_frames(s, lid)
                .map(|(a, b)| {
                    let kf = match ed.base.hits_keyframe_boundary(a, b) {
                        Some(true) => "I帧无损",
                        Some(false) => "重编边界",
                        None => "区间",
                    };
                    format!("{a}–{}f · {kf}", b.saturating_sub(1))
                })
                .unwrap_or_default();
            let snippet: String = line.text.chars().take(12).collect();
            let title = format!("#{} {} · {frames_hint}", idx + 1, snippet);
            dlg_col = dlg_col.child(
                option(&format!("retake-dialogue-line-{lid}"), &title, w, active, move |s| {
                    s.retake_select_dialogue_line(lid);
                }),
            );
        }
        let first_bound = ed
            .dialogue_line_id
            .or_else(|| {
                track
                    .lines
                    .iter()
                    .find(|l| !l.muted && s.session.resolve_line_audio_node(l).is_some())
                    .map(|l| l.line_id)
            });
        let lip_tip = if first_bound.is_some() {
            "开启后自动裁剪对齐该句驱动 WAV 并启用口型同步（LipSync）"
        } else {
            "需先在「台词调整」为对白句绑定可用音频"
        };
        let lip_chip = toggle_chip(
            "retake-lip-sync-toggle",
            "口型驱动补拍（绑定该句对白 WAV）",
            lip_tip,
            w,
            ed.lip_sync,
            move |s| {
                if let Some(e) = &mut s.retake {
                    if !e.lip_sync {
                        if e.dialogue_line_id.is_none() {
                            e.dialogue_line_id = first_bound;
                        }
                        if e.dialogue_line_id.is_some() {
                            e.lip_sync = true;
                            e.guide = Guide::Reference;
                            e.anchored_reference = true;
                        } else {
                            e.error = Some("请先为对白句绑定音频后再开启口型驱动补拍".into());
                        }
                    } else {
                        e.lip_sync = false;
                    }
                    e.dirty = true;
                }
            },
        );
        dlg_col = dlg_col.child(lip_chip);
        let dlg_h = 24. + track.lines.len().min(4) as f32 * 38. + 34.;
        root = root.child(dlg_col.absolute(0., next_y));
        next_y += dlg_h + 6.;
    }
    let prompt_y = next_y + 46.;
    let content_h = (prompt_y + 72.).max(h);
    let inner_body = root
        .size(w, content_h)
        .shrink_by(0.)
        .child(text(tip, font::CAPTION, tone::LESS, w).absolute(0., next_y))
        .child(heading("补拍要求", w).absolute(0., next_y + 22.))
        .child(
            field(ed, Field::Prompt, w, (content_h - prompt_y).max(52.)).absolute(0., prompt_y),
        );
    rune::col()
        .key("retake-prepare-scroll")
        .size(w, h)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT)
        .child(inner_body)
}
fn assembly(s: &Studio, ed: &Editor, w: f32, h: f32) -> El {
    let options = ed.available(s);
    let mut root = el()
        .size(w, h)
        .child(heading("补拍素材", w).absolute(0., 0.));
    let title = if let Some(t) = &ed.patch {
        s.board
            .get(t.target.node)
            .map(|n| format!("{}   ·   V{}", node_label(n), t.version(s)))
            .unwrap_or_else(|| "节点已移除".into())
    } else {
        "画布上暂无其他视频".into()
    };
    let cycle = options.len() > 1 || ed.patch.as_ref().is_some_and(|p| !p.valid(s));
    root = root
        .child(
            text(&title, font::CONTROL, tone::INK, w - 94.)
                .key("retake-material")
                .role("status")
                .label(title)
                .absolute(0., 34.),
        )
        .child(
            btn("retake-prev", "上版", 44., cycle, |s| s.retake_cycle(-1)).absolute(w - 92., 26.),
        )
        .child(
            btn("retake-next", "下版", 44., cycle, |s| s.retake_cycle(1)).absolute(w - 44., 26.),
        );
    let Some(t) = &ed.patch else {
        return root.child(
            text(
                "先新建补拍，或将拍好的素材导入当前画布。",
                font::BODY,
                tone::LESS,
                w,
            )
            .absolute(0., 78.),
        );
    };
    let Some(source) = &t.info else {
        return root.child(
            text(
                t.error.as_deref().unwrap_or("正在读取补拍素材…"),
                font::BODY,
                tone::LESS,
                w,
            )
            .absolute(0., 78.),
        );
    };
    let half = (w - 10.) * 0.5;
    for (i, which) in [Field::PatchFirst, Field::PatchLast]
        .into_iter()
        .enumerate()
    {
        let x = i as f32 * (half + 10.);
        root = root
            .child(
                text(
                    if i == 0 { "起帧" } else { "末帧" },
                    font::BODY,
                    tone::SECONDARY,
                    34.,
                )
                .absolute(x, 85.),
            )
            .child(field(ed, which, half - 38., 34.).absolute(x + 38., 76.));
    }
    root = root.child(
        text(
            format!(
                "{} × {}   ·   {} fps   ·   共 {} 帧",
                t.clip.width, t.clip.height, source.fps, source.frames
            ),
            font::BODY,
            tone::LESS,
            w,
        )
        .absolute(0., 119.),
    );
    for (i, (value, key, name)) in [
        (RetakeFit::Stretch, "retake-stretch", "适配时长"),
        (RetakeFit::Exact, "retake-exact", "逐帧替换"),
    ]
    .into_iter()
    .enumerate()
    {
        root = root.child(
            option(key, name, half, ed.fit == value, move |s| {
                if let Some(e) = &mut s.retake {
                    e.fit = value;
                    e.error = None;
                }
            })
            .absolute(i as f32 * (half + 10.), 153.),
        );
    }
    let note = if ed.fit == RetakeFit::Stretch {
        "保留素材首尾，按比例取帧。"
    } else {
        "素材与原片需要同帧率、同帧数。"
    };
    root = root
        .child(text(note, font::CAPTION, tone::LESS, w).absolute(0., 195.))
        .child(heading("音轨合并方式", w).absolute(0., 222.));
    for (i, (mode, key, name, enabled)) in [
        (
            RetakeAudioMode::KeepOriginal,
            "retake-audio-keep",
            "保留原片音轨",
            true,
        ),
        (
            RetakeAudioMode::ReplaceWindowFromPatch,
            "retake-audio-replace",
            "替换选区音轨",
            source.has_audio,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let tip = if mode == RetakeAudioMode::KeepOriginal {
            "逐包无损保留原片 AAC 音轨，只换画面"
        } else if source.has_audio {
            "仅替换选区为补拍音轨，区间外原音逐采样点无损"
        } else {
            "补拍素材缺少音轨，无法替换选区音轨"
        };
        let opt = option(key, name, half, ed.audio_mode == mode, move |s| {
            if enabled && let Some(e) = &mut s.retake {
                e.audio_mode = mode;
                e.dirty = true;
                e.error = None;
            }
        })
        .disabled(!enabled);
        root = root.child(
            paida_ui::hint::<Studio>(opt, key, tip).absolute(i as f32 * (half + 10.), 248.),
        );
    }
    let audio_note = if ed.audio_mode == RetakeAudioMode::ReplaceWindowFromPatch {
        "区间外原音逐采样点无损，仅替换选区对白（48 kHz）。"
    } else {
        "逐包无损保留原片音轨，不改动原始声音。"
    };
    root = root.child(text(audio_note, font::CAPTION, tone::LESS, w).absolute(0., 288.));
    if h > 332.
        && let (Ok((a, b)), Ok((x, y))) = (ed.base.range(), t.range())
    {
        root = root.child(
            text(
                format!("素材 {} 帧  →  原片 {} 帧", y - x, b - a),
                font::CONTROL,
                tone::BLUE,
                w,
            )
            .key("retake-conversion")
            .absolute(0., 314.),
        );
    }
    root
}
fn side(s: &Studio, ed: &Editor, w: f32, h: f32) -> El {
    let pad = if h < 450. { space::MD } else { space::LG };
    let inner = w - 2. * pad;
    let y = pad + 117.;
    let bottom = h - y - pad;
    let section = if ed.page == Page::Prepare {
        draft(s, ed, inner, bottom)
    } else {
        assembly(s, ed, inner, bottom)
    };
    el().size(w, h)
        .radius(radius::TILE)
        .fill(c(tone::PANEL))
        .child(selected_line(ed, inner).absolute(pad, pad))
        .child(rect(
            pad,
            pad + 102.,
            inner,
            space::HAIR,
            0.,
            tone::EDGE_SOFT,
        ))
        .child(section.absolute(pad, y))
}
fn footer(s: &Studio, ed: &Editor, w: f32) -> El {
    let pad = space::LG;
    let root = el().size(w, 64.).fill(c(tone::PANEL)).child(rect(
        0.,
        0.,
        w,
        space::HAIR,
        0.,
        tone::EDGE_SOFT,
    ));
    let line = |msg: &str, color| {
        text(msg, font::CONTROL, color, w - 292.)
            .key("retake-status")
            .label(msg.to_owned())
            .role("status")
            .absolute(pad, 22.)
    };
    if ed.task.is_some() {
        return root
            .child(line(
                if ed.page == Page::Prepare {
                    "正在提取参考，尚未发单…"
                } else {
                    "正在本地合成整片候选…"
                },
                tone::INK,
            ))
            .child(
                btn("retake-cancel", "停止", 92., true, Studio::retake_cancel)
                    .absolute(w - pad - 92., space::MD),
            );
    }
    if ed.discard {
        return root
            .child(line("放弃尚未保存的补拍设置？", tone::INK))
            .child(
                kit::button(
                    "retake-resume",
                    "继续调整",
                    109.,
                    metrics::HIT,
                    false,
                    true,
                    |s: &mut Studio, tx| s.resolve_retake_exit(false, tx),
                )
                .absolute(w - pad - 234., space::MD),
            )
            .child(
                kit::button(
                    "retake-discard",
                    if ed.exiting.is_some() {
                        "放弃并退出"
                    } else {
                        "放弃草稿"
                    },
                    108.,
                    metrics::HIT,
                    false,
                    true,
                    |s: &mut Studio, tx| s.resolve_retake_exit(true, tx),
                )
                .absolute(w - pad - 108., space::MD),
            );
    }
    let (verdict, action, hint) = match ed.page {
        Page::Prepare => (
            ed.prepare().map(|_| ()),
            "创建补拍镜头",
            "仅提取参考图。回画布确认提示词和模型后，点生成直接提交。",
        ),
        Page::Assemble => (
            ed.recipe(s).map(|_| ()),
            "合成候选",
            if ed.audio_mode == RetakeAudioMode::ReplaceWindowFromPatch {
                "替换选区为补拍音轨，区间外原音逐采样无损、画面逐包无损。主片不变。"
            } else if ed.base.info.as_ref().is_some_and(|a| a.has_audio) {
                "只换画面，保留整片时长和原声。对比选用前主片不变。"
            } else {
                "保留整片时长和静音。对比选用前主片不变。"
            },
        ),
    };
    let error = ed.error.as_ref().or(verdict.as_ref().err());
    root.child(line(
        error.map(String::as_str).unwrap_or(hint),
        if error.is_some() {
            tone::WARNING
        } else {
            tone::LESS
        },
    ))
    .child(
        kit::button(
            "retake-submit",
            action,
            144.,
            36.,
            true,
            verdict.is_ok(),
            |s: &mut Studio, _| s.retake_submit(),
        )
        .radius(radius::CONTROL)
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
    let pad = if w < 1000. || h < 670. {
        space::SM
    } else {
        space::XL
    };
    let all = (w - 2. * pad).min(1680.);
    let aside = (all * 0.32).clamp(329., 431.);
    let x = (w - all) * 0.5;
    let y = 64. + pad;
    let body = h - 128. - 2. * pad;
    let mut page = el()
        .key("retake-editor")
        .size(w, h)
        .fill(c(tone::BG))
        .instant_changes()
        .child(header(s, ed, w, insets).absolute(0., 0.));
    if ed.base.info.is_some() {
        page = page
            .child(monitor::draw(s, ed, all - aside - pad, body).absolute(x, y))
            .child(side(s, ed, aside, body).absolute(x + all - aside, y));
    } else {
        let msg = ed
            .base
            .error
            .as_deref()
            .unwrap_or("正在核对原片的帧率和音轨…");
        page = page.child(
            center(msg, font::SECTION, tone::LESS, w, 50.)
                .key("retake-probe")
                .role("status")
                .label(msg.to_owned())
                .absolute(0., h * 0.5 - 25.),
        );
    }
    if ed.discard || ed.task.is_some() {
        page = el().size(w, h).child(page.inert()).child(
            el().size(w, h - 64.)
                .absolute(0., 0.)
                .hit()
                .fill(c(tone::BG).alpha(0.35)),
        );
    }
    page.child(footer(s, ed, w).absolute(0., h - 64.))
}
