//! 05-baseline aligned video take comparison view (A/B side-by-side and 3-up grid).
//! Preserves existing keys (`close-history`, `prev-take`, `next-take`, `choose-{id}-{chosen}`,
//! `movie-{node}-{take}`, `play-{node}-{take}`) and never displays URLs or host paths.
use super::*;
use crate::video::{Clip, Target};
use paida_ui::{
    appearance::Elevation,
    controls::{self as kit, Style},
    glyph::icon as glyph,
    paint::caption,
    paint::center,
};
use rune::{Cursor, El, SurfaceFit, col, el, row};

fn clip_meta(s: &Studio, clip: &Clip) -> String {
    let mut parts = vec![
        format!("{}×{}", clip.width, clip.height),
        format!("{:.1}s", clip.duration),
    ];
    if let Some(origin) = &clip.generation {
        if let Some(model) = origin.model.as_deref().filter(|m| !m.trim().is_empty()) {
            parts.push(model.trim().to_owned());
        } else if let Some(name) = s
            .session
            .services
            .profiles()
            .iter()
            .find(|p| p.id == origin.service_id)
            .map(|p| p.name.as_str())
        {
            parts.push(name.to_owned());
        } else {
            parts.push("外部生成".into());
        }
    } else {
        parts.push("本地导入".into());
    }
    parts.join(" · ")
}

fn non_main_clips(node: &crate::canvas::Node, main_id: u64) -> Vec<(usize, &Clip)> {
    node.roll
        .iter()
        .enumerate()
        .filter(|(_, c)| c.id != main_id)
        .collect()
}

fn mode_button(key: &str, text: &str, active: bool, enabled: bool, grid: bool) -> El {
    let bg = if active {
        c(tone::PANEL)
    } else {
        rune::Color::TRANSPARENT
    };
    let fg = if !enabled {
        tone::DISABLED
    } else if active {
        tone::INK
    } else {
        tone::LESS
    };
    let btn = el()
        .key(key.to_owned())
        .button_role()
        .disabled(!enabled)
        .label(text.to_owned())
        .size(72., 26.)
        .radius(13.)
        .fill(bg)
        .center()
        .child(caption(
            text,
            tone::font::CAPTION,
            if active {
                tone::font::MEDIUM
            } else {
                tone::font::NORMAL
            },
            fg,
        ));
    if enabled {
        btn.cursor(Cursor::Pointer)
            .hover(c(if active { tone::PANEL } else { tone::ROW.hover }))
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                if s.compare_grid != grid {
                    s.compare_grid = grid;
                    s.deck.stop();
                    s.reconcile();
                }
                tx.instant();
            })
    } else {
        btn
    }
}

