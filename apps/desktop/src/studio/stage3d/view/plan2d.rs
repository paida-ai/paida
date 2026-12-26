//! Interactive 2D top-down architectural floorplan (`ViewMode::Plan2D`) displaying
//! calibrated room bounds, measurement callouts, camera FOV cones, trajectories,
//! and directly draggable actors, props, and cameras in real-world meters.
use crate::studio::{Studio, controls::glyph, stage3d::DragState};
use paida_core::stage3d::{GeometrySource, evaluate_frame, math::sample_spline};
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font, radius},
};
use rune::{Cursor, Drag, El, LineCap, Phase, Shape, Tx, canvas, el, row};

pub fn draw(s: &Studio, w: f32, h: f32) -> El {
    let Some(scene) = s.stage3d.scene.as_ref() else {
        return el().size(w, h).fill(c(tone::MEDIA));
    };
    let eval = evaluate_frame(scene, s.stage3d.ui.current_frame);

    // Compute world-to-2D scale (meters -> pixels) centered at (w/2, h/2)
    let room_span = scene
        .calibration
        .room
        .as_ref()
        .map_or(10.0f32, |r| r.width_m.max(r.depth_m) + 3.0);
    let px_per_m = ((w.min(h) - 88.0).max(160.0) / room_span.clamp(6.0, 24.0)).clamp(20.0, 90.0);
    let cx = w * 0.5;
    let cy = h * 0.5;
    let to_px = |wx: f32, wz: f32| -> [f32; 2] { [cx + wx * px_per_m, cy + wz * px_per_m] };

    // Draw meter grid, room walls, measurements, trajectories, and camera FOV wedges
    let mut shp = Shape::new();
    let half_m = 10;
    for i in -half_m..=half_m {
        let m = i as f32;
        let p0 = to_px(m, -half_m as f32);
        let p1 = to_px(m, half_m as f32);
        let q0 = to_px(-half_m as f32, m);
        let q1 = to_px(half_m as f32, m);
        let line_c = if i == 0 {
            c(tone::MEDIA_ACTIVE).alpha(0.32)
        } else {
            c(tone::ON_MEDIA).alpha(0.08)
        };
        shp = shp
            .line(p0, p1, 1.0, LineCap::Butt, line_c)
            .line(q0, q1, 1.0, LineCap::Butt, line_c);
    }

    if let Some(room) = &scene.calibration.room {
        let tl = to_px(-room.width_m * 0.5, -room.depth_m * 0.5);
        let rw = room.width_m * px_per_m;
        let rd = room.depth_m * px_per_m;
        let border_c = if room.source == GeometrySource::Measured {
            c(tone::MEDIA_ACTIVE).alpha(0.88)
        } else {
            c(tone::MEDIA_DIM).alpha(0.65)
        };
        shp = shp
            .rect([tl[0], tl[1], rw, rd], c(tone::MEDIA_TILE).alpha(0.45))
            .line(tl, [tl[0] + rw, tl[1]], 2.0, LineCap::Round, border_c)
            .line(
                [tl[0] + rw, tl[1]],
                [tl[0] + rw, tl[1] + rd],
                2.0,
                LineCap::Round,
                border_c,
            )
            .line(
                [tl[0] + rw, tl[1] + rd],
                [tl[0], tl[1] + rd],
                2.0,
                LineCap::Round,
                border_c,
            )
            .line([tl[0], tl[1] + rd], tl, 2.0, LineCap::Round, border_c);
    }

    for m in &scene.calibration.measurements {
        let a = to_px(m.from[0], m.from[2]);
        let b = to_px(m.to[0], m.to[2]);
        shp = shp.line(a, b, 2.0, LineCap::Round, c(tone::MEDIA_FAVORITE));
    }

    for traj in &scene.trajectories {
        if traj.points.len() < 2 {
            continue;
        }
        let steps = (traj.points.len() * 8).clamp(16, 80);
        let mut prev = sample_spline(&traj.points, traj.closed, 0.0).0;
        for step in 1..=steps {
            let t = step as f32 / steps as f32;
            let cur = sample_spline(&traj.points, traj.closed, t).0;
            shp = shp.line(
                to_px(prev.x, prev.z),
                to_px(cur.x, cur.z),
                2.0,
                LineCap::Round,
                c(tone::MEDIA_ACTIVE),
            );
            prev = cur;
        }
    }

    for cam in &eval.cameras {
        if !cam.entity.visible {
            continue;
        }
        let origin = to_px(cam.eye.x, cam.eye.z);
        let dx = cam.target.x - cam.eye.x;
        let dz = cam.target.z - cam.eye.z;
        let yaw = dz.atan2(dx);
        let half = (cam.fov_deg.to_radians() * 0.5).clamp(0.12, 1.1);
        let len = 2.4 * px_per_m;
        let l_pt = [
            origin[0] + (yaw - half).cos() * len,
            origin[1] + (yaw - half).sin() * len,
        ];
        let r_pt = [
            origin[0] + (yaw + half).cos() * len,
            origin[1] + (yaw + half).sin() * len,
        ];
        let cone_c = c(tone::MEDIA_ACTIVE).alpha(0.55);
        shp = shp
            .line(origin, l_pt, 1.5, LineCap::Round, cone_c)
            .line(origin, r_pt, 1.5, LineCap::Round, cone_c)
            .line(l_pt, r_pt, 1.0, LineCap::Round, cone_c);
    }

    let mut root = el()
        .key("stage3d-plan2d")
        .size(w, h)
        .fill(c(tone::MEDIA))
        .child(canvas(shp).absolute(0.0, 0.0).size(w, h));

    // Draggable Props
    for p in &eval.props {
        if !p.entity.visible {
            continue;
        }
        let [px, py] = to_px(p.transform.position[0], p.transform.position[2]);
        let pw =
            (p.entity.dimensions[0] * p.transform.scale[0].abs() * px_per_m).clamp(24.0, 260.0);
        let pd =
            (p.entity.dimensions[2] * p.transform.scale[2].abs() * px_per_m).clamp(20.0, 220.0);
        let selected = s.stage3d.ui.selected_entity.as_deref() == Some(p.entity.id.as_str());
        let measured = p.entity.source == GeometrySource::Measured;
        let pid = p.entity.id.clone();
        let locked = p.entity.locked || measured;
        root = root.child(
            el().key(format!("plan2d-prop-{pid}"))
                .absolute(px - pw * 0.5, py - pd * 0.5)
                .size(pw, pd)
                .center()
                .radius(4.0)
                .fill(
                    c(if selected {
                        tone::MEDIA_ACTIVE
                    } else {
                        tone::MEDIA_BUTTON
                    })
                    .alpha(0.72),
                )
                .border(
                    if selected { 2.0 } else { 1.0 },
                    c(if measured {
                        tone::MEDIA_FAVORITE
                    } else {
                        tone::ON_MEDIA
                    })
                    .alpha(0.75),
                )
                .cursor(if locked {
                    Cursor::Default
                } else {
                    Cursor::Grab
                })
                .child(caption(
                    if measured {
                        format!("{} 🔒", p.entity.name)
                    } else {
                        p.entity.name.clone()
                    },
                    font::MICRO,
                    font::MEDIUM,
                    tone::ON_MEDIA,
                ))
                .on_drag(move |s: &mut Studio, d: &mut Drag, tx: &mut Tx| {
                    drag_plan_entity(s, &pid, px_per_m, locked, d, tx);
                }),
        );
    }

    // Draggable Actors
    for a in &eval.actors {
        if !a.entity.visible {
            continue;
        }
        let [ax, ay] = to_px(a.transform.position[0], a.transform.position[2]);
        let selected = s.stage3d.ui.selected_entity.as_deref() == Some(a.entity.id.as_str());
        let aid = a.entity.id.clone();
        let locked = a.entity.locked;
        root = root
            .child(
                el().key(format!("plan2d-actor-{aid}"))
                    .absolute(ax - 15.0, ay - 15.0)
                    .size(30.0, 30.0)
                    .center()
                    .radius(15.0)
                    .fill(c(if selected {
                        tone::MEDIA_ACTIVE
                    } else {
                        tone::BLUE
                    }))
                    .border(2.0, c(tone::ON_MEDIA))
                    .cursor(if locked {
                        Cursor::Default
                    } else {
                        Cursor::Grab
                    })
                    .child(glyph("person", 14.0, tone::ON_MEDIA))
                    .on_drag(move |s: &mut Studio, d: &mut Drag, tx: &mut Tx| {
                        drag_plan_entity(s, &aid, px_per_m, locked, d, tx);
                    }),
            )
            .child(
                caption(&a.entity.name, font::MICRO, font::MEDIUM, tone::ON_MEDIA)
                    .absolute(ax - 22.0, ay + 17.0),
            );
    }

    // Draggable Cameras
    for cam in &eval.cameras {
        if !cam.entity.visible {
            continue;
        }
        let [kx, ky] = to_px(cam.eye.x, cam.eye.z);
        let selected = s.stage3d.ui.selected_entity.as_deref() == Some(cam.entity.id.as_str());
        let cid = cam.entity.id.clone();
        let locked = cam.entity.locked;
        root = root.child(
            el().key(format!("plan2d-cam-{cid}"))
                .absolute(kx - 14.0, ky - 14.0)
                .size(28.0, 28.0)
                .center()
                .radius(radius::SMALL)
                .fill(c(if selected {
                    tone::MEDIA_FAVORITE
                } else {
                    tone::MEDIA_TILE
                }))
                .border(1.5, c(tone::MEDIA_ACTIVE))
                .cursor(if locked {
                    Cursor::Default
                } else {
                    Cursor::Grab
                })
                .child(glyph("camera", 13.0, tone::ON_MEDIA))
                .on_drag(move |s: &mut Studio, d: &mut Drag, tx: &mut Tx| {
                    drag_plan_entity(s, &cid, px_per_m, locked, d, tx);
                }),
        );
    }

    // Room badge HUD
    let badge_text = match &scene.calibration.room {
        Some(r) => format!(
            "2D 俯视平面图 · 房间 {:.1}m × {:.1}m × {:.1}m（{}）· 直接拖拽调整 XZ 站位",
            r.width_m,
            r.depth_m,
            r.height_m,
            if r.source == GeometrySource::Measured {
                "实测锁定"
            } else {
                "估算"
            }
        ),
        None => "2D 俯视平面图 · 1 格 = 1 米 · 直接拖拽角色/道具/机位".into(),
    };
    let mut out = root
        .child(
            row()
                .absolute(14.0, 14.0)
                .h(26.0)
                .px(10.0)
                .center()
                .radius(radius::ELEMENT)
                .fill(c(tone::SCRIM).alpha(0.76))
                .border(1.0, c(tone::ON_MEDIA).alpha(0.14))
                .child(caption(
                    badge_text,
                    font::MICRO,
                    font::MEDIUM,
                    tone::ON_MEDIA,
                )),
        )
        .child(
            row()
                .key("stage3d-view-menu-btn")
                .button_role()
                .label("切换视角")
                .absolute(14.0, (h - 42.0).max(16.0))
                .h(30.0)
                .px(10.0)
                .gap(6.0)
                .center()
                .radius(radius::ELEMENT)
                .fill(c(tone::SCRIM).alpha(0.76))
                .hover(c(tone::MEDIA_BUTTON))
                .border(1.0, c(tone::ON_MEDIA).alpha(0.14))
                .cursor(Cursor::Pointer)
                .child(glyph("compass", 13.0, tone::ON_MEDIA))
                .child(caption(
                    "2D 俯视图",
                    font::MICRO,
                    font::MEDIUM,
                    tone::ON_MEDIA,
                ))
                .child(glyph("drop", 10.0, tone::MEDIA_DIM))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    let next = !s.stage3d.ui.view_menu_open;
                    s.stage3d.ui.close_popups();
                    s.stage3d.ui.view_menu_open = next;
                    tx.instant();
                }),
        );
    if s.stage3d.ui.view_menu_open {
        out = out.child(super::viewport_menus::draw_view_menu(
            s,
            14.0,
            (h - 48.0).max(16.0),
        ));
    }
    out
}

