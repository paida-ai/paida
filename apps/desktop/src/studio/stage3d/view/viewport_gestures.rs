//! Interactive 3D viewport pointer, wheel, magnify, interactive ground placement,
//! axis-constrained 3D gizmo drag, IK bone drag, and trajectory gestures.
use crate::studio::{
    Studio,
    stage3d::{DragState, gpu::viewport_camera_for, pick},
};
use paida_core::stage3d::{GeometrySource, StageOp, StageScene, Vec3, evaluate_frame};
use paida_feature_stage3d::{GizmoTool, StageMode};
use rune::{Drag, MagnifyEvent, Phase, PointerButton, Tx, WheelEvent};

pub(super) fn commit_drawn_trajectory(s: &mut Studio) {
    let pts = std::mem::take(&mut s.stage3d.ui.drawing_trajectory);
    if pts.len() < 2 {
        return;
    }
    let end = s
        .stage3d
        .scene
        .as_ref()
        .map_or(90, |sc| sc.timeline.end_frame.min(120));
    if s.stage3d.ui.trajectory_for_target {
        // Jimeng `绘制注视点路径`: write CameraTarget keyframes along the drawn spline points
        let cam_id = s.stage3d.ui.active_camera_id.clone().or_else(|| {
            s.stage3d
                .scene
                .as_ref()
                .and_then(|sc| sc.cameras.first().map(|c| c.id.clone()))
        });
        if let Some(cid) = cam_id {
            let n = pts.len().saturating_sub(1).max(1);
            let ops: Vec<StageOp> = pts
                .iter()
                .enumerate()
                .map(|(i, p)| StageOp::SetKeyframe {
                    entity_id: cid.clone(),
                    channel: paida_core::stage3d::AnimChannel::CameraTarget,
                    frame: ((end as f32) * (i as f32 / n as f32)).round() as u32,
                    value: [p[0], 1.15, p[2]],
                    interp: paida_core::stage3d::Interpolation::Bezier,
                })
                .collect();
            s.stage_apply_ops(&ops, false);
            s.stage3d.set_notice("已写入机位注视点路径关键帧");
        }
        s.stage3d.ui.trajectory_for_target = false;
    } else {
        let target = s.stage3d.ui.selected_entity.clone();
        let walk = s.stage3d.ui.trajectory_walks;
        s.stage_apply_ops(
            &[StageOp::AddTrajectory {
                id: None,
                name: if walk { "行走路径" } else { "移动路径" }.into(),
                points: pts,
                closed: false,
                target_entity: target,
                start_frame: Some(0),
                end_frame: Some(end),
                auto_orient: Some(true),
                walk_cycle: Some(walk),
            }],
            false,
        );
    }
    s.stage3d.ui.tool = GizmoTool::Move;
    s.stage3d.ui.set_mode(StageMode::Dynamic);
}

pub(super) fn handle_wheel(s: &mut Studio, ev: WheelEvent, tx: &mut Tx) -> bool {
    if ev.cancelled || !ev.dy.is_finite() {
        return true;
    }
    let Some(scene) = s.stage3d.scene.as_mut() else {
        return false;
    };
    if tx.mods().alt {
        // Jimeng `Alt + 滚轮` adjusts viewport FOV cleanly (`jm_deep_16_shortcuts.png`)
        scene.director_view.fov_deg =
            (scene.director_view.fov_deg - ev.dy * 0.08).clamp(18.0, 100.0);
    } else {
        let factor = (1.0 - ev.dy * 0.002).clamp(0.75, 1.35);
        scene.director_view.distance = (scene.director_view.distance * factor).clamp(0.8, 45.0);
    }
    s.stage3d.dirty_gesture = true;
    s.stage3d.bump_view();
    tx.instant();
    true
}

pub(super) fn handle_magnify(s: &mut Studio, ev: MagnifyEvent, tx: &mut Tx) -> bool {
    if ev.cancelled || !ev.delta.is_finite() {
        return true;
    }
    let Some(scene) = s.stage3d.scene.as_mut() else {
        return false;
    };
    let factor = (1.0 + ev.delta).clamp(0.5, 2.0);
    if factor > 0.05 {
        scene.director_view.distance = (scene.director_view.distance / factor).clamp(0.8, 45.0);
        s.stage3d.dirty_gesture = true;
        s.stage3d.bump_view();
        tx.instant();
    }
    true
}