fn top_bar(
    s: &Studio,
    id: u64,
    node_title: &str,
    total: usize,
    pending: usize,
    recoverable: usize,
    w: f32,
    insets: rune::ChromeInsets,
) -> El {
    let lead_pad = if s.shell.enabled {
        insets
            .leading
            .max(if cfg!(target_os = "macos") { 90. } else { 20. })
    } else {
        20.
    };
    let trail_pad = if s.shell.enabled {
        insets.trailing.max(if cfg!(target_os = "windows") {
            184.
        } else {
            20.
        })
    } else {
        20.
    };
    let compact = w < 980.;
    let back_w = if compact { 90. } else { 98. };
    let retake_w = if compact { 88. } else { 96. };
    let toggle_w = 152.;
    let right_total = toggle_w + 8. + retake_w;
    let title_x = lead_pad + back_w + 14.;
    let right_x = w - trail_pad - right_total;
    let title_max_w = (right_x - title_x - 16.).max(80.);

    let mut sub = format!("共 {total} 个视频候选");
    if pending > 0 {
        sub.push_str(&format!(" · {pending} 路生成中"));
    }
    if recoverable > 0 {
        sub.push_str(&format!(" · {recoverable} 项待核对"));
    }
    let can_switch = total >= 2;
    let return_to = match s.shell.work.stage {
        shell::Stage::Shots => "返回分镜",
        shell::Stage::Edit => "返回剪辑",
        _ => "返回画布",
    };
    let back_btn = row()
        .key("close-history")
        .button_role()
        .label(return_to)
        .size(back_w, 32.)
        .radius(16.)
        .gap(5.)
        .center()
        .fill(c(tone::PANEL))
        .border(tone::space::HAIR, c(tone::EDGE))
        .hover(c(tone::ROW.hover))
        .press(c(tone::ROW.pressed))
        .cursor(Cursor::Pointer)
        .child(glyph("back", 14., tone::SECONDARY))
        .child(caption(
            return_to,
            tone::font::BODY,
            tone::font::MEDIUM,
            tone::INK,
        ))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            s.compare = None;
            s.compare_grid = false;
            s.deck.stop();
            s.reconcile();
            tx.instant();
        });

    let toggle = row()
        .size(toggle_w, 32.)
        .padding(3.)
        .gap(2.)
        .radius(16.)
        .fill(c(tone::PAPER))
        .border(tone::space::HAIR, c(tone::EDGE_SOFT))
        .child(mode_button(
            "compare-mode-ab",
            "并排对比",
            !s.compare_grid,
            can_switch,
            false,
        ))
        .child(mode_button(
            "compare-mode-grid",
            "多版缩略",
            s.compare_grid,
            can_switch,
            true,
        ));

    let can_retake = s.session.jobs.generating_all(id).len() < 4;
    let retake = row()
        .key("compare-retake")
        .button_role()
        .disabled(!can_retake)
        .label("再试一版")
        .size(retake_w, 32.)
        .radius(16.)
        .gap(5.)
        .center()
        .fill(c(if can_retake { tone::BLUE } else { tone::SLOT }))
        .cursor(if can_retake {
            Cursor::Pointer
        } else {
            Cursor::Default
        })
        .hover(c(if can_retake { tone::LINK } else { tone::SLOT }))
        .child(glyph(
            "star",
            14.,
            if can_retake {
                tone::ON_PRIMARY
            } else {
                tone::DISABLED
            },
        ))
        .child(caption(
            "再试一版",
            tone::font::BODY,
            tone::font::MEDIUM,
            if can_retake {
                tone::ON_PRIMARY
            } else {
                tone::DISABLED
            },
        ))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            if can_retake {
                s.compare = None;
                s.compare_grid = false;
                s.open_generation(id);
                tx.instant();
            }
        });

    el().size(w, 64.)
        .absolute(0., 0.)
        .fill(c(tone::BG))
        .child(back_btn.absolute(lead_pad, 16.))
        .child(
            col()
                .w(title_max_w)
                .gap(2.)
                .absolute(title_x, 12.)
                .child(
                    caption(
                        node_title,
                        tone::font::SECTION,
                        tone::font::MEDIUM,
                        tone::INK,
                    )
                    .single_line()
                    .max_w(title_max_w)
                    .truncate_fade(),
                )
                .child(
                    label(
                        sub,
                        tone::font::CAPTION,
                        if recoverable > 0 {
                            tone::WARNING
                        } else {
                            tone::LESS
                        },
                    )
                    .single_line()
                    .max_w(title_max_w)
                    .truncate_fade(),
                ),
        )
        .child(toggle.absolute(right_x, 16.))
        .child(retake.absolute(w - trail_pad - retake_w, 16.))
        .child(
            el().size(w, tone::space::HAIR)
                .absolute(0., 63.)
                .fill(c(tone::EDGE_SOFT)),
        )
}