fn drag_plan_entity(
    s: &mut Studio,
    entity_id: &str,
    px_per_m: f32,
    locked: bool,
    d: &mut Drag,
    tx: &mut Tx,
) {
    match d.phase {
        Phase::Down => {
            s.stage3d.ui.select_entity(Some(entity_id.to_owned()));
            if let Some(scene) = s.stage3d.scene.as_ref() {
                if scene.cameras.iter().any(|c| c.id == entity_id) {
                    s.stage3d.ui.active_camera_id = Some(entity_id.to_owned());
                }
                if !locked {
                    let pos = scene
                        .actors
                        .iter()
                        .find(|a| a.id == entity_id)
                        .map(|a| a.transform.position)
                        .or_else(|| {
                            scene
                                .props
                                .iter()
                                .find(|p| p.id == entity_id)
                                .map(|p| p.transform.position)
                        })
                        .or_else(|| {
                            scene
                                .cameras
                                .iter()
                                .find(|c| c.id == entity_id)
                                .map(|c| c.position)
                        });
                    if let Some(start_pos) = pos {
                        s.stage3d.drag = Some(DragState::Plan2dEntity {
                            id: entity_id.to_owned(),
                            start_pos,
                            px_per_m,
                        });
                    }
                }
            }
            s.stage3d.bump();
            tx.instant();
        }
        Phase::Move => {
            let Some(DragState::Plan2dEntity {
                id,
                start_pos,
                px_per_m,
            }) = s.stage3d.drag.clone()
            else {
                return;
            };
            let dx_m = d.dx / px_per_m.max(1.0);
            let dz_m = d.dy / px_per_m.max(1.0);
            let next = [start_pos[0] + dx_m, start_pos[1], start_pos[2] + dz_m];
            if let Some(scene) = s.stage3d.scene.as_mut() {
                if let Some(a) = scene.actors.iter_mut().find(|a| a.id == id) {
                    a.transform.position = next;
                } else if let Some(p) = scene.props.iter_mut().find(|p| p.id == id) {
                    p.transform.position = next;
                } else if let Some(c) = scene.cameras.iter_mut().find(|c| c.id == id) {
                    let delta = [next[0] - c.position[0], 0.0, next[2] - c.position[2]];
                    c.position = next;
                    c.target[0] += delta[0];
                    c.target[2] += delta[2];
                }
                s.stage3d.dirty_gesture = true;
                s.stage3d.bump();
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