pub(super) fn handle_drag(s: &mut Studio, d: &mut Drag, tx: &mut Tx) {
    let rw = d.w.max(1.0);
    let rh = d.h.max(1.0);
    let lx = d.x;
    let ly = d.y;
    let aspect = rw / rh;

    match d.phase {
        Phase::Down => {
            s.stage3d.ui.close_popups();
            let Some(scene) = s.stage3d.scene.as_ref() else {
                return;
            };
            let cam = viewport_camera_for(scene, &s.stage3d.ui, aspect);
            let ray = cam.ray_at(lx, ly, rw, rh);

            if matches!(
                tx.button(),
                PointerButton::Secondary | PointerButton::Middle
            ) || tx.mods().shift
            {
                s.stage3d.drag = Some(DragState::Pan {
                    start_target: scene.director_view.target,
                });
                return;
            }

            // 1. Jimeng interactive ground placement (`放置 <名称> · 点击地面放置对象`)
            if s.stage3d.ui.pending_placement.is_some() {
                if let Some(hit) = pick::ray_ground_hit(ray, scene.environment.ground_height) {
                    s.stage_place_at_ground(hit);
                    tx.instant();
                }
                return;
            }

            // 2. Trajectory point drawing
            if s.stage3d.ui.tool == GizmoTool::Trajectory {
                if let Some(hit) = pick::ray_ground_hit(ray, scene.environment.ground_height) {
                    s.stage3d.ui.drawing_trajectory.push(hit.to_array());
                    s.stage3d.bump();
                    tx.instant();
                }
                return;
            }

            // 3. Direct cyan joint IK drag in Pose tab OR PoseIk tool
            if (s.stage3d.ui.is_pose_mode() || s.stage3d.ui.tool == GizmoTool::PoseIk)
                && let Some(sel) = s.stage3d.ui.selected_entity.clone()
                && let Some(bone) = pick::pick_bone_handle(
                    scene,
                    s.stage3d.ui.current_frame,
                    &sel,
                    cam,
                    rw,
                    rh,
                    lx,
                    ly,
                    16.0,
                )
            {
                let eval = evaluate_frame(scene, s.stage3d.ui.current_frame);
                if let Some(anchor) = eval
                    .actors
                    .iter()
                    .find(|a| a.entity.id == sel)
                    .and_then(|a| a.skeleton.positions.get(&bone).copied())
                {
                    s.stage3d.ui.selected_bone = Some(bone.label().into());
                    s.stage3d.drag = Some(DragState::IkBone {
                        actor_id: sel,
                        bone,
                        anchor_world: anchor,
                    });
                    tx.instant();
                    return;
                }
            }

            // 4. Direct 3D X/Y/Z Gizmo shaft hit-test on currently selected entity
            if !s.stage3d.ui.is_pose_mode()
                && let Some(sel) = s.stage3d.ui.selected_entity.clone()
                && !is_entity_locked(scene, &sel)
                && let Some(start_pos) = entity_position(scene, &sel)
                && let Some(axis) =
                    pick::pick_gizmo_axis(Vec3::from_array(start_pos), cam, rw, rh, lx, ly)
            {
                match s.stage3d.ui.tool {
                    GizmoTool::Select | GizmoTool::Move => {
                        let grab = pick::ray_ground_hit(ray, start_pos[1])
                            .unwrap_or_else(|| Vec3::from_array(start_pos));
                        s.stage3d.drag = Some(DragState::MoveEntity {
                            id: sel,
                            start_pos,
                            grab_world: grab,
                            axis: Some(axis),
                        });
                        tx.instant();
                        return;
                    }
                    GizmoTool::Rotate => {
                        let start_rot_y = entity_rot_y(scene, &sel).unwrap_or(0.0);
                        s.stage3d.drag = Some(DragState::RotateEntity {
                            id: sel,
                            start_rot_y,
                        });
                        tx.instant();
                        return;
                    }
                    GizmoTool::Scale => {
                        let start_scale = entity_scale(scene, &sel).unwrap_or([1.0; 3]);
                        s.stage3d.drag = Some(DragState::ScaleEntity {
                            id: sel,
                            start_scale,
                        });
                        tx.instant();
                        return;
                    }
                    _ => {}
                }
            }

            // 5. Entity body pick
            if let Some(hit_id) = pick::pick_entity(scene, &s.stage3d.ui, ray) {
                let locked = is_entity_locked(scene, &hit_id);
                let next_drag = if !locked && !s.stage3d.ui.is_pose_mode() {
                    match s.stage3d.ui.tool {
                        GizmoTool::Move => entity_position(scene, &hit_id).and_then(|start_pos| {
                            pick::ray_ground_hit(ray, start_pos[1]).map(|grab_world| {
                                DragState::MoveEntity {
                                    id: hit_id.clone(),
                                    start_pos,
                                    grab_world,
                                    axis: None,
                                }
                            })
                        }),
                        GizmoTool::Rotate => Some(DragState::RotateEntity {
                            id: hit_id.clone(),
                            start_rot_y: entity_rot_y(scene, &hit_id).unwrap_or(0.0),
                        }),
                        GizmoTool::Scale => Some(DragState::ScaleEntity {
                            id: hit_id.clone(),
                            start_scale: entity_scale(scene, &hit_id).unwrap_or([1.0; 3]),
                        }),
                        _ => None,
                    }
                } else {
                    None
                };
                let start_yaw = scene.director_view.yaw_deg;
                let start_pitch = scene.director_view.pitch_deg;
                s.stage3d.ui.select_entity(Some(hit_id));
                s.stage3d.bump();
                s.stage3d.drag = Some(next_drag.unwrap_or(DragState::Orbit {
                    start_yaw,
                    start_pitch,
                }));
                tx.instant();
                return;
            }

            let start_yaw = scene.director_view.yaw_deg;
            let start_pitch = scene.director_view.pitch_deg;
            s.stage3d.drag = Some(DragState::Orbit {
                start_yaw,
                start_pitch,
            });
            tx.instant();
        }
        Phase::Move => {
            let Some(drag) = s.stage3d.drag.clone() else {
                return;
            };
            match drag {
                DragState::Orbit {
                    start_yaw,
                    start_pitch,
                } => {
                    if let Some(scene) = s.stage3d.scene.as_mut() {
                        scene.director_view.yaw_deg = start_yaw - d.dx * 0.35;
                        scene.director_view.pitch_deg =
                            (start_pitch + d.dy * 0.3).clamp(-80.0, 82.0);
                        s.stage3d.dirty_gesture = true;
                        s.stage3d.bump_view();
                    }
                }
                DragState::Pan { start_target } => {
                    let cam =
                        s.stage3d
                            .scene
                            .as_ref()
                            .zip(s.stage3d.eval_frame())
                            .map(|(sc, ev)| {
                                pick::resolve_camera(
                                    sc,
                                    &ev,
                                    s.stage3d.ui.view_mode,
                                    s.stage3d.ui.active_camera_id.as_deref(),
                                    aspect,
                                )
                            });
                    if let (Some(scene), Some(cam)) = (s.stage3d.scene.as_mut(), cam) {
                        let scale = scene.director_view.distance * 0.0022;
                        let shift = cam.right() * (-d.dx * scale) + cam.up() * (d.dy * scale);
                        scene.director_view.target = [
                            start_target[0] + shift.x,
                            (start_target[1] + shift.y).clamp(0.0, 20.0),
                            start_target[2] + shift.z,
                        ];
                        s.stage3d.dirty_gesture = true;
                        s.stage3d.bump_view();
                    }
                }
                DragState::MoveEntity {
                    id,
                    start_pos,
                    grab_world,
                    axis,
                } => {
                    if let Some(scene) = s.stage3d.scene.as_mut() {
                        let cam = viewport_camera_for(scene, &s.stage3d.ui, aspect);
                        let next = match axis {
                            Some(pick::GizmoAxis::Y) => {
                                let lift = -d.dy * scene.director_view.distance * 0.003;
                                [
                                    start_pos[0],
                                    (start_pos[1] + lift).clamp(0.0, 12.0),
                                    start_pos[2],
                                ]
                            }
                            Some(pick::GizmoAxis::X) => {
                                let ray = cam.ray_at(lx, ly, rw, rh);
                                if let Some(now_hit) = pick::ray_ground_hit(ray, start_pos[1]) {
                                    [
                                        start_pos[0] + (now_hit.x - grab_world.x),
                                        start_pos[1],
                                        start_pos[2],
                                    ]
                                } else {
                                    start_pos
                                }
                            }
                            Some(pick::GizmoAxis::Z) => {
                                let ray = cam.ray_at(lx, ly, rw, rh);
                                if let Some(now_hit) = pick::ray_ground_hit(ray, start_pos[1]) {
                                    [
                                        start_pos[0],
                                        start_pos[1],
                                        start_pos[2] + (now_hit.z - grab_world.z),
                                    ]
                                } else {
                                    start_pos
                                }
                            }
                            None => {
                                let ray = cam.ray_at(lx, ly, rw, rh);
                                if let Some(now_hit) = pick::ray_ground_hit(ray, start_pos[1]) {
                                    let delta = now_hit - grab_world;
                                    let gy = if scene.environment.ground_snap {
                                        scene.environment.ground_height
                                    } else {
                                        start_pos[1]
                                    };
                                    [start_pos[0] + delta.x, gy, start_pos[2] + delta.z]
                                } else {
                                    start_pos
                                }
                            }
                        };
                        set_entity_position(scene, &id, next);
                        s.stage3d.dirty_gesture = true;
                        s.stage3d.bump();
                    }
                }
                DragState::RotateEntity { id, start_rot_y } => {
                    if let Some(scene) = s.stage3d.scene.as_mut() {
                        let next_y = (start_rot_y + d.dx * 0.6).rem_euclid(360.0);
                        set_entity_rot_y(scene, &id, next_y);
                        s.stage3d.dirty_gesture = true;
                        s.stage3d.bump();
                    }
                }
                DragState::ScaleEntity { id, start_scale } => {
                    if let Some(scene) = s.stage3d.scene.as_mut() {
                        let f = (1.0 + d.dx * 0.005).clamp(0.25, 4.0);
                        let next = [start_scale[0] * f, start_scale[1] * f, start_scale[2] * f];
                        set_entity_scale(scene, &id, next);
                        s.stage3d.dirty_gesture = true;
                        s.stage3d.bump();
                    }
                }
                DragState::IkBone {
                    actor_id,
                    bone,
                    anchor_world,
                } => {
                    if let Some(scene) = s.stage3d.scene.as_ref() {
                        let cam = viewport_camera_for(scene, &s.stage3d.ui, aspect);
                        let ray = cam.ray_at(lx, ly, rw, rh);
                        if let Some(target) = pick::ray_camera_plane_hit(ray, cam, anchor_world) {
                            s.stage_solve_ik_drag(&actor_id, bone, target);
                        }
                    }
                }
                DragState::Plan2dEntity { .. } => {}
            }
            tx.instant();
        }
        Phase::Up => {
            s.stage3d.drag = None;
            if !d.cancelled() && s.stage3d.dirty_gesture {
                s.stage_commit_working();
            } else {
                s.stage3d.dirty_gesture = false;
            }
            tx.instant();
        }
    }
}