fn placeholder_card(
    id: u64,
    cw: f32,
    ch: f32,
    pending: usize,
    recoverable: usize,
    progress_pct: Option<u8>,
) -> El {
    let (badge, fg, bg, hint) = if recoverable > 0 {
        (
            format!("{recoverable} 项待核对"),
            tone::WARNING,
            tone::WARNING_BG,
            "任务中断或状态待确认，请前往任务中心执行只读核对（不会重发）",
        )
    } else if pending > 0 {
        let p = progress_pct.map(|v| format!(" · {v}%")).unwrap_or_default();
        (
            format!("生成中 {pending} 路{p}"),
            tone::BLUE,
            tone::ACCENT_SOFT,
            "新候选返回后会自动出现在这里，当前主视频保持不变",
        )
    } else {
        (
            "暂无对比候选".into(),
            tone::MUTED,
            tone::LAYER,
            "点击上方「再试一版」发起新请求，或导入本地视频候选",
        )
    };
    let mut inner = col()
        .items_center()
        .gap(10.)
        .child(
            el().h(24.)
                .px(10.)
                .radius(12.)
                .fill(c(bg))
                .center()
                .child(caption(badge, tone::font::CAPTION, tone::font::MEDIUM, fg)),
        )
        .child(
            label(hint, tone::font::BODY, tone::LESS)
                .max_w((cw - 48.).max(120.))
                .wrap(),
        );
    if pending > 0 || recoverable > 0 {
        inner = inner.child(
            row()
                .key("compare-open-tasks")
                .button_role()
                .label("打开任务中心")
                .h(32.)
                .px(14.)
                .gap(6.)
                .radius(16.)
                .center()
                .fill(c(tone::PANEL))
                .border(tone::space::HAIR, c(tone::EDGE))
                .hover(c(tone::ROW.hover))
                .cursor(Cursor::Pointer)
                .child(glyph("task", 14., tone::SECONDARY))
                .child(caption(
                    "打开任务中心",
                    tone::font::BODY,
                    tone::font::MEDIUM,
                    tone::INK,
                ))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.compare = None;
                    s.compare_grid = false;
                    s.deck.stop();
                    s.reconcile();
                    s.bridge.menu = false;
                    s.tasks_menu = true;
                    s.tasks_filter_node = Some(id);
                    tx.instant();
                }),
        );
    } else {
        inner = inner.child(
            kit::action(
                "compare-empty-retake",
                "再试一版",
                102.,
                32.,
                move |s: &mut Studio, tx| {
                    s.compare = None;
                    s.compare_grid = false;
                    s.open_generation(id);
                    tx.instant();
                },
            )
            .radius(16.)
            .fill(c(tone::ACCENT_SOFT))
            .hover_fill(c(tone::ACCENT_ACTIVE))
            .center()
            .child(caption(
                "再试一版",
                tone::font::BODY,
                tone::font::MEDIUM,
                tone::BLUE,
            )),
        );
    }
    el().size(cw, ch)
        .radius(tone::radius::MENU)
        .fill(c(tone::PANEL))
        .border(tone::space::HAIR, c(tone::EDGE))
        .center()
        .child(inner)
}

