//! 1:1 Jimeng-aligned centered 4-column Visual Pose & Action Library Modal
//! (`jm_deep_07b_actions_loaded.png` & `jm_deep_07c_static_poses.png`):
//! - Tabs: `动作` (8 procedural animations) | `静态姿势` (16 sculpted poses)
//! - Count badge (`预设 · N`) + live `🔍 搜索动作/姿势` search bar
//! - 4-column grid with REAL 3D studio-rendered mannequin thumbnails
use crate::studio::{Studio, controls::glyph};
use paida_core::stage3d::{StageOp, action_presets, pose_presets};
use paida_feature_stage3d::StageMode;
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font, radius},
};
use rune::{Cursor, El, ScrollSpec, SurfaceFit, TextStyle, Tx, col, el, row, text_input};

pub fn draw(s: &Studio, w: f32, h: f32) -> El {
    let modal_w = (w - 80.0).clamp(440.0, 660.0);
    let modal_h = (h - 72.0).clamp(360.0, 520.0);
    let mx = ((w - modal_w) * 0.5).floor();
    let my = ((h - modal_h) * 0.5).floor();
    let tab = s.stage3d.ui.pose_modal_tab;
    let inner_w = modal_w - 32.0;
    let q = s.stage3d.pose_search.text.trim().to_lowercase();

    let acts = action_presets();
    let poses = pose_presets();
    let count_txt = if tab == 0 {
        format!("预设 · {}", acts.len())
    } else {
        format!("预设 · {}", poses.len())
    };

    // Header: `添加动作 / 预设姿势` + close `×`
    let header = row()
        .absolute(16.0, 12.0)
        .size(inner_w, 26.0)
        .items_center()
        .child(caption(
            if tab == 0 {
                "添加动作"
            } else {
                "预设姿势"
            },
            font::BODY,
            font::MEDIUM,
            tone::INK,
        ))
        .child(el().grow(1.0))
        .child(
            el().key("stage3d-pose-modal-close")
                .button_role()
                .label("关闭动作与姿势库")
                .size(24.0, 24.0)
                .center()
                .radius(radius::SMALL)
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(glyph("close", 12.0, tone::MUTED))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.pose_modal_open = false;
                    tx.instant();
                }),
        );

    // Tab strip: `动作 | 静态姿势` + count badge
    let tabs = row()
        .absolute(16.0, 44.0)
        .size(inner_w, 28.0)
        .gap(16.0)
        .items_center()
        .child(modal_tab("stage3d-pm-tab-act", "动作", tab == 0, 0))
        .child(modal_tab("stage3d-pm-tab-pose", "静态姿势", tab == 1, 1))
        .child(el().grow(1.0))
        .child(
            el().h(20.0)
                .px(8.0)
                .center()
                .radius(radius::CHIP)
                .fill(c(tone::CARD))
                .border(1.0, c(tone::EDGE_SOFT))
                .child(caption(count_txt, 10.0, font::MEDIUM, tone::SECONDARY)),
        );

    // Search bar (`🔍 搜索动作 / 搜索姿势`)
    let search_focused = s.stage3d.pose_search.focused;
    let search = row()
        .absolute(16.0, 78.0)
        .size(inner_w, 28.0)
        .px(10.0)
        .gap(6.0)
        .items_center()
        .radius(6.0)
        .fill(c(tone::CARD))
        .border(if search_focused { 1.0 } else { 0.0 }, c(tone::EDGE_STRONG))
        .child(glyph("search", 12.0, tone::MUTED))
        .child(
            text_input(
                &s.stage3d.pose_search,
                TextStyle::new(font::MICRO, font::NORMAL),
            )
            .key("stage3d-pose-search")
            .label("搜索动作或姿势")
            .color(c(tone::INK))
            .placeholder(
                if tab == 0 {
                    "搜索动作"
                } else {
                    "搜索姿势"
                },
                c(tone::PLACEHOLDER),
            )
            .caret(c(tone::BLUE), c(tone::SELECTION))
            .on_edit(|s: &mut Studio| &mut s.stage3d.pose_search)
            .size((inner_w - 38.0).max(120.0), 18.0),
        );

    // 4-column real 3D rendered thumbnail card grid
    let cols = if modal_w >= 560.0 { 4 } else { 3 };
    let gap = 10.0;
    let card_w = ((inner_w - 6.0 - gap * (cols - 1) as f32) / cols as f32).floor();
    let mut grid = col().w(inner_w - 6.0).gap(gap);

    let target_actor = s
        .stage3d
        .ui
        .pose_modal_actor
        .clone()
        .or_else(|| s.stage3d.ui.selected_entity.clone())
        .or_else(|| {
            s.stage3d
                .scene
                .as_ref()
                .and_then(|sc| sc.actors.first().map(|a| a.id.clone()))
        });

    if tab == 0 {
        let filtered: Vec<_> = acts
            .iter()
            .filter(|a| q.is_empty() || a.name.to_lowercase().contains(&q) || a.id.contains(&q))
            .collect();
        let aids: Vec<&str> = filtered.iter().map(|a| a.id).collect();
        s.stage3d.thumbs.prewarm_actions(&aids);
        for chunk in filtered.chunks(cols) {
            let mut r = row().gap(gap);
            for a in chunk {
                let aid = a.id;
                let dur = a.default_frames;
                let loops = a.loops;
                let actor_opt = target_actor.clone();
                let px = s.stage3d.thumbs.action(aid);
                let desc = format!(
                    "{dur}F · {}",
                    if loops {
                        "循环动作"
                    } else {
                        "单次动作"
                    }
                );
                r = r.child(modal_card(
                    format!("stage3d-pm-act-{aid}"),
                    &px,
                    a.name,
                    &desc,
                    card_w,
                    move |s, tx| {
                        if let Some(actor_id) = actor_opt.clone() {
                            let st = s.stage3d.ui.current_frame;
                            s.stage_apply_ops(
                                &[StageOp::AddActionClip {
                                    id: None,
                                    actor_id,
                                    action_id: aid.into(),
                                    start_frame: st,
                                    end_frame: (st + dur).min(900),
                                    speed: Some(1.0),
                                    loops: Some(loops),
                                }],
                                false,
                            );
                            s.stage3d.ui.set_mode(StageMode::Dynamic);
                        }
                        s.stage3d.ui.pose_modal_open = false;
                        tx.instant();
                    },
                ));
            }
            grid = grid.child(r);
        }
    } else {
        let filtered: Vec<_> = poses
            .iter()
            .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q) || p.id.contains(&q))
            .collect();
        let pids: Vec<&str> = filtered.iter().map(|p| p.id).collect();
        s.stage3d.thumbs.prewarm_poses(&pids);
        for chunk in filtered.chunks(cols) {
            let mut r = row().gap(gap);
            for p in chunk {
                let pid = p.id;
                let actor_opt = target_actor.clone();
                let px = s.stage3d.thumbs.pose(pid);
                r = r.child(modal_card(
                    format!("stage3d-pm-pose-{pid}"),
                    &px,
                    p.name,
                    "静态姿势预设",
                    card_w,
                    move |s, tx| {
                        if let Some(actor_id) = actor_opt.clone() {
                            s.stage_apply_ops(
                                &[StageOp::SetPose {
                                    actor_id,
                                    preset_id: pid.into(),
                                }],
                                false,
                            );
                        }
                        s.stage3d.ui.pose_modal_open = false;
                        tx.instant();
                    },
                ));
            }
            grid = grid.child(r);
        }
    }

    let scroll_h = (modal_h - 130.0).max(160.0);
    let body = el()
        .key("stage3d-pose-modal-scroll")
        .absolute(16.0, 118.0)
        .size(inner_w, scroll_h)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.0)
        .child(grid);

    // Dark dim backdrop scrim + centered Jimeng modal card (`jm_deep_07b_actions_loaded.png`)
    el().key("stage3d-pose-modal")
        .role("dialog")
        .label("动作与姿势库")
        .absolute(0.0, 0.0)
        .size(w, h)
        .fill(c(tone::SCRIM).alpha(0.70))
        .hit()
        .child(
            el().absolute(mx, my)
                .size(modal_w, modal_h)
                .radius(12.0)
                .fill(c(tone::PANEL))
                .border(1.0, c(tone::EDGE))
                .hit()
                .child(header)
                .child(tabs)
                .child(
                    el().absolute(16.0, 72.0)
                        .size(inner_w, 1.0)
                        .fill(c(tone::EDGE)),
                )
                .child(search)
                .child(body),
        )
}

