//! 1:1 Jimeng-aligned collapsible Left `资产` panel:
//! - Header: `[cube] 资产` + collapse sidebar toggle
//! - 4 icon-only underline tabs (`角色 | 物体 | 背景 | 机位`)
//! - Live `🔍 搜索素材` search bar filtering active cards immediately
//! - Sub-filter chips + full-width `+ 添加角色 / 导入 .glb / 纯色影棚` button
//! - 2-column REAL 3D-rendered visual thumbnail cards for all 12 character body
//!   presets, 17 geometric & furniture props, canvas backdrops, and 14+ camera angles
mod tiles;
use crate::studio::{
    Studio,
    controls::glyph,
    stage3d::actions::{ACTOR_PRESETS, PROP_PRESETS},
};
use paida_core::stage3d::{
    ActorPreset, BackgroundMode, GeometrySource, PropShape, StageOp, action_presets,
    ops::presets::cameras, pose_presets,
};
use paida_feature_stage3d::{GizmoTool, LeftTab, PlacementKind, StageMode};
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font, radius},
};
use rune::{Cursor, El, Pixels, ScrollSpec, SurfaceFit, TextStyle, Tx, col, el, row, text_input};
use tiles::{custom_path_card, icon_tile, motion_tile, section_label, thumb_tile, wide_add_btn};

pub fn draw(s: &Studio, w: f32, h: f32) -> El {
    let tab = s.stage3d.ui.left_tab;
    let sub = s.stage3d.ui.asset_subfilter;
    let inner_w = (w - 20.0).max(120.0);

    // 1. Header: `[cube] 资产` + collapse button
    let header = row()
        .absolute(0.0, 0.0)
        .size(w, 36.0)
        .px(12.0)
        .items_center()
        .child(glyph("cube", 13.0, tone::SECONDARY))
        .child(el().size(6.0, 1.0))
        .child(caption("资产", font::CAPTION, font::MEDIUM, tone::INK))
        .child(el().grow(1.0))
        .child(
            el().key("stage3d-left-collapse")
                .button_role()
                .label("收起资产面板")
                .size(24.0, 24.0)
                .center()
                .radius(radius::SMALL)
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(glyph("side", 13.0, tone::MUTED))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.left_collapsed = true;
                    s.stage3d.bump();
                    tx.instant();
                }),
        );

    // 2. 4 icon-only underline tabs (`角色 | 物体 | 背景 | 机位`)
    let tabs = [
        LeftTab::Actors,
        LeftTab::Props,
        LeftTab::Backdrop,
        LeftTab::Cameras,
    ];
    let tab_w = (w / 4.0).floor();
    let mut tab_strip = el()
        .absolute(0.0, 36.0)
        .size(w, 34.0)
        .child(el().absolute(0.0, 33.0).size(w, 1.0).fill(c(tone::EDGE)));
    for (idx, t) in tabs.into_iter().enumerate() {
        let active = tab == t;
        let x = idx as f32 * tab_w;
        let mut cell = el()
            .key(format!("stage3d-ltab-{idx}"))
            .button_role()
            .label(t.label())
            .absolute(x, 0.0)
            .size(tab_w, 34.0)
            .center()
            .hover(c(tone::HOVER_SOFT))
            .cursor(Cursor::Pointer)
            .child(glyph(
                t.icon(),
                15.0,
                if active { tone::INK } else { tone::MUTED },
            ))
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                s.stage3d.ui.left_tab = t;
                s.stage3d.ui.asset_subfilter = 0;
                tx.instant();
            });
        if active {
            cell = cell.child(el().absolute(0.0, 32.0).size(tab_w, 2.0).fill(c(tone::INK)));
        }
        tab_strip = tab_strip.child(cell);
    }

    // 3. Live Jimeng `🔍 搜索素材` search input right under the 4 tabs
    let search_focused = s.stage3d.asset_search.focused;
    let search_bar = row()
        .absolute(10.0, 78.0)
        .size(inner_w, 26.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(radius::SMALL)
        .fill(c(tone::CARD))
        .border(if search_focused { 1.0 } else { 0.0 }, c(tone::EDGE_STRONG))
        .child(glyph("search", 11.5, tone::MUTED))
        .child(
            text_input(
                &s.stage3d.asset_search,
                TextStyle::new(font::MICRO, font::NORMAL),
            )
            .key("stage3d-asset-search")
            .label("搜索素材")
            .color(c(tone::INK))
            .placeholder("搜索素材", c(tone::PLACEHOLDER))
            .caret(c(tone::BLUE), c(tone::SELECTION))
            .on_edit(|s: &mut Studio| &mut s.stage3d.asset_search)
            .size((inner_w - 34.0).max(60.0), 16.0),
        );

    // 4. Sub-filter chips matching Jimeng (`全部 | 我的`, `全部 | 几何体 | 简模物体 | 校准`, etc.)
    let filters: &[&str] = match tab {
        LeftTab::Actors => &["全部", "姿势", "动作"],
        LeftTab::Props => &["全部", "几何体", "简模", "实尺", "我的"],
        LeftTab::Backdrop => &["全部", "全景", "平面"],
        LeftTab::Cameras => {
            if s.stage3d.ui.mode == StageMode::Dynamic {
                &["机位", "运镜"]
            } else {
                &["全部"]
            }
        }
    };
    let mut sub_row = row().absolute(10.0, 114.0).h(22.0).gap(2.0).items_center();
    for (i, label) in filters.iter().enumerate() {
        let active = sub == i as u8;
        sub_row = sub_row.child(
            el().key(format!("stage3d-sub-{i}"))
                .button_role()
                .label(*label)
                .h(21.0)
                .px(5.0)
                .center()
                .radius(radius::SMALL)
                .fill(c(if active { tone::CARD } else { tone::PANEL_SIDE }))
                .hover(c(tone::HOVER_SOFT))
                .cursor(Cursor::Pointer)
                .child(caption(
                    *label,
                    10.0,
                    font::MEDIUM,
                    if active { tone::INK } else { tone::MUTED },
                ))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.asset_subfilter = i as u8;
                    tx.instant();
                }),
        );
    }

    let scroll_top = 142.0;
    let body = el()
        .key("stage3d-catalog-scroll")
        .absolute(10.0, scroll_top)
        .size(inner_w, (h - scroll_top - 8.0).max(100.0))
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.0)
        .child(build_grid(s, tab, sub, inner_w - 4.0));

    el().key("stage3d-left-panel")
        .size(w, h)
        .fill(c(tone::PANEL_SIDE))
        .child(el().absolute(w - 1.0, 0.0).size(1.0, h).fill(c(tone::EDGE)))
        .child(header)
        .child(tab_strip)
        .child(search_bar)
        .child(sub_row)
        .child(body)
}

