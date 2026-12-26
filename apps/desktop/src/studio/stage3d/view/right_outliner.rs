//! 1:1 Jimeng-aligned `对象` Scene Outliner (top pane of the right column):
//! - Live `🔍 搜索对象` filtering across cameras, actors, props & trajectories
//! - Collapsible group headers (`v 机位`, `v 角色`, `v 物体`, `v 轨迹`)
//! - Full per-row actions matching Jimeng AX tree: camera `>` expand -> `注视点`,
//!   focus, lock, live-preview toggle; actor & prop focus, visibility, lock & delete
use crate::studio::{Studio, controls::glyph};
use paida_core::stage3d::{GeometrySource, StageOp};
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font, radius},
};
use rune::{Cursor, El, Tx, col, el, row};

#[derive(Clone, Copy, PartialEq, Eq)]
enum RowKind {
    Actor,
    Prop,
    Trajectory,
}

pub(super) fn build(s: &Studio, w: f32) -> El {
    let mut stack = col().w(w).gap(3.0);
    let Some(scene) = s.stage3d.scene.as_ref() else {
        return stack;
    };
    let sel = s.stage3d.ui.selected_entity.as_deref();
    let active_cam = s
        .stage3d
        .ui
        .active_camera_id
        .as_deref()
        .or_else(|| scene.cameras.first().map(|c| c.id.as_str()));
    let q = s.stage3d.outliner_search.text.trim().to_lowercase();
    let keep = |name: &str| q.is_empty() || name.to_lowercase().contains(&q);

    let cams: Vec<_> = scene.cameras.iter().filter(|c| keep(&c.name)).collect();
    if !cams.is_empty() {
        let open = s.stage3d.ui.outliner_groups_open[0];
        stack = stack.child(group_hdr(0, "camera", "机位", cams.len(), open, w));
        if open {
            for cam in cams {
                let expanded = s.stage3d.ui.expanded_cameras.iter().any(|id| id == &cam.id);
                stack = stack.child(camera_outliner_row(
                    &cam.id,
                    &cam.name,
                    sel == Some(cam.id.as_str()),
                    active_cam == Some(cam.id.as_str()),
                    cam.visible,
                    cam.locked,
                    expanded,
                    w,
                ));
                if expanded {
                    let cid = cam.id.clone();
                    let target = cam.target;
                    stack = stack.child(
                        row()
                            .key(format!("stage3d-out-target-{}", cam.id))
                            .button_role()
                            .label(format!("{} 注视点", cam.name))
                            .w(w)
                            .h(24.0)
                            .px(24.0)
                            .gap(6.0)
                            .items_center()
                            .radius(radius::SMALL)
                            .hover(c(tone::HOVER_SOFT))
                            .cursor(Cursor::Pointer)
                            .child(glyph("aim", 11.0, tone::DANGER))
                            .child(caption(
                                "注视点",
                                font::MICRO,
                                font::NORMAL,
                                tone::SECONDARY,
                            ))
                            .child(el().grow(1.0))
                            .child(glyph("focus", 10.5, tone::MUTED))
                            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                                s.stage3d.ui.select_entity(Some(cid.clone()));
                                if let Some(sc) = s.stage3d.scene.as_mut() {
                                    sc.director_view.target = target;
                                    s.stage3d.dirty_gesture = true;
                                    s.stage3d.bump_view();
                                }
                                tx.instant();
                            }),
                    );
                }
            }
        }
    }

    let actors: Vec<_> = scene.actors.iter().filter(|a| keep(&a.name)).collect();
    if !actors.is_empty() {
        let open = s.stage3d.ui.outliner_groups_open[1];
        stack = stack.child(group_hdr(1, "person", "角色", actors.len(), open, w));
        if open {
            for a in actors {
                stack = stack.child(entity_row(
                    &a.id,
                    &a.name,
                    "person",
                    RowKind::Actor,
                    sel == Some(a.id.as_str()),
                    a.visible,
                    a.locked,
                    false,
                    w,
                ));
            }
        }
    }

    let props: Vec<_> = scene.props.iter().filter(|p| keep(&p.name)).collect();
    if !props.is_empty() {
        let open = s.stage3d.ui.outliner_groups_open[2];
        stack = stack.child(group_hdr(2, "cube", "物体", props.len(), open, w));
        if open {
            for p in props {
                stack = stack.child(entity_row(
                    &p.id,
                    &p.name,
                    "cube",
                    RowKind::Prop,
                    sel == Some(p.id.as_str()),
                    p.visible,
                    p.locked,
                    p.source == GeometrySource::Measured,
                    w,
                ));
            }
        }
    }

    let trajs: Vec<_> = scene
        .trajectories
        .iter()
        .filter(|t| keep(&t.name))
        .collect();
    if !trajs.is_empty() {
        let open = s.stage3d.ui.outliner_groups_open[3];
        stack = stack.child(group_hdr(3, "compass", "轨迹", trajs.len(), open, w));
        if open {
            for t in trajs {
                stack = stack.child(entity_row(
                    &t.id,
                    &t.name,
                    "compass",
                    RowKind::Trajectory,
                    sel == Some(t.id.as_str()),
                    true,
                    false,
                    false,
                    w,
                ));
            }
        }
    }
    stack
}