fn filmstrip(
    s: &Studio,
    id: u64,
    clips: &[(usize, &Clip)],
    main_id: u64,
    active_other_id: u64,
    w: f32,
    y: f32,
) -> El {
    let tw = 88.;
    let th = 50.;
    let gap = 8.;
    let arrow_reserve = if w < 900. { 184. } else { 204. };
    let avail = (w - arrow_reserve - 40.).max(tw);
    let max_visible = ((avail + gap) / (tw + gap)).floor().max(1.) as usize;
    let active_pos = clips
        .iter()
        .position(|(_, c)| c.id == active_other_id)
        .unwrap_or(0);
    let start = if clips.len() <= max_visible {
        0
    } else {
        active_pos
            .saturating_sub(max_visible / 2)
            .min(clips.len() - max_visible)
    };
    let slice = &clips[start..(start + max_visible).min(clips.len())];
    let strip_w = slice.len() as f32 * tw + slice.len().saturating_sub(1) as f32 * gap;
    let mut strip = row()
        .gap(gap)
        .items_center()
        .size(strip_w, th + 14.)
        .absolute((w - strip_w) * 0.5, y);

    let non_main_ids: Vec<u64> = clips
        .iter()
        .filter(|(_, c)| c.id != main_id)
        .map(|(_, c)| c.id)
        .collect();
    for &(orig_idx, clip) in slice {
        let take_id = clip.id;
        let is_main = take_id == main_id;
        let is_active = take_id == active_other_id;
        let target_index = non_main_ids.iter().position(|x| *x == take_id);
        let mut tile = el()
            .key(format!("compare-strip-{take_id}"))
            .button_role()
            .label(format!(
                "候选 V{}{}",
                orig_idx + 1,
                if is_main { "（主）" } else { "" }
            ))
            .size(tw, th)
            .radius(tone::radius::ELEMENT)
            .clip_rounded(tone::radius::ELEMENT)
            .fill(c(tone::MEDIA_TILE))
            .border(
                if is_active || is_main { 2. } else { 1. },
                c(if is_active {
                    tone::BLUE
                } else if is_main {
                    tone::LINK
                } else {
                    tone::EDGE
                }),
            )
            .cursor(Cursor::Pointer);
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
                    if is_main {
                        format!("V{} 主", orig_idx + 1)
                    } else {
                        format!("V{}", orig_idx + 1)
                    },
                    tone::font::DETAIL,
                    tone::font::MEDIUM,
                    if is_main {
                        tone::MEDIA_ACTIVE
                    } else {
                        tone::ON_MEDIA
                    },
                )),
        );
        if let Some(next_idx) = target_index {
            tile = tile.on_press(move |s: &mut Studio, tx: &mut Tx| {
                s.compare = Some((id, next_idx));
                s.deck.stop();
                s.reconcile();
                tx.instant();
            });
        }
        strip = strip.child(tile);
    }

    let n = non_main_ids.len();
    let cur = s.compare.map_or(0, |(_, i)| i);
    let mut footer = el().size(w, th + 14.).child(strip);
    if n > 0 {
        let prev = button("prev-take", "上一版", 82., move |s| {
            s.compare = Some((id, (cur + n - 1) % n));
            s.deck.stop();
            s.reconcile();
        })
        .border(tone::space::HAIR, c(tone::EDGE));
        let next = button("next-take", "下一版", 82., move |s| {
            s.compare = Some((id, (cur + 1) % n));
            s.deck.stop();
            s.reconcile();
        })
        .border(tone::space::HAIR, c(tone::EDGE));
        footer = footer
            .child(prev.absolute(20., y + (th - 32.) * 0.5))
            .child(next.absolute(w - 102., y + (th - 32.) * 0.5));
    }
    footer
}