fn matches_q(query: &str, text: &str) -> bool {
    query.is_empty() || text.to_lowercase().contains(query)
}

fn build_grid(s: &Studio, tab: LeftTab, sub: u8, w: f32) -> El {
    let mut stack = col().w(w).gap(8.0);
    let cell_w = ((w - 8.0) * 0.5).floor();
    let q = s.stage3d.asset_search.text.trim().to_lowercase();

    match tab {
        LeftTab::Actors => {
            stack = stack.child(section_label("我的")).child(wide_add_btn(
                "stage3d-add-actor-quick",
                "+ 添加角色",
                w,
                |s, tx| {
                    let n = s.stage3d.scene.as_ref().map_or(0, |sc| sc.actors.len());
                    let x = ((n as f32) - 1.0) * 0.85;
                    s.stage_apply_ops(
                        &[StageOp::AddActor {
                            id: None,
                            name: format!("角色 {}", n + 1),
                            preset: ActorPreset::AdultMale,
                            position: [x, 0.0, 0.0],
                            rotation_deg: [0.0, 0.0, 0.0],
                            color_index: Some(n as u8),
                            character_node: None,
                            outfit_label: None,
                            pose_preset: Some("stand".into()),
                        }],
                        false,
                    );
                    tx.instant();
                },
            ));

            if sub == 1 {
                stack = stack.child(section_label("静态姿势预设"));
                let list: Vec<_> = pose_presets()
                    .iter()
                    .filter(|p| matches_q(&q, p.name) || matches_q(&q, p.id))
                    .collect();
                let pids: Vec<&str> = list.iter().map(|p| p.id).collect();
                s.stage3d.thumbs.prewarm_poses(&pids);
                for pair in list.chunks(2) {
                    let mut r = row().gap(8.0);
                    for p in pair {
                        let pid = p.id;
                        let px = s.stage3d.thumbs.pose(pid);
                        r = r.child(thumb_tile(
                            format!("stage3d-lpose-{pid}"),
                            &px,
                            p.name,
                            "静态姿势",
                            cell_w,
                            move |s, tx| {
                                if let Some(aid) = active_or_first_actor(s) {
                                    s.stage_apply_ops(
                                        &[StageOp::SetPose {
                                            actor_id: aid,
                                            preset_id: pid.into(),
                                        }],
                                        false,
                                    );
                                }
                                tx.instant();
                            },
                        ));
                    }
                    stack = stack.child(r);
                }
            } else if sub == 2 {
                stack = stack.child(section_label("动作库"));
                let list: Vec<_> = action_presets()
                    .iter()
                    .filter(|a| matches_q(&q, a.name) || matches_q(&q, a.id))
                    .collect();
                let aids: Vec<&str> = list.iter().map(|a| a.id).collect();
                s.stage3d.thumbs.prewarm_actions(&aids);
                for pair in list.chunks(2) {
                    let mut r = row().gap(8.0);
                    for a in pair {
                        let aid = a.id;
                        let dur = a.default_frames;
                        let loops = a.loops;
                        let px = s.stage3d.thumbs.action(aid);
                        let sub_txt = format!("{dur}F · {}", if loops { "循环" } else { "单次" });
                        r = r.child(thumb_tile(
                            format!("stage3d-lact-{aid}"),
                            &px,
                            a.name,
                            &sub_txt,
                            cell_w,
                            move |s, tx| {
                                if let Some(actor_id) = active_or_first_actor(s) {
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
                                } else {
                                    s.stage3d.set_notice("请先添加角色");
                                }
                                tx.instant();
                            },
                        ));
                    }
                    stack = stack.child(r);
                }
            } else {
                // All 12 Jimeng mannequin presets with REAL 3D rendered studio thumbnails!
                stack = stack.child(section_label("预设"));
                let list: Vec<_> = ACTOR_PRESETS
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, name, _))| matches_q(&q, name))
                    .collect();
                let presets: Vec<ActorPreset> = list.iter().map(|(_, (p, _, _))| *p).collect();
                s.stage3d.thumbs.prewarm_actors(&presets);
                for pair in list.chunks(2) {
                    let mut r = row().gap(8.0);
                    for &(idx, &(preset, name, tag)) in pair {
                        let px = s.stage3d.thumbs.actor(preset);
                        let name_s = name.to_owned();
                        r = r.child(thumb_tile(
                            format!("stage3d-add-actor-{idx}"),
                            &px,
                            name,
                            tag,
                            cell_w,
                            move |s, tx| {
                                s.stage3d.ui.pending_placement = Some(PlacementKind::Actor {
                                    preset_index: idx,
                                    name: name_s.clone(),
                                });
                                tx.instant();
                            },
                        ));
                    }
                    stack = stack.child(r);
                }
            }
        }
        LeftTab::Props => {
            stack = stack.child(section_label("我的")).child(wide_add_btn(
                "stage3d-import-glb",
                "+ 添加物体 (.glb)",
                w,
                |s, tx| {
                    s.stage_import_glb_dialog(tx);
                },
            ));

            if sub == 3 {
                // Real-scale Calibration Room presets & measurement
                stack = stack.child(section_label("实尺房间与标尺"));
                stack = stack
                    .child(
                        row()
                            .gap(8.0)
                            .child(icon_tile(
                                "stage3d-cal-office".into(),
                                "frame",
                                "实测办公室",
                                "6.2×4.5×3m",
                                cell_w,
                                |s, tx| {
                                    s.stage_apply_ops(
                                        &[StageOp::SetCalibrationRoom {
                                            width_m: 6.2,
                                            depth_m: 4.5,
                                            height_m: 3.0,
                                            source: GeometrySource::Measured,
                                        }],
                                        true,
                                    );
                                    tx.instant();
                                },
                            ))
                            .child(icon_tile(
                                "stage3d-cal-studio".into(),
                                "frame",
                                "实测影棚",
                                "8.0×6.0×4m",
                                cell_w,
                                |s, tx| {
                                    s.stage_apply_ops(
                                        &[StageOp::SetCalibrationRoom {
                                            width_m: 8.0,
                                            depth_m: 6.0,
                                            height_m: 4.0,
                                            source: GeometrySource::Measured,
                                        }],
                                        true,
                                    );
                                    tx.instant();
                                },
                            )),
                    )
                    .child(wide_add_btn(
                        "stage3d-cal-measure",
                        "+ 添加主墙宽度标尺",
                        w,
                        |s, tx| {
                            let (rw, rd) = s
                                .stage3d
                                .scene
                                .as_ref()
                                .and_then(|sc| sc.calibration.room.as_ref())
                                .map_or((6.0, 4.5), |r| (r.width_m, r.depth_m));
                            s.stage_apply_ops(
                                &[StageOp::SetMeasurement {
                                    id: None,
                                    label: format!("墙宽 {rw:.1}m"),
                                    from: [-rw * 0.5, 0.05, -rd * 0.5],
                                    to: [rw * 0.5, 0.05, -rd * 0.5],
                                    distance_m: rw,
                                    source: GeometrySource::Measured,
                                }],
                                true,
                            );
                            tx.instant();
                        },
                    ));
            } else if sub == 4 {
                stack = stack.child(section_label("项目共享模型库"));
                let models = s.session.stage_list_models().unwrap_or_default();
                if models.is_empty() {
                    stack = stack.child(
                        caption(
                            "暂无共享模型。导入的 .glb 可在多集片场直接复用。",
                            font::MICRO,
                            font::NORMAL,
                            tone::MUTED,
                        )
                        .w(w)
                        .wrap(),
                    );
                } else {
                    for pair in models.chunks(2) {
                        let mut r = row().gap(8.0);
                        for m in pair {
                            let m_name = m.name.clone();
                            let m_file = m.file.clone();
                            let sub_txt = format!("{} 面", m.triangles);
                            let dims = [
                                (m.bounds_max[0] - m.bounds_min[0]).clamp(0.2, 10.0),
                                (m.bounds_max[1] - m.bounds_min[1]).clamp(0.2, 10.0),
                                (m.bounds_max[2] - m.bounds_min[2]).clamp(0.2, 10.0),
                            ];
                            r = r.child(icon_tile(
                                format!("stage3d-glb-{}", m.sha256),
                                "cube",
                                &m.name,
                                &sub_txt,
                                cell_w,
                                move |s, tx| {
                                    s.stage_apply_ops(
                                        &[StageOp::AddProp {
                                            id: None,
                                            name: m_name.clone(),
                                            shape: PropShape::GlbModel,
                                            dimensions: Some(dims),
                                            position: [0.0, 0.0, 0.0],
                                            rotation_deg: [0.0, 0.0, 0.0],
                                            source: GeometrySource::Manual,
                                            model_asset: Some(m_file.clone()),
                                            material_node: None,
                                            material_label: None,
                                        }],
                                        false,
                                    );
                                    tx.instant();
                                },
                            ));
                        }
                        stack = stack.child(r);
                    }
                }
            } else {
                // Real 3D whitebox geometric & furniture props matching `jm_deep_17_tab_props.png`
                let title = match sub {
                    1 => "几何体",
                    2 => "简模物体",
                    _ => "几何体与简模物体",
                };
                stack = stack.child(section_label(title));
                let list: Vec<_> = PROP_PRESETS
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, name, tag, _, is_geo))| {
                        let sub_ok = match sub {
                            1 => *is_geo,
                            2 => !*is_geo,
                            _ => true,
                        };
                        sub_ok && (matches_q(&q, name) || matches_q(&q, tag))
                    })
                    .collect();
                let prop_items: Vec<(PropShape, [f32; 3])> = list
                    .iter()
                    .map(|(_, (sh, _, _, dims, _))| (*sh, *dims))
                    .collect();
                s.stage3d.thumbs.prewarm_props(&prop_items);
                for pair in list.chunks(2) {
                    let mut r = row().gap(8.0);
                    for &(idx, &(shape, name, tag, dims, _)) in pair {
                        let px = s.stage3d.thumbs.prop(shape, dims);
                        let name_s = name.to_owned();
                        r = r.child(thumb_tile(
                            format!("stage3d-add-prop-{idx}"),
                            &px,
                            name,
                            tag,
                            cell_w,
                            move |s, tx| {
                                s.stage3d.ui.pending_placement = Some(PlacementKind::Prop {
                                    shape_index: idx,
                                    name: name_s.clone(),
                                    dims,
                                });
                                tx.instant();
                            },
                        ));
                    }
                    stack = stack.child(r);
                }
            }
        }
        LeftTab::Backdrop => {
            stack = stack.child(section_label("我的")).child(wide_add_btn(
                "stage3d-bg-studio",
                "+ 恢复纯色影棚",
                w,
                |s, tx| {
                    s.stage_apply_ops(
                        &[StageOp::SetEnvironment {
                            bg_mode: Some(BackgroundMode::Color),
                            bg_color: None,
                            bg_source_node: Some(None),
                            bg_image: None,
                            ground_visible: None,
                            ground_snap: None,
                            ground_opacity: None,
                            ground_height: None,
                            show_labels: None,
                            show_skeleton: None,
                            key_light_intensity: None,
                            key_light_yaw_deg: None,
                            key_light_pitch_deg: None,
                            fill_light_intensity: None,
                        }],
                        false,
                    );
                    tx.instant();
                },
            ));

            stack = stack.child(section_label("画布图片"));
            let target_mode = if sub == 1 {
                BackgroundMode::Panorama
            } else {
                BackgroundMode::Image
            };
            let mode_tag = if sub == 1 {
                "全景背景"
            } else {
                "平面背景"
            };
            let mut imgs: Vec<_> = s
                .session
                .board
                .nodes
                .values()
                .filter_map(|n| n.image.as_ref().map(|p| (n.id, n.title.clone(), p.clone())))
                .filter(|(_, title, _)| matches_q(&q, title))
                .collect();
            imgs.sort_by_key(|(id, _, _)| *id);
            if imgs.is_empty() {
                stack = stack.child(
                    caption(
                        "画布暂无匹配图片。将参考图放入画布即可设为平面或 360° 全景背景。",
                        font::MICRO,
                        font::NORMAL,
                        tone::MUTED,
                    )
                    .w(w)
                    .wrap(),
                );
            } else {
                for pair in imgs.chunks(2) {
                    let mut r = row().gap(8.0);
                    for (nid, title, rel) in pair {
                        let nid_val = *nid;
                        let px = s.source_picture(rel, 140.0).pixels().clone();
                        let short: String = title.chars().take(7).collect();
                        r = r.child(thumb_tile(
                            format!("stage3d-bg-node-{nid_val}"),
                            &px,
                            &short,
                            mode_tag,
                            cell_w,
                            move |s, tx| {
                                s.stage_apply_ops(
                                    &[StageOp::SetEnvironment {
                                        bg_mode: Some(target_mode),
                                        bg_color: None,
                                        bg_source_node: Some(Some(nid_val)),
                                        bg_image: None,
                                        ground_visible: None,
                                        ground_snap: None,
                                        ground_opacity: None,
                                        ground_height: None,
                                        show_labels: None,
                                        show_skeleton: None,
                                        key_light_intensity: None,
                                        key_light_yaw_deg: None,
                                        key_light_pitch_deg: None,
                                        fill_light_intensity: None,
                                    }],
                                    false,
                                );
                                tx.instant();
                            },
                        ));
                    }
                    stack = stack.child(r);
                }
            }
        }
        LeftTab::Cameras => {
            let want_dynamic = sub == 1 && s.stage3d.ui.mode == StageMode::Dynamic;
            if want_dynamic {
                // 1:1 Jimeng `运镜` tab (`jm_r2_02_yunjing.png`): `固定注视点` (10) + `固定机位` (4) + `自定义路径` (3)
                let fixed_tgt: Vec<_> = cameras()
                    .iter()
                    .filter(|c| {
                        c.dynamic
                            && !matches!(
                                c.id,
                                "motion_pan_left"
                                    | "motion_pan_right"
                                    | "motion_tilt_up"
                                    | "motion_tilt_down"
                            )
                            && matches_q(&q, c.name)
                    })
                    .collect();
                let fixed_cam: Vec<_> = cameras()
                    .iter()
                    .filter(|c| {
                        c.dynamic
                            && matches!(
                                c.id,
                                "motion_pan_left"
                                    | "motion_pan_right"
                                    | "motion_tilt_up"
                                    | "motion_tilt_down"
                            )
                            && matches_q(&q, c.name)
                    })
                    .collect();
                let mut all_ids: Vec<&str> = fixed_tgt.iter().map(|c| c.id).collect();
                all_ids.extend(fixed_cam.iter().map(|c| c.id));
                s.stage3d.thumbs.prewarm_cameras(&all_ids);

                if !fixed_tgt.is_empty() {
                    stack = stack.child(section_label("固定注视点"));
                    for (ri, pair) in fixed_tgt.chunks(2).enumerate() {
                        let mut r = row().gap(6.0);
                        for (ci, preset) in pair.iter().enumerate() {
                            let pid = preset.id;
                            let idx = ri * 2 + ci;
                            let px = s.stage3d.thumbs.camera(pid);
                            r = r.child(motion_tile(
                                format!("stage3d-cam-motion-{idx}"),
                                &px,
                                preset.name,
                                cell_w,
                                move |s, tx| {
                                    let cam_id = s.stage3d.ui.active_camera_id.clone();
                                    let focus = active_or_first_actor(s);
                                    s.stage_apply_ops(
                                        &[StageOp::ApplyCameraPreset {
                                            camera_id: cam_id,
                                            preset_id: pid.into(),
                                            focus_actor: focus,
                                        }],
                                        false,
                                    );
                                    tx.instant();
                                },
                            ));
                        }
                        stack = stack.child(r);
                    }
                }

                if !fixed_cam.is_empty() {
                    stack = stack.child(section_label("固定机位"));
                    for (ri, pair) in fixed_cam.chunks(2).enumerate() {
                        let mut r = row().gap(6.0);
                        for (ci, preset) in pair.iter().enumerate() {
                            let pid = preset.id;
                            let idx = ri * 2 + ci;
                            let px = s.stage3d.thumbs.camera(pid);
                            r = r.child(motion_tile(
                                format!("stage3d-cam-pan-{idx}"),
                                &px,
                                preset.name,
                                cell_w,
                                move |s, tx| {
                                    let cam_id = s.stage3d.ui.active_camera_id.clone();
                                    let focus = active_or_first_actor(s);
                                    s.stage_apply_ops(
                                        &[StageOp::ApplyCameraPreset {
                                            camera_id: cam_id,
                                            preset_id: pid.into(),
                                            focus_actor: focus,
                                        }],
                                        false,
                                    );
                                    tx.instant();
                                },
                            ));
                        }
                        stack = stack.child(r);
                    }
                }

                // Jimeng `自定义路径` 3 action rows
                stack = stack
                    .child(section_label("自定义路径"))
                    .child(custom_path_card(
                        "stage3d-cpath-fixed-tgt",
                        "固定注视点",
                        "固定注视点，让机位沿路径移动",
                        w,
                        |s, tx| {
                            let cid = s.stage3d.ui.active_camera_id.clone().or_else(|| {
                                s.stage3d
                                    .scene
                                    .as_ref()
                                    .and_then(|sc| sc.cameras.first().map(|c| c.id.clone()))
                            });
                            s.stage3d.ui.select_entity(cid);
                            s.stage3d.ui.trajectory_walks = false;
                            s.stage3d.ui.trajectory_for_target = false;
                            s.stage3d.ui.tool = GizmoTool::Trajectory;
                            s.stage3d.ui.drawing_trajectory.clear();
                            s.stage3d.bump();
                            tx.instant();
                        },
                    ))
                    .child(custom_path_card(
                        "stage3d-cpath-fixed-cam",
                        "固定机位",
                        "固定机位位置，让注视点沿路径移动",
                        w,
                        |s, tx| {
                            let cid = s.stage3d.ui.active_camera_id.clone().or_else(|| {
                                s.stage3d
                                    .scene
                                    .as_ref()
                                    .and_then(|sc| sc.cameras.first().map(|c| c.id.clone()))
                            });
                            s.stage3d.ui.select_entity(cid);
                            s.stage3d.ui.trajectory_walks = false;
                            s.stage3d.ui.trajectory_for_target = true;
                            s.stage3d.ui.tool = GizmoTool::Trajectory;
                            s.stage3d.ui.drawing_trajectory.clear();
                            s.stage3d.bump();
                            tx.instant();
                        },
                    ))
                    .child(custom_path_card(
                        "stage3d-cpath-free",
                        "自由运镜",
                        "绘制自由机位运动轨迹",
                        w,
                        |s, tx| {
                            let cid = s.stage3d.ui.active_camera_id.clone().or_else(|| {
                                s.stage3d
                                    .scene
                                    .as_ref()
                                    .and_then(|sc| sc.cameras.first().map(|c| c.id.clone()))
                            });
                            s.stage3d.ui.select_entity(cid);
                            s.stage3d.ui.trajectory_walks = false;
                            s.stage3d.ui.trajectory_for_target = false;
                            s.stage3d.ui.tool = GizmoTool::Trajectory;
                            s.stage3d.ui.drawing_trajectory.clear();
                            s.stage3d.bump();
                            tx.instant();
                        },
                    ));
            } else {
                let list: Vec<_> = cameras()
                    .iter()
                    .filter(|c| !c.dynamic && matches_q(&q, c.name))
                    .collect();
                let cam_ids: Vec<&str> = list.iter().map(|c| c.id).collect();
                s.stage3d.thumbs.prewarm_cameras(&cam_ids);
                if matches_q(&q, "当前视角") {
                    let mut first_row = row().gap(8.0).child(icon_tile(
                        "stage3d-cam-from-view".into(),
                        "camera",
                        "当前视角",
                        "机位",
                        cell_w,
                        |s, tx| {
                            s.stage_create_camera_from_view();
                            tx.instant();
                        },
                    ));
                    if let Some(first) = list.first() {
                        let pid = first.id;
                        let px = s.stage3d.thumbs.camera(pid);
                        first_row = first_row.child(thumb_tile(
                            "stage3d-cam-preset-0".into(),
                            &px,
                            first.name,
                            "选择拍摄对象",
                            cell_w,
                            move |s, tx| {
                                let cam_id = s.stage3d.ui.active_camera_id.clone();
                                let focus = active_or_first_actor(s);
                                s.stage_apply_ops(
                                    &[StageOp::ApplyCameraPreset {
                                        camera_id: cam_id,
                                        preset_id: pid.into(),
                                        focus_actor: focus,
                                    }],
                                    false,
                                );
                                tx.instant();
                            },
                        ));
                    }
                    stack = stack.child(first_row);
                }
                let skip = usize::from(matches_q(&q, "当前视角"));
                let rest = list.get(skip..).unwrap_or(&[]);
                for (ri, pair) in rest.chunks(2).enumerate() {
                    let mut r = row().gap(8.0);
                    for (ci, preset) in pair.iter().enumerate() {
                        let pid = preset.id;
                        let idx = ri * 2 + ci + skip;
                        let px = s.stage3d.thumbs.camera(pid);
                        r = r.child(thumb_tile(
                            format!("stage3d-cam-preset-{idx}"),
                            &px,
                            preset.name,
                            "选择拍摄对象",
                            cell_w,
                            move |s, tx| {
                                let cam_id = s.stage3d.ui.active_camera_id.clone();
                                let focus = active_or_first_actor(s);
                                s.stage_apply_ops(
                                    &[StageOp::ApplyCameraPreset {
                                        camera_id: cam_id,
                                        preset_id: pid.into(),
                                        focus_actor: focus,
                                    }],
                                    false,
                                );
                                tx.instant();
                            },
                        ));
                    }
                    stack = stack.child(r);
                }
            }
        }
    }

    stack
}

fn active_or_first_actor(s: &Studio) -> Option<String> {
    let sc = s.stage3d.scene.as_ref()?;
    s.stage3d
        .ui
        .selected_entity
        .clone()
        .filter(|id| sc.actors.iter().any(|a| a.id == *id))
        .or_else(|| sc.actors.first().map(|a| a.id.clone()))
}