fn group_hdr(idx: usize, icon_name: &str, title: &str, count: usize, open: bool, w: f32) -> El {
    row()
        .key(format!("stage3d-out-grp-{idx}"))
        .button_role()
        .label(format!("{title} ({count})"))
        .w(w)
        .h(22.0)
        .px(2.0)
        .gap(5.0)
        .items_center()
        .radius(4.0)
        .hover(c(tone::HOVER_SOFT))
        .cursor(Cursor::Pointer)
        .child(glyph(if open { "drop" } else { "right" }, 8.5, tone::MUTED))
        .child(glyph(icon_name, 11.5, tone::MUTED))
        .child(caption(title, font::MICRO, font::MEDIUM, tone::SECONDARY))
        .child(el().grow(1.0))
        .child(caption(format!("{count}"), 10.0, font::NORMAL, tone::MUTED))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            s.stage3d.ui.outliner_groups_open[idx] = !s.stage3d.ui.outliner_groups_open[idx];
            tx.instant();
        })
}

#[allow(clippy::too_many_arguments)]
fn camera_outliner_row(
    id: &str,
    name: &str,
    selected: bool,
    is_active_cam: bool,
    visible: bool,
    locked: bool,
    expanded: bool,
    w: f32,
) -> El {
    let eid = id.to_owned();
    let eid_exp = id.to_owned();
    let eid_f = id.to_owned();
    let eid_l = id.to_owned();
    let eid_prev = id.to_owned();
    let mut r = row()
        .key(format!("stage3d-out-{id}"))
        .button_role()
        .label(name.to_owned())
        .w(w)
        .h(26.0)
        .px(4.0)
        .gap(3.0)
        .items_center()
        .radius(5.0)
        .fill(c(if selected {
            tone::CARD
        } else {
            tone::PANEL_SIDE
        }))
        .hover(c(tone::HOVER_SOFT))
        .cursor(Cursor::Pointer)
        .child(
            el().key(format!("stage3d-out-exp-{id}"))
                .button_role()
                .label(format!("展开 {name}"))
                .size(16.0, 16.0)
                .center()
                .radius(3.0)
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(glyph(
                    if expanded { "drop" } else { "right" },
                    8.5,
                    tone::MUTED,
                ))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.toggle_camera_expanded(&eid_exp);
                    tx.instant();
                }),
        )
        .child(glyph(
            "camera",
            11.5,
            if selected || is_active_cam {
                tone::INK
            } else {
                tone::MUTED
            },
        ))
        .child(caption(
            name,
            font::MICRO,
            if selected { font::MEDIUM } else { font::NORMAL },
            if visible { tone::INK } else { tone::DISABLED },
        ))
        .child(el().grow(1.0))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            s.stage3d.ui.select_entity(Some(eid.clone()));
            s.stage3d.ui.active_camera_id = Some(eid.clone());
            s.stage3d.bump();
            tx.instant();
        });

    if selected {
        r = r.child(focus_btn(id, eid_f)).child(tiny_icon_btn(
            format!("stage3d-out-lock-{id}"),
            "lock",
            if locked {
                "解锁机位"
            } else {
                "锁定机位"
            },
            if locked { tone::INK } else { tone::MUTED },
            move |s, tx| {
                s.stage_apply_ops(
                    &[StageOp::UpdateCamera {
                        id: eid_l.clone(),
                        name: None,
                        position: None,
                        target: None,
                        look_at_actor: None,
                        fov_deg: None,
                        roll_deg: None,
                        aspect: None,
                        visible: None,
                        locked: Some(!locked),
                    }],
                    false,
                );
                tx.instant();
            },
        ));
    }
    r.child(tiny_icon_btn(
        format!("stage3d-out-prev-{id}"),
        "eye",
        format!("实时预览 {name}"),
        if is_active_cam {
            tone::BLUE
        } else {
            tone::MUTED
        },
        move |s, tx| {
            s.stage3d.ui.active_camera_id = Some(eid_prev.clone());
            s.stage3d.ui.pip_open = true;
            s.stage3d.bump();
            tx.instant();
        },
    ))
}