fn is_entity_locked(scene: &StageScene, id: &str) -> bool {
    scene
        .props
        .iter()
        .find(|p| p.id == id)
        .is_some_and(|p| p.locked || p.source == GeometrySource::Measured)
        || scene
            .actors
            .iter()
            .find(|a| a.id == id)
            .is_some_and(|a| a.locked)
        || scene
            .cameras
            .iter()
            .find(|c| c.id == id)
            .is_some_and(|c| c.locked)
}

fn entity_position(scene: &StageScene, id: &str) -> Option<[f32; 3]> {
    if let Some(a) = scene.actors.iter().find(|a| a.id == id) {
        return Some(a.transform.position);
    }
    if let Some(p) = scene.props.iter().find(|p| p.id == id) {
        return Some(p.transform.position);
    }
    if let Some(c) = scene.cameras.iter().find(|c| c.id == id) {
        return Some(c.position);
    }
    None
}

fn set_entity_position(scene: &mut StageScene, id: &str, pos: [f32; 3]) {
    if let Some(a) = scene.actors.iter_mut().find(|a| a.id == id) {
        a.transform.position = pos;
    } else if let Some(p) = scene.props.iter_mut().find(|p| p.id == id) {
        p.transform.position = pos;
    } else if let Some(c) = scene.cameras.iter_mut().find(|c| c.id == id) {
        let delta = [
            pos[0] - c.position[0],
            pos[1] - c.position[1],
            pos[2] - c.position[2],
        ];
        c.position = pos;
        c.target = [
            c.target[0] + delta[0],
            c.target[1] + delta[1],
            c.target[2] + delta[2],
        ];
    }
}