fn modal_tab(key: &'static str, title: &str, active: bool, idx: u8) -> El {
    let mut t = el()
        .key(key)
        .button_role()
        .label(title)
        .h(26.0)
        .px(2.0)
        .center()
        .cursor(Cursor::Pointer)
        .child(caption(
            title,
            font::CAPTION,
            font::MEDIUM,
            if active { tone::INK } else { tone::MUTED },
        ))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            s.stage3d.ui.pose_modal_tab = idx;
            tx.instant();
        });
    if active {
        t = t.child(
            el().absolute(0.0, 24.0)
                .size(36.0, 2.0)
                .radius(1.0)
                .fill(c(tone::INK)),
        );
    }
    t
}

fn modal_card(
    key: String,
    px: &rune::Pixels,
    title: &str,
    desc: &str,
    w: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let img_h = (w * 0.82).clamp(84.0, 128.0);
    col()
        .key(key)
        .button_role()
        .label(title.to_owned())
        .w(w)
        .px(5.0)
        .py(5.0)
        .gap(4.0)
        .radius(8.0)
        .fill(c(tone::CARD))
        .hover(c(tone::HOVER))
        .cursor(Cursor::Pointer)
        .child(
            el().size((w - 10.0).max(40.0), img_h)
                .radius(6.0)
                .clip_rounded(6.0)
                .fill(c(tone::MEDIA_TILE))
                .pixels_fit(px, SurfaceFit::Fill),
        )
        .child(caption(title, font::MICRO, font::MEDIUM, tone::INK))
        .child(caption(desc, 9.5, font::NORMAL, tone::MUTED))
        .on_press(act)
}
