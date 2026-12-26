//! 1:1 Jimeng-aligned Full-Width `动态预演` Timeline Dock (`时间轴`):
//! - Top transport bar: `时间轴 v` · `▶/⏸` · `🔁` · `[eye]` · `0:00.00 · 0f / 0:05.0`
//!   ... `按切镜导出` · `帧率 30` · `总时长 5 秒` · `时间轴缩放 − [===] + 1×`
//! - Left entity column (`156px`): `当前时间`, expandable `> 机位 / > 角色` rows
//!   with contextual `+` menus (including 4-col visual Action Library modal!), and
//!   bottom pinned `分镜编排 +`
//! - Right timeline tracks: half-second ruler (`0s  0.5s  1s ...`) with minor ticks,
//!   vertical gridlines spanning lanes, subtle rounded clips, keyframe diamonds & playhead caret
mod controls;
use crate::studio::{Studio, controls::glyph};
use controls::{draw_timeline_menu, dur_btn, tl_icon};
use paida_core::stage3d::{AnimChannel, StageOp, action_presets};
use paida_feature_stage3d::{GizmoTool, LeftTab, TimelineMenu};
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font, radius},
};
use rune::{Cursor, Drag, El, LineCap, Phase, Shape, Tx, canvas, col, el, row};
use std::time::Instant;