fn entity_rot_y(scene: &StageScene, id: &str) -> Option<f32> {
    if let Some(a) = scene.actors.iter().find(|a| a.id == id) {
        return Some(a.transform.rotation_deg[1]);
    }
    if let Some(p) = scene.props.iter().find(|p| p.id == id) {
        return Some(p.transform.rotation_deg[1]);
    }
    None
}

fn set_entity_rot_y(scene: &mut StageScene, id: &str, deg: f32) {
    if let Some(a) = scene.actors.iter_mut().find(|a| a.id == id) {
        a.transform.rotation_deg[1] = deg;
    } else if let Some(p) = scene.props.iter_mut().find(|p| p.id == id) {
        p.transform.rotation_deg[1] = deg;
    }
}

fn entity_scale(scene: &StageScene, id: &str) -> Option<[f32; 3]> {
    if let Some(a) = scene.actors.iter().find(|a| a.id == id) {
        return Some(a.transform.scale);
    }
    if let Some(p) = scene.props.iter().find(|p| p.id == id) {
        return Some(p.transform.scale);
    }
    None
}

fn set_entity_scale(scene: &mut StageScene, id: &str, scale: [f32; 3]) {
    if let Some(a) = scene.actors.iter_mut().find(|a| a.id == id) {
        a.transform.scale = scale;
    } else if let Some(p) = scene.props.iter_mut().find(|p| p.id == id) {
        p.transform.scale = scale;
    }
}
