//! 1:1 Jimeng-aligned collapsible Right panel split vertically into:
//! - Top (`~38%`): `对象` Scene Outliner with live `🔍 搜索对象` & collapsible groups
//! - Bottom (`~62%`): Collapsible context-sensitive `属性` Inspector (`对象 | 姿势`,
//!   Camera XYZ + FOV + roll + aspect, Prop Measured-lock + material + opacity, or
//!   full 3-point Environment lighting when unselected)
use super::{
    right_env, right_outliner, right_pose,
    right_widgets::{
        chip_btn, clay_swatch, color_swatch_row, entity_title, scrub_field, section_hdr,
        section_with_kf, toggle_row, xyz_scrub_row,
    },
};
use crate::studio::{Studio, controls::glyph};
use paida_core::stage3d::{GeometrySource, StageAspect, StageOp, actor_clay_hex, describe_shot};
use paida_feature_stage3d::{ActorInspectorTab, StageMode};
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font, radius},
};
use rune::{Cursor, El, ScrollSpec, TextStyle, Tx, col, el, row, text_input};

pub fn draw(s: &Studio, w: f32, h: f32) -> El {
    let collapsed_prop = s.stage3d.ui.inspector_collapsed;
    let top_h = if collapsed_prop {
        (h - 36.0).max(160.0)
    } else {
        (h * 0.37).clamp(160.0, 270.0)
    };
    let bot_h = (h - top_h).max(36.0);
    let inner_w = (w - 20.0).max(140.0);

    // 1. Top pane: `对象` Scene Outliner + live `🔍 搜索对象`
    let outliner_header = row()
        .absolute(0.0, 0.0)
        .size(w, 36.0)
        .px(12.0)
        .items_center()
        .child(glyph("list", 13.0, tone::SECONDARY))
        .child(el().size(6.0, 1.0))
        .child(caption("对象", font::CAPTION, font::MEDIUM, tone::INK))
        .child(el().grow(1.0))
        .child(
            el().key("stage3d-right-collapse")
                .button_role()
                .label("收起对象与属性面板")
                .size(24.0, 24.0)
                .center()
                .radius(radius::SMALL)
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(glyph("side", 13.0, tone::MUTED))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.right_collapsed = true;
                    s.stage3d.bump();
                    tx.instant();
                }),
        );

    let search_focused = s.stage3d.outliner_search.focused;
    let outliner_search = row()
        .absolute(10.0, 38.0)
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
                &s.stage3d.outliner_search,
                TextStyle::new(font::MICRO, font::NORMAL),
            )
            .key("stage3d-outliner-search")
            .label("搜索对象")
            .color(c(tone::INK))
            .placeholder("搜索对象", c(tone::PLACEHOLDER))
            .caret(c(tone::BLUE), c(tone::SELECTION))
            .on_edit(|s: &mut Studio| &mut s.stage3d.outliner_search)
            .size((inner_w - 32.0).max(60.0), 16.0),
        );

    let outliner_scroll = el()
        .key("stage3d-outliner-scroll")
        .absolute(10.0, 70.0)
        .size(inner_w, (top_h - 76.0).max(70.0))
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.0)
        .child(right_outliner::build(s, inner_w - 4.0));

    // 2. Bottom pane: Collapsible `属性` Inspector
    let has_sel = s.stage3d.ui.selected_entity.is_some();
    let prop_header = row()
        .absolute(0.0, top_h)
        .size(w, 34.0)
        .px(12.0)
        .gap(6.0)
        .items_center()
        .child(el().absolute(0.0, 0.0).size(w, 1.0).fill(c(tone::EDGE)))
        .child(glyph("sliders", 12.5, tone::SECONDARY))
        .child(caption("属性", font::CAPTION, font::MEDIUM, tone::INK))
        .child(el().grow(1.0))
        .child(if has_sel {
            el().key("stage3d-inspect-env")
                .button_role()
                .label("查看环境属性")
                .h(20.0)
                .px(5.0)
                .center()
                .radius(4.0)
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(caption("环境", 10.0, font::NORMAL, tone::MUTED))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.select_entity(None);
                    s.stage3d.bump();
                    tx.instant();
                })
        } else {
            el().size(1.0, 1.0)
        })
        .child(
            el().key("stage3d-prop-collapse")
                .button_role()
                .label(if collapsed_prop {
                    "展开属性"
                } else {
                    "折叠属性"
                })
                .size(20.0, 20.0)
                .center()
                .radius(4.0)
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(glyph(
                    if collapsed_prop { "up" } else { "drop" },
                    9.0,
                    tone::MUTED,
                ))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.inspector_collapsed = !s.stage3d.ui.inspector_collapsed;
                    tx.instant();
                }),
        );

    let mut panel = el()
        .key("stage3d-right-panel")
        .size(w, h)
        .fill(c(tone::PANEL_SIDE))
        .child(el().absolute(0.0, 0.0).size(1.0, h).fill(c(tone::EDGE)))
        .child(outliner_header)
        .child(outliner_search)
        .child(outliner_scroll)
        .child(prop_header);

    if !collapsed_prop {
        panel = panel.child(
            el().key("stage3d-right-scroll")
                .absolute(10.0, top_h + 38.0)
                .size(inner_w, (bot_h - 44.0).max(80.0))
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .clip_rounded(0.0)
                .child(build_inspector(s, inner_w - 4.0)),
        );
    }

    panel
}

