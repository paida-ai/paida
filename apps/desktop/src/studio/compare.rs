//! 05-baseline aligned video take comparison view (A/B side-by-side and 3-up grid).
//! Preserves existing keys (`close-history`, `prev-take`, `next-take`, `choose-{id}-{chosen}`,
//! `movie-{node}-{take}`, `play-{node}-{take}`) and never displays URLs or host paths.
mod actions;
mod context;
mod grid;
mod matching;
mod pair;
#[cfg(test)]
mod tests;

use super::*;
use crate::video::{Clip, Target};
pub(super) use context::{ReviewRun, reviewed_retake, tick};
use paida_ui::{controls as kit, glyph::icon as glyph, paint::caption};
use rune::{Cursor, El, col, el, row};

fn retake_meta(clip: &Clip) -> Option<String> {
    let cut = clip.retake.as_ref().filter(|_| clip.is_local_retake())?;
    let seconds = |f: u32| f64::from(f) / f64::from(cut.fps);
    let sound = if cut.kept_audio {
        "原声保留"
    } else {
        "原片无声"
    };
    Some(format!(
        "局部重拍 {:.2}–{:.2} 秒 · {sound}",
        seconds(cut.start),
        seconds(cut.end)
    ))
}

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
    } else if let Some(retake) = retake_meta(clip) {
        parts.insert(0, retake);
    } else if clip.is_local_recut() {
        if let Some(record) = &clip.recut {
            let sound = s.board.get(record.ambience_node_id).filter(|n| {
                n.kind == Kind::Audio
                    && n.audio
                        .as_ref()
                        .is_some_and(|a| a.id == record.ambience_asset_id)
            });
            let summary = if record.sound_only() {
                "本地换声"
            } else {
                "本地重剪"
            };
            if let Some(node) = sound {
                parts.insert(0, node.title.clone());
            }
            parts.insert(0, summary.into());
        } else {
            parts.insert(0, "本地重剪".into());
        }
    } else {
        parts.push("本地导入".into());
    }
    parts.join(" · ")
}

/// Pin a take at left and select an exact candidate at right. Preview state
/// belongs to this comparison only. The project's main take stays unchanged.
pub(super) fn set_pair(s: &mut Studio, reference: Target, candidate: Target) -> bool {
    if reference.node != candidate.node || reference.take == candidate.take {
        return false;
    }
    let Some(node) = s.board.get(reference.node) else {
        return false;
    };
    let Some(main) = node.roll.main() else {
        return false;
    };
    if node.roll.clip(reference.take).is_none() {
        return false;
    }
    let Some(index) = node
        .roll
        .iter()
        .filter(|clip| clip.id != reference.take)
        .position(|clip| clip.id == candidate.take)
    else {
        return false;
    };
    let pinned = (reference.take != main.id).then_some(reference);
    s.start_comparison(reference.node, index);
    s.compare_reference = pinned;
    true
}

fn left_clip<'a>(s: &Studio, node: &'a crate::canvas::Node) -> Option<&'a Clip> {
    s.compare_reference
        .filter(|target| target.node == node.id)
        .and_then(|target| node.roll.clip(target.take))
        .or_else(|| node.roll.main())
}

fn alternatives(node: &crate::canvas::Node, reference_id: u64) -> Vec<(usize, &Clip)> {
    node.roll
        .iter()
        .enumerate()
        .filter(|(_, c)| c.id != reference_id)
        .collect()
}

/// Never play the canvas selection behind a comparison. When neither tile
/// owns the deck, start on the visible candidate, or the first tile of a grid.
pub(super) fn play_target(s: &Studio) -> Option<Target> {
    let (id, index) = s.compare?;
    let node = s.board.get(id)?;
    let active = s.deck.active().filter(|t| t.node == id);
    let take = if s.compare_grid && node.roll.len() >= 2 {
        let start = index.min(node.roll.len().saturating_sub(3));
        let mut visible = node.roll.iter().skip(start).take(3).map(|c| c.id);
        let first = visible.next()?;
        active
            .filter(|t| t.take == first || visible.any(|v| v == t.take))
            .map_or(first, |t| t.take)
    } else {
        let left = left_clip(s, node)?.id;
        let others = alternatives(node, left);
        let right = others
            .get(index % others.len().max(1))
            .map_or(left, |(_, c)| c.id);
        active
            .filter(|t| t.take == left || t.take == right)
            .map_or(right, |t| t.take)
    };
    Some(Target { node: id, take })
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
        .a11y_selected(active)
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
            .press(c(tone::ROW.pressed))
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                if s.compare_grid != grid {
                    s.compare_grid = grid;
                    s.compare_context = None;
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
    if let Some(node) = s.board.get(id)
        && let (Some(left), Some(main)) = (left_clip(s, node), node.roll.main())
        && left.id != main.id
        && let Some(i) = node.roll.iter().position(|clip| clip.id == main.id)
    {
        sub.push_str(&format!(" · 主视频 V{}", i + 1));
    }
    if pending > 0 {
        let progress = tasks::LiveProgress::for_node(&s.session.jobs, id);
        sub = format!("{} · {sub}", progress.fitted(title_max_w));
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
            s.compare_reference = None;
            s.compare_grid = false;
            s.compare_context = None;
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
                s.compare_reference = None;
                s.compare_grid = false;
                s.compare_context = None;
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
                    .key("compare-stage")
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
    progress: Option<tasks::LiveProgress>,
) -> El {
    let (badge, fg, bg, hint) = if recoverable > 0 {
        (
            format!("{recoverable} 项待核对"),
            tone::WARNING,
            tone::WARNING_BG,
            "任务中断或状态待确认，请前往任务中心执行只读核对（不会重发）",
        )
    } else if pending > 0 {
        (
            progress
                .map(|live| live.fitted(cw - 36.))
                .unwrap_or_else(|| format!("生成中 {pending} 路")),
            tone::BLUE,
            tone::ACCENT_SOFT,
            "新候选返回后会自动出现在这里，当前主视频保持不变",
        )
    } else {
        (
            "暂无对比候选".into(),
            tone::MUTED,
            tone::LAYER,
            "用左侧「本地重剪」添加候选，也可以导入其他视频",
        )
    };
    let mut inner = col()
        .items_center()
        .gap(10.)
        .child(el().h(24.).px(10.).radius(12.).fill(c(bg)).center().child(
            caption(badge, tone::font::CAPTION, tone::font::MEDIUM, fg).key("compare-waiting"),
        ))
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
                    s.compare_reference = None;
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
                    s.compare_reference = None;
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
        grid::grid_view(s, id, index, node, w, h, root)
    } else {
        pair::ab_view(s, id, index, node, w, h, pending, recoverable, root)
    };
    Some(out)
}