#[allow(clippy::too_many_arguments)]
fn entity_row(
    id: &str,
    name: &str,
    icon_name: &str,
    kind: RowKind,
    selected: bool,
    visible: bool,
    locked: bool,
    measured: bool,
    w: f32,
) -> El {
    let eid = id.to_owned();
    let eid_f = id.to_owned();
    let eid_v = id.to_owned();
    let eid_l = id.to_owned();
    let eid_d = id.to_owned();
    let badge = if measured { " · 实测" } else { "" };
    let mut r = row()
        .key(format!("stage3d-out-{id}"))
        .button_role()
        .label(format!("{name}{badge}"))
        .w(w)
        .h(26.0)
        .px(8.0)
        .gap(5.0)
        .items_center()
        .radius(5.0)
        .fill(c(if selected {
            tone::CARD
        } else {
            tone::PANEL_SIDE
        }))
        .hover(c(tone::HOVER_SOFT))
        .cursor(Cursor::Pointer)
        .child(glyph(
            icon_name,
            11.5,
            if selected { tone::INK } else { tone::MUTED },
        ))
        .child(caption(
            format!("{name}{badge}"),
            font::MICRO,
            if selected { font::MEDIUM } else { font::NORMAL },
            if visible { tone::INK } else { tone::DISABLED },
        ))
        .child(el().grow(1.0))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            s.stage3d.ui.select_entity(Some(eid.clone()));
            s.stage3d.bump();
            tx.instant();
        });

    if selected && kind != RowKind::Trajectory {
        r = r.child(focus_btn(id, eid_f));
    }
    if selected && !measured {
        r = r.child(tiny_icon_btn(
            format!("stage3d-out-del-{id}"),
            "trash",
            format!("删除 {name}"),
            tone::MUTED,
            move |s, tx| {
                let op = match kind {
                    RowKind::Actor => StageOp::RemoveActor { id: eid_d.clone() },
                    RowKind::Prop => StageOp::RemoveProp { id: eid_d.clone() },
                    RowKind::Trajectory => StageOp::RemoveTrajectory { id: eid_d.clone() },
                };
                if s.stage3d.ui.selected_entity.as_deref() == Some(eid_d.as_str()) {
                    s.stage3d.ui.select_entity(None);
                }
                s.stage_apply_ops(&[op], false);
                tx.instant();
            },
        ));
    }
    if matches!(kind, RowKind::Actor | RowKind::Prop) {
        r = r.child(tiny_icon_btn(
            format!("stage3d-out-vis-{id}"),
            "eye",
            if visible {
                "隐藏对象"
            } else {
                "显示对象"
            },
            if visible { tone::MUTED } else { tone::DISABLED },
            move |s, tx| {
                let op = if kind == RowKind::Actor {
                    StageOp::UpdateActor {
                        id: eid_v.clone(),
                        name: None,
                        position: None,
                        rotation_deg: None,
                        scale: None,
                        color_index: None,
                        character_node: None,
                        outfit_label: None,
                        model_asset: None,
                        visible: Some(!visible),
                        locked: None,
                    }
                } else {
                    StageOp::UpdateProp {
                        id: eid_v.clone(),
                        name: None,
                        position: None,
                        rotation_deg: None,
                        scale: None,
                        dimensions: None,
                        source: None,
                        material_node: None,
                        material_label: None,
                        color_index: None,
                        visible: Some(!visible),
                        locked: None,
                    }
                };
                s.stage_apply_ops(&[op], false);
                tx.instant();
            },
        ));
    }
    if locked || measured {
        r = r.child(tiny_icon_btn(
            format!("stage3d-out-lock-{id}"),
            "lock",
            if measured {
                "实测几何已锁定"
            } else {
                "解锁对象"
            },
            tone::MUTED,
            move |s, tx| {
                if measured {
                    return;
                }
                let op = if kind == RowKind::Actor {
                    StageOp::UpdateActor {
                        id: eid_l.clone(),
                        name: None,
                        position: None,
                        rotation_deg: None,
                        scale: None,
                        color_index: None,
                        character_node: None,
                        outfit_label: None,
                        model_asset: None,
                        visible: None,
                        locked: Some(!locked),
                    }
                } else {
                    StageOp::UpdateProp {
                        id: eid_l.clone(),
                        name: None,
                        position: None,
                        rotation_deg: None,
                        scale: None,
                        dimensions: None,
                        source: None,
                        material_node: None,
                        material_label: None,
                        color_index: None,
                        visible: None,
                        locked: Some(!locked),
                    }
                };
                s.stage_apply_ops(&[op], false);
                tx.instant();
            },
        ));
    }
    r
}

fn focus_btn(id: &str, eid: String) -> El {
    tiny_icon_btn(
        format!("stage3d-out-focus-{id}"),
        "focus",
        "聚焦对象",
        tone::MUTED,
        move |s, tx| {
            if let Some(sc) = s.stage3d.scene.as_mut()
                && let Some(pt) = crate::studio::stage3d::pick::entity_focus_point(
                    sc,
                    s.stage3d.ui.current_frame,
                    &eid,
                )
            {
                sc.director_view.target = pt.to_array();
                s.stage3d.dirty_gesture = true;
                s.stage3d.bump_view();
            }
            tx.instant();
        },
    )
}

fn tiny_icon_btn(
    key: String,
    icon_name: &str,
    label: impl Into<String>,
    tint: tone::Swatch,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .button_role()
        .label(label.into())
        .size(18.0, 18.0)
        .center()
        .radius(4.0)
        .hover(c(tone::HOVER))
        .cursor(Cursor::Pointer)
        .child(glyph(icon_name, 10.5, tint))
        .on_press(act)
}