pub fn draw(s: &Studio, w: f32, h: f32) -> El {
    let Some(scene) = s.stage3d.scene.as_ref() else {
        return el().size(w, h).fill(c(tone::PANEL));
    };
    let fps = scene.timeline.fps.max(1);
    let start = scene.timeline.start_frame;
    let end = scene.timeline.end_frame.max(start + 1);
    let cur = s.stage3d.ui.current_frame.clamp(start, end);
    let open = s.stage3d.ui.timeline_open;
    let zoom = s.stage3d.ui.timeline_zoom.clamp(0.5, 2.0);

    let cur_sec = cur as f32 / fps as f32;
    let total_sec = end as f32 / fps as f32;
    let tc = format!(
        "{}:{:05.2} · {}f / {}:{:04.1}",
        (cur_sec as u32) / 60,
        cur_sec % 60.0,
        cur,
        (total_sec as u32) / 60,
        total_sec % 60.0
    );

    let left_bar = row()
        .h(34.0)
        .gap(5.0)
        .items_center()
        .child(
            row()
                .key("stage3d-tl-toggle")
                .button_role()
                .label(if open {
                    "收起时间轴"
                } else {
                    "展开时间轴"
                })
                .h(24.0)
                .px(8.0)
                .gap(5.0)
                .center()
                .radius(radius::SMALL)
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(glyph("tracks", 12.5, tone::SECONDARY))
                .child(caption("时间轴", font::MICRO, font::MEDIUM, tone::INK))
                .child(glyph(if open { "drop" } else { "up" }, 9.0, tone::MUTED))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.timeline_open = !s.stage3d.ui.timeline_open;
                    tx.instant();
                }),
        )
        .child(tl_icon(
            "stage3d-tl-play",
            if s.stage3d.ui.playing {
                "pause"
            } else {
                "play"
            },
            if s.stage3d.ui.playing {
                "暂停"
            } else {
                "播放"
            },
            s.stage3d.ui.playing,
            |s, tx| {
                s.stage3d.ui.playing = !s.stage3d.ui.playing;
                s.stage3d.last_tick = Some(Instant::now());
                s.stage3d.play_accum = 0.0;
                tx.instant();
            },
        ))
        .child(tl_icon(
            "stage3d-tl-loop",
            "repeat",
            "循环播放",
            s.stage3d.ui.loop_play,
            |s, tx| {
                s.stage3d.ui.loop_play = !s.stage3d.ui.loop_play;
                tx.instant();
            },
        ))
        .child(tl_icon(
            "stage3d-tl-hide-static",
            "eye",
            "隐藏无动画对象轨道",
            s.stage3d.ui.hide_static_tracks,
            |s, tx| {
                s.stage3d.ui.hide_static_tracks = !s.stage3d.ui.hide_static_tracks;
                tx.instant();
            },
        ))
        .child(el().size(4.0, 1.0))
        .child(caption(tc, font::MICRO, font::NORMAL, tone::SECONDARY));

    // Jimeng top-right timeline controls: `按切镜导出`, `帧率 30`, `总时长`, `− [slider] + 1×`
    let zoom_frac = ((zoom - 0.5) / 1.5).clamp(0.0, 1.0);
    let mut right_bar = row()
        .h(34.0)
        .gap(7.0)
        .items_center()
        .child(
            row()
                .key("stage3d-tl-cuts")
                .button_role()
                .label("按分镜切镜导出")
                .h(22.0)
                .px(7.0)
                .gap(4.0)
                .center()
                .radius(radius::SMALL)
                .fill(c(if s.stage3d.ui.use_shot_cuts {
                    tone::CARD
                } else {
                    tone::PANEL
                }))
                .border(
                    if s.stage3d.ui.use_shot_cuts { 1.0 } else { 0.0 },
                    c(tone::EDGE),
                )
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(glyph("cut", 11.0, tone::SECONDARY))
                .child(caption(
                    "按切镜",
                    10.5,
                    font::MEDIUM,
                    if s.stage3d.ui.use_shot_cuts {
                        tone::INK
                    } else {
                        tone::MUTED
                    },
                ))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.use_shot_cuts = !s.stage3d.ui.use_shot_cuts;
                    tx.instant();
                }),
        )
        .child(
            row()
                .key("stage3d-tl-fps-btn")
                .button_role()
                .label(format!("切换帧率（当前 {fps}fps）"))
                .h(22.0)
                .px(6.0)
                .gap(3.0)
                .center()
                .radius(radius::SMALL)
                .fill(c(if s.stage3d.ui.fps_menu_open {
                    tone::CARD
                } else {
                    tone::PANEL
                }))
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(caption(
                    format!("帧率 {fps}"),
                    10.5,
                    font::NORMAL,
                    tone::SECONDARY,
                ))
                .child(glyph("drop", 8.5, tone::MUTED))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    let next = !s.stage3d.ui.fps_menu_open;
                    s.stage3d.ui.close_popups();
                    s.stage3d.ui.fps_menu_open = next;
                    tx.instant();
                }),
        )
        .child(
            row()
                .h(22.0)
                .px(6.0)
                .gap(4.0)
                .items_center()
                .radius(5.0)
                .fill(c(tone::CARD))
                .child(caption("总时长", 10.0, font::NORMAL, tone::MUTED))
                .child(dur_btn("stage3d-tl-dur-dec", "−", move |s, tx| {
                    let next_end = end.saturating_sub(fps * 5).max(fps * 3);
                    s.stage_apply_ops(
                        &[StageOp::SetTimelineRange {
                            fps: None,
                            start_frame: None,
                            end_frame: Some(next_end),
                        }],
                        false,
                    );
                    tx.instant();
                }))
                .child(caption(
                    format!("{total_sec:.0} 秒"),
                    10.0,
                    font::MEDIUM,
                    tone::INK,
                ))
                .child(dur_btn("stage3d-tl-dur-inc", "+", move |s, tx| {
                    let next_end = (end + fps * 5).min(900);
                    s.stage_apply_ops(
                        &[StageOp::SetTimelineRange {
                            fps: None,
                            start_frame: None,
                            end_frame: Some(next_end),
                        }],
                        false,
                    );
                    tx.instant();
                })),
        );

    if w >= 920.0 {
        right_bar = right_bar.child(
            row()
                .h(22.0)
                .gap(4.0)
                .items_center()
                .child(dur_btn("stage3d-tl-zoom-out", "−", |s, tx| {
                    s.stage3d.ui.timeline_zoom =
                        (s.stage3d.ui.timeline_zoom - 0.25).clamp(0.5, 2.0);
                    tx.instant();
                }))
                .child(
                    el().key("stage3d-tl-zoom-slider")
                        .size(48.0, 12.0)
                        .center()
                        .cursor(Cursor::Pointer)
                        .on_drag(|s: &mut Studio, d: &mut Drag, tx: &mut Tx| {
                            if matches!(d.phase, Phase::Down | Phase::Move) {
                                let frac = (d.x / d.w.max(1.0)).clamp(0.0, 1.0);
                                s.stage3d.ui.timeline_zoom = (0.5 + frac * 1.5).clamp(0.5, 2.0);
                                tx.instant();
                            }
                        })
                        .child(
                            el().absolute(0.0, 5.0)
                                .size(48.0, 2.0)
                                .radius(1.0)
                                .fill(c(tone::EDGE_STRONG)),
                        )
                        .child(
                            el().absolute((zoom_frac * 40.0).clamp(0.0, 40.0), 2.0)
                                .size(8.0, 8.0)
                                .radius(4.0)
                                .fill(c(tone::INK)),
                        ),
                )
                .child(dur_btn("stage3d-tl-zoom-in", "+", |s, tx| {
                    s.stage3d.ui.timeline_zoom =
                        (s.stage3d.ui.timeline_zoom + 0.25).clamp(0.5, 2.0);
                    tx.instant();
                }))
                .child(caption(
                    format!("{zoom:.1}×"),
                    10.0,
                    font::NORMAL,
                    tone::MUTED,
                )),
        );
    }

    let mut bar = el()
        .key("stage3d-timeline")
        .size(w, h)
        .fill(c(tone::PANEL))
        .child(el().absolute(0.0, 0.0).size(w, 1.0).fill(c(tone::EDGE)))
        .child(
            row()
                .absolute(0.0, 0.0)
                .size(w, 34.0)
                .px(12.0)
                .items_center()
                .child(left_bar)
                .child(el().grow(1.0))
                .child(right_bar),
        );

    if !open {
        return bar;
    }

    let label_w = 156.0;
    let track_x = label_w;
    let track_w = (w - track_x).max(200.0);
    let span = (end - start).max(1) as f32;
    let visible_span = (span / zoom).max(fps as f32);
    let frame_to_x = move |f: u32| -> f32 {
        (((f.saturating_sub(start)) as f32 / visible_span) * (track_w - 18.0))
            .clamp(0.0, track_w - 4.0)
    };

    bar = bar
        .child(el().absolute(0.0, 34.0).size(w, 1.0).fill(c(tone::EDGE)))
        .child(
            el().absolute(label_w - 1.0, 34.0)
                .size(1.0, (h - 34.0).max(0.0))
                .fill(c(tone::EDGE)),
        );

    // Ruler row (`当前时间` | `0s  0.5s  1s  1.5s ...` with vertical track gridlines!)
    let ruler_y = 34.0;
    let cut_y = (h - 36.0).max(ruler_y + 92.0);
    let lanes_h = (cut_y - (ruler_y + 24.0)).max(24.0);
    bar = bar
        .child(caption("当前时间", 10.0, font::NORMAL, tone::MUTED).absolute(12.0, ruler_y + 6.0));
    let mut ruler = el()
        .key("stage3d-tl-ruler")
        .absolute(track_x, ruler_y)
        .size(track_w, 24.0)
        .fill(c(tone::PANEL_QUIET))
        .cursor(Cursor::Pointer)
        .on_drag(move |s: &mut Studio, d: &mut Drag, tx: &mut Tx| {
            if matches!(d.phase, Phase::Down | Phase::Move) {
                let rel = (d.x / (d.w - 18.0).max(1.0)).clamp(0.0, 1.0);
                let target_f = start + (rel * visible_span).round() as u32;
                s.stage3d.ui.set_frame(target_f, start, end);
                s.stage3d.bump();
                tx.instant();
            }
        });

    let vis_secs = (visible_span / fps as f32).max(1.0);
    let major_step_s = if vis_secs <= 6.0 {
        0.5f32
    } else if vis_secs <= 14.0 {
        1.0
    } else {
        2.0
    };
    // Single-Shape canvas draws ALL major ticks, Jimeng 5-subdivision minor ticks,
    // and vertical lane gridlines in ONE draw call (slashes ~45 layout nodes!).
    let mut tick_shape = Shape::new();
    let total_h = 24.0 + lanes_h;
    let major_c = c(tone::EDGE_STRONG);
    let minor_c = c(tone::EDGE);
    let grid_c = c(tone::EDGE_SOFT).alpha(0.55);
    let steps = (vis_secs / major_step_s).ceil() as usize;
    for step in 0..=steps {
        let sec = step as f32 * major_step_s;
        let f = start + (sec * fps as f32).round() as u32;
        let x = frame_to_x(f);
        if x > track_w - 6.0 {
            break;
        }
        let lbl = if (sec - sec.round()).abs() < 0.05 {
            format!("{:.0}s", sec)
        } else {
            format!("{sec:.1}s")
        };
        let lbl_x = (x + if step == 0 { 6.0 } else { 3.0 }).min((track_w - 28.0).max(0.0));
        ruler = ruler.child(caption(lbl, 9.5, font::NORMAL, tone::MUTED).absolute(lbl_x, 3.0));
        tick_shape = tick_shape
            .line([x, 15.0], [x, 24.0], 1.0, LineCap::Butt, major_c)
            .line([x, 24.0], [x, total_h], 1.0, LineCap::Butt, grid_c);
        // Jimeng 5-subdivision fine ticks between major marks
        for sub_i in 1..5 {
            let sf =
                start + ((sec + major_step_s * (sub_i as f32 * 0.2)) * fps as f32).round() as u32;
            let sx = frame_to_x(sf);
            if sx > x + 3.0 && sx < track_w - 4.0 {
                tick_shape = tick_shape.line([sx, 19.5], [sx, 24.0], 1.0, LineCap::Butt, minor_c);
            }
        }
    }
    bar = bar.child(ruler).child(
        canvas(tick_shape)
            .absolute(track_x, ruler_y)
            .size(track_w, total_h),
    );

    // Entity track rows with disclosure chevrons (`> 机位`, `> 角色`)
    let has_anim = |eid: &str| {
        scene
            .timeline
            .action_clips
            .iter()
            .any(|c| c.actor_id == eid)
            || scene
                .timeline
                .tracks
                .iter()
                .any(|t| t.entity_id == eid && !t.keyframes.is_empty())
            || scene
                .trajectories
                .iter()
                .any(|t| t.target_entity.as_deref() == Some(eid))
    };
    let mut entities: Vec<(String, String, bool)> = Vec::new();
    for cam in scene.cameras.iter().take(1) {
        if !s.stage3d.ui.hide_static_tracks || has_anim(&cam.id) {
            entities.push((cam.id.clone(), cam.name.clone(), true));
        }
    }
    for a in scene.actors.iter().take(2) {
        if !s.stage3d.ui.hide_static_tracks || has_anim(&a.id) {
            entities.push((a.id.clone(), a.name.clone(), false));
        }
    }

    let rows_top = ruler_y + 24.0;
    let row_h = 24.0;
    let mut cur_y = rows_top;
    for (idx, (eid, name, is_cam)) in entities.iter().enumerate() {
        if cur_y + row_h > cut_y {
            break;
        }
        let expanded = s.stage3d.ui.timeline_expanded.iter().any(|id| id == eid);
        let eid_exp = eid.clone();
        let eid_menu = eid.clone();
        let is_cam_v = *is_cam;
        let icon = if is_cam_v { "camera" } else { "person" };

        bar = bar.child(
            row()
                .absolute(0.0, cur_y)
                .size(label_w - 1.0, row_h)
                .px(8.0)
                .gap(4.0)
                .items_center()
                .child(
                    el().key(format!("stage3d-tl-exp-{idx}"))
                        .button_role()
                        .label(format!("展开 {name} 轨道"))
                        .size(16.0, 16.0)
                        .center()
                        .radius(3.0)
                        .hover(c(tone::HOVER))
                        .cursor(Cursor::Pointer)
                        .child(glyph(
                            if expanded { "drop" } else { "right" },
                            8.0,
                            tone::MUTED,
                        ))
                        .on_press(move |s: &mut Studio, tx: &mut Tx| {
                            s.stage3d.ui.toggle_timeline_expanded(&eid_exp);
                            tx.instant();
                        }),
                )
                .child(glyph(icon, 11.5, tone::MUTED))
                .child(caption(name, font::MICRO, font::NORMAL, tone::INK))
                .child(el().grow(1.0))
                .child(
                    el().key(format!("stage3d-tl-add-kf-{idx}"))
                        .button_role()
                        .label(format!("{name} · 添加"))
                        .size(18.0, 18.0)
                        .center()
                        .radius(4.0)
                        .hover(c(tone::HOVER))
                        .cursor(Cursor::Pointer)
                        .child(caption("+", font::MICRO, font::MEDIUM, tone::MUTED))
                        .on_press(move |s: &mut Studio, tx: &mut Tx| {
                            let target = if is_cam_v {
                                TimelineMenu::CameraRow(eid_menu.clone())
                            } else {
                                TimelineMenu::ActorRow(eid_menu.clone())
                            };
                            let next = if s.stage3d.ui.timeline_menu.as_ref() == Some(&target) {
                                None
                            } else {
                                Some(target)
                            };
                            s.stage3d.ui.close_popups();
                            s.stage3d.ui.timeline_menu = next;
                            tx.instant();
                        }),
                ),
        );

        let mut lane = el().absolute(track_x, cur_y).size(track_w, row_h).child(
            el().absolute(0.0, row_h - 1.0)
                .size(track_w, 1.0)
                .fill(c(tone::EDGE_SOFT)),
        );

        for (ci, clip) in scene
            .timeline
            .action_clips
            .iter()
            .filter(|c| c.actor_id == *eid)
            .enumerate()
        {
            let x0 = frame_to_x(clip.start_frame);
            let x1 = frame_to_x(clip.end_frame);
            let cw = (x1 - x0).max(34.0);
            let swatch = tone::TIMELINE[ci % tone::TIMELINE.len()];
            let clip_id = clip.id.clone();
            let clip_name = action_presets()
                .iter()
                .find(|a| a.id == clip.action_id)
                .map_or(clip.action_id.as_str(), |a| a.name);
            lane = lane.child(
                row()
                    .absolute(x0, 3.0)
                    .size(cw, 18.0)
                    .px(6.0)
                    .gap(4.0)
                    .items_center()
                    .radius(radius::CHIP)
                    .fill(c(tone::CARD))
                    .border(1.0, c(swatch).alpha(0.75))
                    .child(el().size(4.0, 10.0).radius(2.0).fill(c(swatch)))
                    .child(caption(clip_name, 9.5, font::MEDIUM, tone::INK))
                    .child(el().grow(1.0))
                    .child(
                        el().key(format!("stage3d-tl-rm-clip-{clip_id}"))
                            .button_role()
                            .label(format!("删除动作片段 {clip_name}"))
                            .size(14.0, 14.0)
                            .center()
                            .radius(3.0)
                            .hover(c(tone::HOVER))
                            .cursor(Cursor::Pointer)
                            .child(caption("×", 9.5, font::MEDIUM, tone::MUTED))
                            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                                s.stage_apply_ops(
                                    &[StageOp::RemoveActionClip {
                                        id: clip_id.clone(),
                                    }],
                                    false,
                                );
                                tx.instant();
                            }),
                    ),
            );
        }

        for tr in scene.timeline.tracks.iter().filter(|t| t.entity_id == *eid) {
            for kf in &tr.keyframes {
                let x = frame_to_x(kf.frame);
                lane = lane.child(
                    el().absolute((x - 3.5).clamp(2.0, track_w - 10.0), 8.5)
                        .size(7.0, 7.0)
                        .radius(1.5)
                        .fill(c(tone::BLUE)),
                );
            }
        }
        bar = bar.child(lane);
        cur_y += row_h;

        // Expanded channel sub-rows (`位置 / 旋转` or `位置 / 注视点`) with real keyframes
        if expanded && cur_y + 18.0 <= cut_y {
            let channels: &[(&str, AnimChannel)] = if is_cam_v {
                &[
                    ("位置", AnimChannel::Position),
                    ("注视点", AnimChannel::CameraTarget),
                ]
            } else {
                &[
                    ("位置", AnimChannel::Position),
                    ("旋转", AnimChannel::Rotation),
                ]
            };
            for &(ch_label, ch_kind) in channels {
                if cur_y + 18.0 > cut_y {
                    break;
                }
                let mut sub_lane = el().absolute(track_x, cur_y).size(track_w, 18.0).child(
                    el().absolute(0.0, 17.0)
                        .size(track_w, 1.0)
                        .fill(c(tone::EDGE_SOFT).alpha(0.5)),
                );
                for tr in scene
                    .timeline
                    .tracks
                    .iter()
                    .filter(|t| t.entity_id == *eid && t.channel == ch_kind)
                {
                    for kf in &tr.keyframes {
                        let x = frame_to_x(kf.frame);
                        sub_lane = sub_lane.child(
                            el().absolute((x - 3.0).clamp(2.0, track_w - 8.0), 6.0)
                                .size(6.0, 6.0)
                                .radius(1.5)
                                .fill(c(tone::BLUE)),
                        );
                    }
                }
                bar = bar
                    .child(
                        caption(ch_label, 9.5, font::NORMAL, tone::MUTED)
                            .absolute(28.0, cur_y + 3.0),
                    )
                    .child(sub_lane);
                cur_y += 18.0;
            }
        }
    }

    // Bottom pinned row: `分镜编排 +`
    bar = bar
        .child(el().absolute(0.0, cut_y).size(w, 1.0).fill(c(tone::EDGE)))
        .child(
            row()
                .absolute(0.0, cut_y + 1.0)
                .size(label_w - 1.0, 34.0)
                .px(12.0)
                .items_center()
                .child(caption(
                    "分镜编排",
                    font::MICRO,
                    font::MEDIUM,
                    tone::SECONDARY,
                ))
                .child(el().grow(1.0))
                .child(
                    el().key("stage3d-tl-add-cut")
                        .button_role()
                        .label("添加分镜")
                        .size(20.0, 20.0)
                        .center()
                        .radius(4.0)
                        .hover(c(tone::HOVER))
                        .cursor(Cursor::Pointer)
                        .child(caption("+", font::CAPTION, font::MEDIUM, tone::INK))
                        .on_press(|s: &mut Studio, tx: &mut Tx| {
                            let next = if s.stage3d.ui.timeline_menu == Some(TimelineMenu::ShotCut)
                            {
                                None
                            } else {
                                Some(TimelineMenu::ShotCut)
                            };
                            s.stage3d.ui.close_popups();
                            s.stage3d.ui.timeline_menu = next;
                            tx.instant();
                        }),
                ),
        );

    let mut cut_lane = el().absolute(track_x, cut_y + 1.0).size(track_w, 34.0);
    if scene.timeline.shot_cuts.is_empty() {
        cut_lane = cut_lane.child(
            caption("选择机位并添加分镜", 10.5, font::NORMAL, tone::MUTED).absolute(10.0, 9.0),
        );
    } else {
        for cut in &scene.timeline.shot_cuts {
            let x0 = frame_to_x(cut.start_frame);
            let x1 = frame_to_x(cut.end_frame);
            let cw = (x1 - x0).max(40.0);
            let cam_label = scene
                .cameras
                .iter()
                .find(|c| c.id == cut.camera_id)
                .map_or(cut.camera_id.as_str(), |c| c.name.as_str());
            cut_lane = cut_lane.child(
                row()
                    .absolute(x0, 6.0)
                    .size(cw, 22.0)
                    .px(6.0)
                    .gap(4.0)
                    .items_center()
                    .radius(radius::SMALL)
                    .fill(c(tone::CARD))
                    .border(1.0, c(tone::EDGE_STRONG))
                    .child(glyph("camera", 10.0, tone::SECONDARY))
                    .child(caption(cam_label, 10.0, font::MEDIUM, tone::INK))
                    .child(el().grow(1.0))
                    .child(
                        el().key(format!("stage3d-tl-rm-cut-{}", cut.start_frame))
                            .button_role()
                            .label("清空分镜编排")
                            .size(14.0, 14.0)
                            .center()
                            .radius(3.0)
                            .hover(c(tone::HOVER))
                            .cursor(Cursor::Pointer)
                            .child(caption("×", 9.5, font::MEDIUM, tone::MUTED))
                            .on_press(|s: &mut Studio, tx: &mut Tx| {
                                s.stage_apply_ops(&[StageOp::ClearShotCuts], false);
                                tx.instant();
                            }),
                    ),
            );
        }
    }
    bar = bar.child(cut_lane);

    // Playhead cap + crisp vertical needle matching `jm_deep_02b_actor_loaded.png`
    let head_x = track_x + frame_to_x(cur);
    bar = bar
        .child(
            el().absolute(head_x - 3.0, ruler_y)
                .size(7.0, 5.0)
                .radius(1.5)
                .fill(c(tone::INK)),
        )
        .child(
            el().absolute(head_x, ruler_y)
                .size(1.5, (h - ruler_y).max(0.0))
                .fill(c(tone::INK)),
        );

    if let Some(ref menu) = s.stage3d.ui.timeline_menu {
        bar = bar.child(draw_timeline_menu(s, menu));
    }

    if s.stage3d.ui.fps_menu_open {
        let mut fpop = col()
            .key("stage3d-tl-fps-menu")
            .absolute((w - 280.0).max(160.0), 34.0)
            .w(84.0)
            .px(4.0)
            .py(4.0)
            .gap(2.0)
            .radius(radius::ELEMENT)
            .fill(c(tone::PANEL))
            .border(1.0, c(tone::EDGE_STRONG))
            .hit();
        for fval in [24u32, 25, 30, 60] {
            let active = fps == fval;
            fpop = fpop.child(
                row()
                    .key(format!("stage3d-tl-fps-{fval}"))
                    .button_role()
                    .label(format!("{fval} fps"))
                    .w(76.0)
                    .h(22.0)
                    .px(8.0)
                    .items_center()
                    .radius(radius::SMALL)
                    .fill(c(if active { tone::CARD } else { tone::PANEL }))
                    .hover(c(tone::HOVER))
                    .cursor(Cursor::Pointer)
                    .child(caption(
                        format!("{fval} fps"),
                        10.0,
                        font::MEDIUM,
                        tone::INK,
                    ))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.stage_apply_ops(
                            &[StageOp::SetTimelineRange {
                                fps: Some(fval),
                                start_frame: None,
                                end_frame: None,
                            }],
                            false,
                        );
                        s.stage3d.ui.fps_menu_open = false;
                        tx.instant();
                    }),
            );
        }
        bar = bar.child(fpop);
    }

    bar
}