fn ab_view(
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
    let clips: Vec<(usize, &Clip)> = node.roll.iter().enumerate().collect();
    let main = node.roll.main();
    let main_id = main.map(|c| c.id).unwrap_or(0);
    let main_pos = clips.iter().position(|(_, c)| c.id == main_id).unwrap_or(0);
    let others = non_main_clips(node, main_id);
    let has_other = !others.is_empty();
    let chosen_pair = has_other.then(|| others[index % others.len()]);

    let top_reserve = 64. + 46.;
    let bottom_reserve = if has_other { 142. } else { 52. };
    let avail_h = (h - top_reserve - bottom_reserve).max(140.);
    let cw = ((w - 64.) * 0.5).min(avail_h * 16. / 9.);
    let ch = cw * 9. / 16.;
    let gap = 20.;
    let start_x = (w - 2. * cw - gap) * 0.5;
    let y = top_reserve + (avail_h - ch) * 0.5;

    // Left slot: main clip (or placeholder when roll is empty)
    if let Some(m) = main {
        let target = Target {
            node: id,
            take: m.id,
        };
        let meta = clip_meta(s, m);
        root = root
            .child(
                row()
                    .gap(7.)
                    .items_center()
                    .absolute(start_x, y - 30.)
                    .child(el().size(7., 7.).radius(3.5).fill(c(tone::BLUE)))
                    .child(caption(
                        format!("当前主视频 · V{}", main_pos + 1),
                        tone::font::CONTROL,
                        tone::font::MEDIUM,
                        tone::INK,
                    )),
            )
            .child(movie(s, target, cw, ch, false).absolute(start_x, y))
            .child(
                label(meta, tone::font::CAPTION, tone::LESS)
                    .max_w(cw)
                    .single_line()
                    .truncate_fade()
                    .absolute(start_x, y + ch + 10.),
            );
    } else {
        let pct = s
            .session
            .jobs
            .generating_all(id)
            .into_iter()
            .find_map(|tid| s.session.jobs.receipt(tid).and_then(|r| r.percent));
        root = root
            .child(
                caption(
                    "当前主视频",
                    tone::font::CONTROL,
                    tone::font::MEDIUM,
                    tone::LESS,
                )
                .absolute(start_x, y - 30.),
            )
            .child(placeholder_card(id, cw, ch, pending, recoverable, pct).absolute(start_x, y));
    }

    // Right slot: compared candidate or placeholder card
    let rx = start_x + cw + gap;
    if let Some((orig_idx, other)) = chosen_pair {
        let target = Target {
            node: id,
            take: other.id,
        };
        let chosen = other.id;
        let meta = clip_meta(s, other);
        let btn_w = 112.;
        root = root
            .child(
                row()
                    .gap(8.)
                    .items_center()
                    .absolute(rx, y - 30.)
                    .child(caption(
                        format!("候选 · V{}", orig_idx + 1),
                        tone::font::CONTROL,
                        tone::font::MEDIUM,
                        tone::INK,
                    ))
                    .child(label(
                        format!("{} / {}", index % others.len() + 1, others.len()),
                        tone::font::CAPTION,
                        tone::MUTED,
                    )),
            )
            .child(movie(s, target, cw, ch, false).absolute(rx, y))
            .child(
                label(meta, tone::font::CAPTION, tone::LESS)
                    .max_w((cw - btn_w - 12.).max(60.))
                    .single_line()
                    .truncate_fade()
                    .absolute(rx, y + ch + 15.),
            )
            .child(
                row()
                    .key(format!("choose-{id}-{chosen}"))
                    .button_role()
                    .label("设为主视频")
                    .size(btn_w, 32.)
                    .radius(16.)
                    .center()
                    .fill(c(tone::ACCENT_SOFT))
                    .border(tone::space::HAIR, c(tone::BLUE).alpha(0.35))
                    .hover(c(tone::ACCENT_ACTIVE))
                    .cursor(Cursor::Pointer)
                    .child(caption(
                        "设为主视频",
                        tone::font::BODY,
                        tone::font::MEDIUM,
                        tone::BLUE,
                    ))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.choose(id, chosen);
                        tx.instant();
                    })
                    .absolute(rx + cw - btn_w, y + ch + 8.),
            );
        let strip_y = (h - 74.).max(y + ch + 48.);
        root = root.child(filmstrip(s, id, &clips, main_id, other.id, w, strip_y));
    } else {
        let pct = s
            .session
            .jobs
            .generating_all(id)
            .into_iter()
            .find_map(|tid| s.session.jobs.receipt(tid).and_then(|r| r.percent));
        root = root
            .child(
                caption(
                    "新候选",
                    tone::font::CONTROL,
                    tone::font::MEDIUM,
                    tone::LESS,
                )
                .absolute(rx, y - 30.),
            )
            .child(placeholder_card(id, cw, ch, pending, recoverable, pct).absolute(rx, y));
    }
    root
}