fn build_inspector(s: &Studio, w: f32) -> El {
    let mut stack = col().w(w).gap(8.0);
    let Some(scene) = s.stage3d.scene.as_ref() else {
        return stack;
    };
    let sel = s.stage3d.ui.selected_entity.as_deref();
    let is_dynamic = s.stage3d.ui.mode == StageMode::Dynamic;

    if let Some(cam) = sel.and_then(|id| scene.cameras.iter().find(|c| c.id == id)) {
        let cid = cam.id.clone();
        let cid_t = cam.id.clone();
        let pos = cam.position;
        let tgt = cam.target;
        stack = stack
            .child(entity_title("camera", &cam.name))
            .child(section_with_kf("机位位置", "stage3d-kf-cam", is_dynamic))
            .child(xyz_scrub_row(
                "cam-pos",
                pos,
                "m",
                0.2,
                -50.0,
                50.0,
                w,
                move |s, axis, next| {
                    let mut p = pos;
                    p[axis] = next;
                    s.stage_apply_ops(
                        &[StageOp::UpdateCamera {
                            id: cid.clone(),
                            name: None,
                            position: Some(p),
                            target: None,
                            look_at_actor: None,
                            fov_deg: None,
                            roll_deg: None,
                            aspect: None,
                            visible: None,
                            locked: None,
                        }],
                        false,
                    );
                },
            ))
            .child(section_with_kf(
                "注视点",
                "stage3d-kf-cam-target",
                is_dynamic,
            ))
            .child(xyz_scrub_row(
                "cam-tgt",
                tgt,
                "m",
                0.2,
                -50.0,
                50.0,
                w,
                move |s, axis, next| {
                    let mut t = tgt;
                    t[axis] = next;
                    s.stage_apply_ops(
                        &[StageOp::UpdateCamera {
                            id: cid_t.clone(),
                            name: None,
                            position: None,
                            target: Some(t),
                            look_at_actor: None,
                            fov_deg: None,
                            roll_deg: None,
                            aspect: None,
                            visible: None,
                            locked: None,
                        }],
                        false,
                    );
                },
            ))
            .child(section_hdr("镜头"))
            .child({
                let cid2 = cam.id.clone();
                scrub_field(
                    "stage3d-cam-fov".into(),
                    "视野",
                    cam.fov_deg,
                    "°",
                    3.0,
                    16.0,
                    110.0,
                    0,
                    w,
                    move |s, next| {
                        s.stage_apply_ops(
                            &[StageOp::UpdateCamera {
                                id: cid2.clone(),
                                name: None,
                                position: None,
                                target: None,
                                look_at_actor: None,
                                fov_deg: Some(next),
                                roll_deg: None,
                                aspect: None,
                                visible: None,
                                locked: None,
                            }],
                            false,
                        );
                    },
                )
            })
            .child({
                let cid_r = cam.id.clone();
                scrub_field(
                    "stage3d-cam-roll".into(),
                    "画面倾斜",
                    cam.roll_deg,
                    "°",
                    3.0,
                    -45.0,
                    45.0,
                    0,
                    w,
                    move |s, next| {
                        s.stage_apply_ops(
                            &[StageOp::UpdateCamera {
                                id: cid_r.clone(),
                                name: None,
                                position: None,
                                target: None,
                                look_at_actor: None,
                                fov_deg: None,
                                roll_deg: Some(next),
                                aspect: None,
                                visible: None,
                                locked: None,
                            }],
                            false,
                        );
                    },
                )
            })
            .child(caption("画幅比例", 10.5, font::NORMAL, tone::MUTED))
            .child({
                // 1:1 Jimeng full-width aspect dropdown (`jm_deep_19_tab_cam_and_inspector.png`)
                let mut col_asp = col().w(w).gap(3.0).child(
                    row()
                        .key("stage3d-aspect-dropdown")
                        .button_role()
                        .label(format!("画幅比例 {}", cam.aspect.label()))
                        .w(w)
                        .h(26.0)
                        .px(8.0)
                        .items_center()
                        .radius(5.0)
                        .fill(c(tone::CARD))
                        .hover(c(tone::HOVER))
                        .cursor(Cursor::Pointer)
                        .child(caption(
                            cam.aspect.label(),
                            font::MICRO,
                            font::NORMAL,
                            tone::INK,
                        ))
                        .child(el().grow(1.0))
                        .child(glyph(
                            if s.stage3d.ui.aspect_menu_open {
                                "up"
                            } else {
                                "drop"
                            },
                            9.0,
                            tone::MUTED,
                        ))
                        .on_press(|s: &mut Studio, tx: &mut Tx| {
                            s.stage3d.ui.aspect_menu_open = !s.stage3d.ui.aspect_menu_open;
                            tx.instant();
                        }),
                );
                if s.stage3d.ui.aspect_menu_open {
                    let mut pop = col()
                        .w(w)
                        .px(4.0)
                        .py(4.0)
                        .gap(2.0)
                        .radius(5.0)
                        .fill(c(tone::PANEL))
                        .border(1.0, c(tone::EDGE_STRONG));
                    for (i, asp) in [
                        StageAspect::Wide,
                        StageAspect::Vertical,
                        StageAspect::Square,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let cid3 = cam.id.clone();
                        let on = cam.aspect == asp;
                        pop = pop.child(
                            row()
                                .key(format!("stage3d-aspect-{i}"))
                                .button_role()
                                .label(asp.label())
                                .w(w - 8.0)
                                .h(22.0)
                                .px(6.0)
                                .items_center()
                                .radius(4.0)
                                .fill(c(if on { tone::CARD } else { tone::PANEL }))
                                .hover(c(tone::HOVER))
                                .cursor(Cursor::Pointer)
                                .child(caption(asp.label(), font::MICRO, font::NORMAL, tone::INK))
                                .child(el().grow(1.0))
                                .child(caption(
                                    if on { "✓" } else { "" },
                                    10.0,
                                    font::MEDIUM,
                                    tone::INK,
                                ))
                                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                                    s.stage_apply_ops(
                                        &[StageOp::UpdateCamera {
                                            id: cid3.clone(),
                                            name: None,
                                            position: None,
                                            target: None,
                                            look_at_actor: None,
                                            fov_deg: None,
                                            roll_deg: None,
                                            aspect: Some(asp),
                                            visible: None,
                                            locked: None,
                                        }],
                                        false,
                                    );
                                    s.stage3d.ui.aspect_menu_open = false;
                                    tx.instant();
                                }),
                        );
                    }
                    col_asp = col_asp.child(pop);
                }
                col_asp
            });

        if let Some(eval) = s.stage3d.eval_frame() {
            let shot = describe_shot(scene, &eval, Some(&cam.id), None);
            stack = stack
                .child(caption(
                    format!("镜头构图（{} · {}mm）", shot.shot_scale, shot.focal_mm),
                    10.0,
                    font::NORMAL,
                    tone::MUTED,
                ))
                .child(
                    el().w(w)
                        .px(8.0)
                        .py(6.0)
                        .radius(5.0)
                        .fill(c(tone::CARD))
                        .child(
                            caption(shot.prompt, 10.0, font::NORMAL, tone::SECONDARY)
                                .w((w - 16.0).max(80.0))
                                .wrap(),
                        ),
                );
        }
    } else if let Some(actor) = sel.and_then(|id| scene.actors.iter().find(|a| a.id == id)) {
        if !is_dynamic {
            let bw = ((w - 4.0) * 0.5).floor();
            let obj_on = s.stage3d.ui.actor_tab == ActorInspectorTab::Object;
            stack = stack.child(
                row()
                    .w(w)
                    .h(28.0)
                    .px(2.0)
                    .gap(2.0)
                    .items_center()
                    .radius(6.0)
                    .fill(c(tone::PANEL_QUIET))
                    .child(chip_btn(
                        "stage3d-actor-tab-obj".into(),
                        "对象",
                        obj_on,
                        bw - 2.0,
                        |s, tx| {
                            s.stage3d.ui.actor_tab = ActorInspectorTab::Object;
                            s.stage3d.bump();
                            tx.instant();
                        },
                    ))
                    .child(chip_btn(
                        "stage3d-actor-tab-pose".into(),
                        "姿势",
                        !obj_on,
                        bw - 2.0,
                        |s, tx| {
                            s.stage3d.ui.actor_tab = ActorInspectorTab::Pose;
                            s.stage3d.bump();
                            tx.instant();
                        },
                    )),
            );
        }

        if s.stage3d.ui.is_pose_mode() {
            stack = stack.child(right_pose::build(s, actor, w));
        } else {
            let aid = actor.id.clone();
            let aid_r = actor.id.clone();
            let aid_s = actor.id.clone();
            let aid_ao = actor.id.clone();
            let aid_op = actor.id.clone();
            let aid_col_reset = actor.id.clone();
            let pos = actor.transform.position;
            let rot = actor.transform.rotation_deg;
            let scl = actor.transform.scale;
            let cur_auto = actor.auto_orient_path;

            stack = stack
                .child(section_with_kf("位置", "stage3d-kf-actor", is_dynamic))
                .child(xyz_scrub_row(
                    "actor-pos",
                    pos,
                    "m",
                    0.2,
                    -50.0,
                    50.0,
                    w,
                    move |s, axis, next| {
                        let mut p = pos;
                        p[axis] = next;
                        s.stage_apply_ops(
                            &[StageOp::UpdateActor {
                                id: aid.clone(),
                                name: None,
                                position: Some(p),
                                rotation_deg: None,
                                scale: None,
                                color_index: None,
                                character_node: None,
                                outfit_label: None,
                                model_asset: None,
                                visible: None,
                                locked: None,
                            }],
                            false,
                        );
                    },
                ))
                .child(section_with_kf("旋转", "stage3d-kf-actor-rot", is_dynamic))
                .child(xyz_scrub_row(
                    "actor-rot",
                    rot,
                    "",
                    10.0,
                    -360.0,
                    360.0,
                    w,
                    move |s, axis, next| {
                        let mut r = rot;
                        r[axis] = next.rem_euclid(360.0);
                        s.stage_apply_ops(
                            &[StageOp::UpdateActor {
                                id: aid_r.clone(),
                                name: None,
                                position: None,
                                rotation_deg: Some(r),
                                scale: None,
                                color_index: None,
                                character_node: None,
                                outfit_label: None,
                                model_asset: None,
                                visible: None,
                                locked: None,
                            }],
                            false,
                        );
                    },
                ));

            // Jimeng Dynamic-mode `沿路径自动转向` toggle right under Rotation
            if is_dynamic {
                stack = stack.child(toggle_row(
                    "沿路径自动转向",
                    "stage3d-actor-auto-orient",
                    cur_auto,
                    w,
                    move |s, tx| {
                        s.stage_apply_ops(
                            &[StageOp::SetEntityAppearance {
                                id: aid_ao.clone(),
                                opacity: None,
                                auto_orient_path: Some(!cur_auto),
                            }],
                            false,
                        );
                        tx.instant();
                    },
                ));
            }

            stack = stack
                .child(section_with_kf("缩放", "stage3d-kf-actor-scl", is_dynamic))
                .child(xyz_scrub_row(
                    "actor-scl",
                    scl,
                    "",
                    0.1,
                    0.3,
                    3.0,
                    w,
                    move |s, axis, next| {
                        let mut sc = scl;
                        sc[axis] = next;
                        s.stage_apply_ops(
                            &[StageOp::UpdateActor {
                                id: aid_s.clone(),
                                name: None,
                                position: None,
                                rotation_deg: None,
                                scale: Some(sc),
                                color_index: None,
                                character_node: None,
                                outfit_label: None,
                                model_asset: None,
                                visible: None,
                                locked: None,
                            }],
                            false,
                        );
                    },
                ))
                .child(color_swatch_row(
                    "stage3d-actor-color-btn",
                    "颜色",
                    clay_swatch(actor.color_index),
                    actor_clay_hex(actor.color_index),
                    w,
                    |s, tx| {
                        let next = if s.stage3d.ui.color_picker_open.as_deref() == Some("actor") {
                            None
                        } else {
                            Some("actor".to_owned())
                        };
                        s.stage3d.ui.color_picker_open = next;
                        tx.instant();
                    },
                    Some((
                        "stage3d-actor-color-reset",
                        Box::new(move |s, tx| {
                            s.stage_apply_ops(
                                &[StageOp::UpdateActor {
                                    id: aid_col_reset.clone(),
                                    name: None,
                                    position: None,
                                    rotation_deg: None,
                                    scale: None,
                                    color_index: Some(0),
                                    character_node: None,
                                    outfit_label: None,
                                    model_asset: None,
                                    visible: None,
                                    locked: None,
                                }],
                                false,
                            );
                            tx.instant();
                        }),
                    )),
                ));

            if s.stage3d.ui.color_picker_open.as_deref() == Some("actor") {
                let mut pal = row().w(w).gap(5.0).py(2.0);
                for ci in 0..6u8 {
                    let aid_c = actor.id.clone();
                    let active = actor.color_index % 6 == ci;
                    pal = pal.child(
                        el().key(format!("stage3d-actor-col-{ci}"))
                            .button_role()
                            .label(actor_clay_hex(ci))
                            .size(22.0, 22.0)
                            .radius(5.0)
                            .fill(c(clay_swatch(ci)))
                            .border(
                                if active { 2.0 } else { 1.0 },
                                c(if active { tone::INK } else { tone::EDGE }),
                            )
                            .cursor(Cursor::Pointer)
                            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                                s.stage_apply_ops(
                                    &[StageOp::UpdateActor {
                                        id: aid_c.clone(),
                                        name: None,
                                        position: None,
                                        rotation_deg: None,
                                        scale: None,
                                        color_index: Some(ci),
                                        character_node: None,
                                        outfit_label: None,
                                        model_asset: None,
                                        visible: None,
                                        locked: None,
                                    }],
                                    false,
                                );
                                s.stage3d.ui.color_picker_open = None;
                                tx.instant();
                            }),
                    );
                }
                stack = stack.child(pal);
            }

            stack = stack.child(scrub_field(
                "stage3d-actor-opacity".into(),
                "不透明度",
                actor.opacity * 100.0,
                "%",
                5.0,
                10.0,
                100.0,
                0,
                w,
                move |s, next| {
                    s.stage_apply_ops(
                        &[StageOp::SetEntityAppearance {
                            id: aid_op.clone(),
                            opacity: Some(next / 100.0),
                            auto_orient_path: None,
                        }],
                        false,
                    );
                },
            ));
        }
    } else if let Some(prop) = sel.and_then(|id| scene.props.iter().find(|p| p.id == id)) {
        let measured = prop.source == GeometrySource::Measured;
        let pid = prop.id.clone();
        let pid_op = prop.id.clone();
        let pos = prop.transform.position;
        let mat = prop.material_label.as_deref().unwrap_or("白模");
        stack = stack
            .child(entity_title("cube", &prop.name))
            .child(caption(
                format!(
                    "实尺 {:.2} × {:.2} × {:.2} m",
                    prop.dimensions[0], prop.dimensions[1], prop.dimensions[2]
                ),
                font::MICRO,
                font::NORMAL,
                tone::MUTED,
            ))
            .child(toggle_row(
                "实测几何锁定",
                "stage3d-prop-measured",
                measured,
                w,
                move |s, tx| {
                    let next_src = if measured {
                        GeometrySource::Manual
                    } else {
                        GeometrySource::Measured
                    };
                    s.stage_apply_ops(
                        &[StageOp::UpdateProp {
                            id: pid.clone(),
                            name: None,
                            position: None,
                            rotation_deg: None,
                            scale: None,
                            dimensions: None,
                            source: Some(next_src),
                            material_node: None,
                            material_label: None,
                            color_index: None,
                            visible: None,
                            locked: None,
                        }],
                        true,
                    );
                    tx.instant();
                },
            ))
            .child(caption(
                "材质替换（不改实测几何）",
                10.0,
                font::NORMAL,
                tone::MUTED,
            ));

        let cell_w = ((w - 4.0) * 0.5).floor();
        for pair in ["白模", "原木", "深灰岩板", "金属"].chunks(2) {
            let mut r = row().gap(4.0);
            for (offset, label) in pair.iter().enumerate() {
                let pid2 = prop.id.clone();
                let color_i = if *label == "深灰岩板" {
                    2
                } else if *label == "金属" {
                    3
                } else {
                    offset as u8
                };
                r = r.child(chip_btn(
                    format!("stage3d-mat-{label}"),
                    label,
                    mat == *label,
                    cell_w,
                    move |s, tx| {
                        s.stage_apply_ops(
                            &[StageOp::UpdateProp {
                                id: pid2.clone(),
                                name: None,
                                position: None,
                                rotation_deg: None,
                                scale: None,
                                dimensions: None,
                                source: None,
                                material_node: None,
                                material_label: Some((*label).into()),
                                color_index: Some(color_i),
                                visible: None,
                                locked: None,
                            }],
                            false,
                        );
                        tx.instant();
                    },
                ));
            }
            stack = stack.child(r);
        }
        if !measured {
            let pid3 = prop.id.clone();
            stack = stack
                .child(section_with_kf("位置", "stage3d-kf-prop", is_dynamic))
                .child(xyz_scrub_row(
                    "prop-pos",
                    pos,
                    "m",
                    0.2,
                    -50.0,
                    50.0,
                    w,
                    move |s, axis, next| {
                        let mut p = pos;
                        p[axis] = next;
                        s.stage_apply_ops(
                            &[StageOp::UpdateProp {
                                id: pid3.clone(),
                                name: None,
                                position: Some(p),
                                rotation_deg: None,
                                scale: None,
                                dimensions: None,
                                source: None,
                                material_node: None,
                                material_label: None,
                                color_index: None,
                                visible: None,
                                locked: None,
                            }],
                            false,
                        );
                    },
                ));
        }
        stack = stack.child(scrub_field(
            "stage3d-prop-opacity".into(),
            "不透明度",
            prop.opacity * 100.0,
            "%",
            5.0,
            10.0,
            100.0,
            0,
            w,
            move |s, next| {
                s.stage_apply_ops(
                    &[StageOp::SetEntityAppearance {
                        id: pid_op.clone(),
                        opacity: Some(next / 100.0),
                        auto_orient_path: None,
                    }],
                    false,
                );
            },
        ));
    } else {
        stack = stack.child(right_env::build(s, scene, w));
    }

    stack
}