fn grid_view(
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
    let avail_h = (h - 64. - 130.).max(140.);
    let cw = (avail_w / shown as f32).min(avail_h * 16. / 9.);
    let ch = cw * 9. / 16.;
    let total_w = cw * shown as f32 + gap * (shown - 1) as f32;
    let start_x = (w - total_w) * 0.5;
    let y = 64. + (h - 64. - 72. - (ch + 74.)) * 0.5;

    root = root.child(
        label(
            "最多并排展示 3 版候选，支持原位播放与一键设为主版本。",
            tone::font::CAPTION,
            tone::LESS,
        )
        .absolute(start_x, y - 28.),
    );

    for (slot, &(orig_idx, clip)) in clips.iter().skip(offset).take(shown).enumerate() {
        let cx = start_x + slot as f32 * (cw + gap);
        let target = Target {
            node: id,
            take: clip.id,
        };
        let is_main = clip.id == main_id;
        let cid = clip.id;
        let meta = clip_meta(s, clip);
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
                .absolute(10., ch + 11.),
            )
            .child(
                label(meta, tone::font::MICRO, tone::MUTED)
                    .max_w((cw - 20.).max(60.))
                    .single_line()
                    .truncate_fade()
                    .absolute(10., ch + 38.),
            );
        if is_main {
            card = card.child(
                el().h(24.)
                    .px(9.)
                    .radius(12.)
                    .fill(c(tone::ACCENT_SOFT))
                    .center()
                    .absolute(cw - 62., ch + 8.)
                    .child(caption(
                        "主版本",
                        tone::font::CAPTION,
                        tone::font::MEDIUM,
                        tone::BLUE,
                    )),
            );
        } else {
            card = card.child(
                row()
                    .key(format!("choose-{id}-{cid}"))
                    .button_role()
                    .label("设为主版本")
                    .size(92., 26.)
                    .radius(13.)
                    .center()
                    .fill(c(tone::PAPER))
                    .border(tone::space::HAIR, c(tone::EDGE))
                    .hover(c(tone::ROW.hover))
                    .cursor(Cursor::Pointer)
                    .absolute(cw - 102., ch + 7.)
                    .child(caption(
                        "设为主版本",
                        tone::font::CAPTION,
                        tone::font::MEDIUM,
                        tone::INK,
                    ))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.choose(id, cid);
                        tx.instant();
                    }),
            );
        }
        root = root.child(card.absolute(cx, y));
    }

    if clips.len() > 3 {
        let fy = h - 54.;
        root = root
            .child(
                kit::tool(
                    "prev-take",
                    "left",
                    "前一组",
                    34.,
                    32.,
                    if offset > 0 {
                        Style::Plain
                    } else {
                        Style::Disabled
                    },
                    move |s: &mut Studio, _| {
                        s.compare = Some((id, offset.saturating_sub(1)));
                        s.deck.stop();
                        s.reconcile();
                    },
                )
                .border(tone::space::HAIR, c(tone::EDGE))
                .absolute(w * 0.5 - 92., fy),
            )
            .child(
                center(
                    format!("{} – {} / {}", offset + 1, offset + shown, clips.len()),
                    tone::font::CAPTION,
                    tone::LESS,
                    92.,
                    32.,
                )
                .absolute(w * 0.5 - 46., fy),
            )
            .child(
                kit::tool(
                    "next-take",
                    "right",
                    "后一组",
                    34.,
                    32.,
                    if offset < max_offset {
                        Style::Plain
                    } else {
                        Style::Disabled
                    },
                    move |s: &mut Studio, _| {
                        s.compare = Some((id, (offset + 1).min(max_offset)));
                        s.deck.stop();
                        s.reconcile();
                    },
                )
                .border(tone::space::HAIR, c(tone::EDGE))
                .absolute(w * 0.5 + 58., fy),
            );
    } else {
        // Keep prev/next controls discoverable even when <= 3 takes in grid mode.
        root = root
            .child(
                button("prev-take", "上一版", 82., move |s| {
                    s.compare_grid = false;
                    s.compare = Some((id, index));
                })
                .border(tone::space::HAIR, c(tone::EDGE))
                .absolute(20., h - 54.),
            )
            .child(
                button("next-take", "下一版", 82., move |s| {
                    s.compare_grid = false;
                    s.compare = Some((id, index));
                })
                .border(tone::space::HAIR, c(tone::EDGE))
                .absolute(w - 102., h - 54.),
            );
    }
    root
}

pub(super) fn view(s: &Studio, w: f32, h: f32, insets: rune::ChromeInsets, root: El) -> Option<El> {
    let (id, index) = s.compare?;
    let node = s.session.board.get(id)?;
    let pending = s.session.jobs.pending_count(id);
    let recoverable = s.session.jobs.recoverable_for(id).len();
    if node.roll.is_empty() && pending == 0 && recoverable == 0 {
        return None;
    }
    let root = root.child(top_bar(
        s,
        id,
        &node.title,
        node.roll.len(),
        pending,
        recoverable,
        w,
        insets,
    ));
    let out = if s.compare_grid && node.roll.len() >= 2 {
        grid_view(s, id, index, node, w, h, root)
    } else {
        ab_view(s, id, index, node, w, h, pending, recoverable, root)
    };
    Some(out)
}
