//! Mesh packing (split into normal & selected batches for Fresnel selection rim),
//! 3D line-overlay builders (infinite studio grid, room bounds, measurements,
//! trajectories, camera frustums, height guides, skeleton), and SOLID + wireframe
//! Jimeng-style 3D Move/Rotate/Scale transform gizmos.
use super::pick::ViewportCamera;
use paida_core::stage3d::{
    BoneId, EvaluatedFrame, GeometrySource, RenderScene, StageScene, Vec3, math::sample_spline,
};
use paida_feature_stage3d::GizmoTool;

#[derive(Default)]
pub(super) struct PackedMeshes {
    pub normal_verts: Vec<f32>,
    pub normal_indices: Vec<u32>,
    pub sel_verts: Vec<f32>,
    pub sel_indices: Vec<u32>,
    /// Index prefix count for shadow-casting actors & props (excludes camera gizmos/targets).
    pub shadow_norm_count: u32,
    pub shadow_sel_count: u32,
}

/// Packs render instances directly into caller-owned reusable vectors (zero per-frame allocations).
/// Shadow casters (actors & props) are packed first so GPU planar shadows reuse the exact same
/// vertex/index buffers without extra uploads, and CPU-only `"__shadows__"` discs are skipped.
pub(super) fn pack_render_scene_into(rscene: &RenderScene, out: &mut PackedMeshes) {
    out.normal_verts.clear();
    out.normal_indices.clear();
    out.sel_verts.clear();
    out.sel_indices.clear();
    out.shadow_norm_count = 0;
    out.shadow_sel_count = 0;
    let mut base_n = 0u32;
    let mut base_s = 0u32;
    for pass in 0..2 {
        for inst in &rscene.instances {
            if inst.entity_id == "__shadows__" {
                continue;
            }
            let casts_shadow = !inst.is_camera && !inst.entity_id.starts_with("__");
            if (pass == 0) != casts_shadow {
                continue;
            }
            let (verts, indices, base) = if inst.highlight {
                (&mut out.sel_verts, &mut out.sel_indices, &mut base_s)
            } else {
                (&mut out.normal_verts, &mut out.normal_indices, &mut base_n)
            };
            verts.reserve(inst.mesh.vertices.len() * 10);
            indices.reserve(inst.mesh.indices.len());
            let is_identity = inst.model.cols
                == [
                    [1.0, 0.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0, 0.0],
                    [0.0, 0.0, 0.0, 1.0],
                ];
            if is_identity {
                for v in &inst.mesh.vertices {
                    verts.extend_from_slice(&[
                        v.pos[0],
                        v.pos[1],
                        v.pos[2],
                        v.normal[0],
                        v.normal[1],
                        v.normal[2],
                        v.color[0],
                        v.color[1],
                        v.color[2],
                        v.color[3],
                    ]);
                }
            } else {
                for v in &inst.mesh.vertices {
                    let wp = inst.model.transform_point(Vec3::from_array(v.pos));
                    let wn = inst
                        .model
                        .transform_dir(Vec3::from_array(v.normal))
                        .normalized();
                    verts.extend_from_slice(&[
                        wp.x, wp.y, wp.z, wn.x, wn.y, wn.z, v.color[0], v.color[1], v.color[2],
                        v.color[3],
                    ]);
                }
            }
            let b = *base;
            for &idx in &inst.mesh.indices {
                indices.push(b + idx);
            }
            *base = b + inst.mesh.vertices.len() as u32;
        }
        if pass == 0 {
            out.shadow_norm_count = out.normal_indices.len() as u32;
            out.shadow_sel_count = out.sel_indices.len() as u32;
        }
    }
}

fn push_line(out: &mut Vec<f32>, a: Vec3, b: Vec3, col: [f32; 4]) {
    out.extend_from_slice(&[a.x, a.y, a.z, col[0], col[1], col[2], col[3]]);
    out.extend_from_slice(&[b.x, b.y, b.z, col[0], col[1], col[2], col[3]]);
}

fn push_tri(out: &mut Vec<f32>, a: Vec3, b: Vec3, c: Vec3, col: [f32; 4]) {
    out.extend_from_slice(&[a.x, a.y, a.z, col[0], col[1], col[2], col[3]]);
    out.extend_from_slice(&[b.x, b.y, b.z, col[0], col[1], col[2], col[3]]);
    out.extend_from_slice(&[c.x, c.y, c.z, col[0], col[1], col[2], col[3]]);
}

fn push_quad(out: &mut Vec<f32>, p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, col: [f32; 4]) {
    push_tri(out, p0, p1, p2, col);
    push_tri(out, p0, p2, p3, col);
}

/// Static infinite studio grid builder cached separately from dynamic animation overlays.
pub(super) fn build_grid_lines(gy: f32, ground_opacity: f32, out: &mut Vec<f32>) {
    out.clear();
    let alpha = (ground_opacity * 1.45).clamp(0.28, 1.0);
    let half = 34;
    out.reserve(((half * 2 + 1) * 4) as usize * 7);
    for i in -half..=half {
        let p = i as f32;
        let major = i % 5 == 0;
        let col = if i == 0 {
            [0.54, 0.56, 0.60, (alpha * 0.96).min(1.0)]
        } else if major {
            [0.42, 0.44, 0.48, (alpha * 0.78).min(1.0)]
        } else {
            [0.34, 0.36, 0.40, (alpha * 0.62).min(1.0)]
        };
        push_line(
            out,
            Vec3::new(p, gy, -half as f32),
            Vec3::new(p, gy, half as f32),
            col,
        );
        push_line(
            out,
            Vec3::new(-half as f32, gy, p),
            Vec3::new(half as f32, gy, p),
            col,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_overlay_lines_into(
    scene: &StageScene,
    eval: &EvaluatedFrame,
    show_trajectories: bool,
    show_cameras: bool,
    show_skeleton: bool,
    show_height_guide: bool,
    selected_id: Option<&str>,
    draft_path: &[[f32; 3]],
    out: &mut Vec<f32>,
) {
    out.clear();
    let gy = scene.environment.ground_height;

    // Subtle ground-only perimeter outline for calibrated room (keeps 3D studio sky pitch-clean
    // like Jimeng while 2D Plan view shows full architectural room walls).
    if let Some(room) = &scene.calibration.room {
        let hw = room.width_m * 0.5;
        let hd = room.depth_m * 0.5;
        let col = if room.source == GeometrySource::Measured {
            [0.36, 0.80, 0.76, 0.36]
        } else {
            [0.50, 0.56, 0.66, 0.24]
        };
        let y = gy + 0.005;
        let c0 = Vec3::new(-hw, y, -hd);
        let c1 = Vec3::new(hw, y, -hd);
        let c2 = Vec3::new(hw, y, hd);
        let c3 = Vec3::new(-hw, y, hd);
        push_line(out, c0, c1, col);
        push_line(out, c1, c2, col);
        push_line(out, c2, c3, col);
        push_line(out, c3, c0, col);
    }

    for m in &scene.calibration.measurements {
        push_line(
            out,
            Vec3::from_array(m.from),
            Vec3::from_array(m.to),
            [0.95, 0.78, 0.30, 0.72],
        );
    }

    if show_trajectories {
        for traj in &scene.trajectories {
            if traj.points.len() < 2 {
                continue;
            }
            let steps = (traj.points.len() * 10).clamp(16, 120);
            let mut prev = sample_spline(&traj.points, traj.closed, 0.0).0;
            for s in 1..=steps {
                let t = s as f32 / steps as f32;
                let cur = sample_spline(&traj.points, traj.closed, t).0;
                push_line(
                    out,
                    prev + Vec3::new(0.0, 0.04, 0.0),
                    cur + Vec3::new(0.0, 0.04, 0.0),
                    [0.36, 0.84, 0.98, 0.95],
                );
                prev = cur;
            }
        }
    }
    if draft_path.len() >= 2 {
        for w in draft_path.windows(2) {
            push_line(
                out,
                Vec3::from_array(w[0]) + Vec3::new(0.0, 0.05, 0.0),
                Vec3::from_array(w[1]) + Vec3::new(0.0, 0.05, 0.0),
                [0.98, 0.68, 0.25, 1.0],
            );
        }
    }

    if show_cameras {
        for cam in &eval.cameras {
            if !cam.entity.visible {
                continue;
            }
            let f = (cam.target - cam.eye).normalized();
            let r = f.cross(Vec3::Y).normalized();
            let u = r.cross(f).normalized();
            let d = 0.72;
            let hh = d * (cam.fov_deg.to_radians() * 0.5).tan();
            let hw = hh * cam.aspect.ratio();
            let center = cam.eye + f * d;
            let c0 = center - r * hw + u * hh;
            let c1 = center + r * hw + u * hh;
            let c2 = center + r * hw - u * hh;
            let c3 = center - r * hw - u * hh;
            let is_sel = selected_id == Some(cam.entity.id.as_str());
            let col = if is_sel {
                [0.34, 0.88, 0.96, 0.90]
            } else {
                [0.54, 0.70, 0.82, 0.40]
            };
            for corner in [c0, c1, c2, c3] {
                push_line(out, cam.eye, corner, col);
            }
            push_line(out, c0, c1, col);
            push_line(out, c1, c2, col);
            push_line(out, c2, c3, col);
            push_line(out, c3, c0, col);
            if is_sel {
                push_line(out, cam.eye, cam.target, [0.30, 0.86, 0.88, 0.92]);
            }
        }
    }

    if show_height_guide
        && let Some(sel) = selected_id
        && let Some(pos) = eval_entity_origin(eval, sel)
        && (pos.y - gy).abs() > 0.04
    {
        let segs = 8;
        let base = Vec3::new(pos.x, gy, pos.z);
        for i in (0..segs).step_by(2) {
            let t0 = i as f32 / segs as f32;
            let t1 = (i + 1) as f32 / segs as f32;
            push_line(
                out,
                base + (pos - base) * t0,
                base + (pos - base) * t1,
                [0.95, 0.82, 0.34, 0.92],
            );
        }
        let r = 0.14;
        push_line(
            out,
            base - Vec3::X * r,
            base + Vec3::X * r,
            [0.95, 0.82, 0.34, 0.85],
        );
        push_line(
            out,
            base - Vec3::Z * r,
            base + Vec3::Z * r,
            [0.95, 0.82, 0.34, 0.85],
        );
    }

    if show_skeleton || scene.environment.show_skeleton {
        for a in &eval.actors {
            if !a.entity.visible {
                continue;
            }
            for bone in BoneId::ALL {
                if let Some(parent) = bone.parent()
                    && let (Some(&p0), Some(&p1)) = (
                        a.skeleton.positions.get(&parent),
                        a.skeleton.positions.get(&bone),
                    )
                {
                    push_line(out, p0, p1, [0.32, 0.88, 0.86, 0.88]);
                }
            }
        }
    }
}

/// Returns `(gizmo_solid_tri_verts, gizmo_line_verts)` matching Jimeng's crisp
/// solid-cone Move arrows + translucent XY/XZ/YZ drag squares, Rotate rings with
/// solid diamond handles + 4 outer ring arrowheads, and solid Scale tip cubes.
pub(super) fn build_gizmo_geometry(
    eval: &EvaluatedFrame,
    cam: ViewportCamera,
    selected_id: Option<&str>,
    tool: GizmoTool,
    pose_mode: bool,
) -> (Vec<f32>, Vec<f32>) {
    let mut tris = Vec::new();
    let mut lines = Vec::new();
    if pose_mode || matches!(tool, GizmoTool::Trajectory | GizmoTool::PoseIk) {
        return (tris, lines);
    }
    let Some(sel) = selected_id else {
        return (tris, lines);
    };
    let Some(origin) = eval_entity_origin(eval, sel) else {
        return (tris, lines);
    };

    let dist = (cam.eye - origin).length().max(0.8);
    // Crisp Jimeng proportions: sleek refined arrows & tight torso-hugging rotation rings
    let len = (dist * 0.118).clamp(0.42, 1.38);
    let col_x = [0.95, 0.25, 0.25, 1.0];
    let col_y = [0.24, 0.86, 0.42, 1.0];
    let col_z = [0.22, 0.50, 0.98, 1.0];

    match tool {
        GizmoTool::Select | GizmoTool::Move => {
            // Solid translucent XY (yellow), XZ (magenta), YZ (cyan) plane quads
            let sq = len * 0.25;
            push_plane_handle(
                &mut tris,
                &mut lines,
                origin,
                Vec3::X * sq,
                Vec3::Y * sq,
                [0.96, 0.88, 0.26, 0.46],
            );
            push_plane_handle(
                &mut tris,
                &mut lines,
                origin,
                Vec3::X * sq,
                Vec3::Z * sq,
                [0.90, 0.30, 0.88, 0.46],
            );
            push_plane_handle(
                &mut tris,
                &mut lines,
                origin,
                Vec3::Y * sq,
                Vec3::Z * sq,
                [0.26, 0.86, 0.96, 0.46],
            );

            // Sleek shafts + sharp solid filled cones for X / Y / Z
            push_solid_arrow(&mut tris, origin, Vec3::X, Vec3::Y, Vec3::Z, len, col_x);
            push_solid_arrow(&mut tris, origin, Vec3::Y, Vec3::X, Vec3::Z, len, col_y);
            push_solid_arrow(&mut tris, origin, Vec3::Z, Vec3::X, Vec3::Y, len, col_z);
        }
        GizmoTool::Rotate => {
            // Lift Rotate ring origin to actor torso center just like Jimeng `jm_deep_04_rotate_gizmo.png`
            let center = origin + Vec3::new(0.0, 0.78, 0.0);
            let rad = len * 0.96;
            push_circle(
                &mut lines,
                center,
                Vec3::Y,
                Vec3::Z,
                rad,
                [0.95, 0.25, 0.25, 0.94],
                64,
            );
            push_circle(
                &mut lines,
                center,
                Vec3::X,
                Vec3::Z,
                rad,
                [0.24, 0.86, 0.42, 0.94],
                64,
            );
            push_circle(
                &mut lines,
                center,
                Vec3::X,
                Vec3::Y,
                rad,
                [0.22, 0.50, 0.98, 0.94],
                64,
            );

            // Solid colored directional diamond markers on X, Y, Z rings
            push_ring_arrow(
                &mut tris,
                center + Vec3::Z * rad,
                Vec3::Y,
                Vec3::Z,
                rad * 0.14,
                col_x,
            );
            push_ring_arrow(
                &mut tris,
                center + Vec3::X * rad,
                Vec3::Z,
                Vec3::X,
                rad * 0.14,
                col_y,
            );
            push_ring_arrow(
                &mut tris,
                center + Vec3::X * rad,
                Vec3::Y,
                Vec3::X,
                rad * 0.14,
                col_z,
            );

            // Outer yellow screen-aligned ring with 4 slim pointed triangular ticks
            let outer_r = rad * 1.18;
            let yellow = [0.94, 0.86, 0.30, 0.88];
            push_circle(
                &mut lines,
                center,
                cam.right(),
                cam.up(),
                outer_r,
                yellow,
                64,
            );
            let tick = outer_r * 0.11;
            for (dir, perp) in [
                (cam.right(), cam.up()),
                (-cam.right(), cam.up()),
                (cam.up(), cam.right()),
                (-cam.up(), cam.right()),
            ] {
                let tip = center + dir * (outer_r + tick);
                let b0 = center + dir * (outer_r - tick * 0.12) + perp * (tick * 0.34);
                let b1 = center + dir * (outer_r - tick * 0.12) - perp * (tick * 0.34);
                push_tri(&mut tris, tip, b0, b1, [0.96, 0.88, 0.34, 0.98]);
            }
        }
        GizmoTool::Scale => {
            let s = len * 0.082;
            for (axis, u, v, col) in [
                (Vec3::X, Vec3::Y, Vec3::Z, col_x),
                (Vec3::Y, Vec3::X, Vec3::Z, col_y),
                (Vec3::Z, Vec3::X, Vec3::Y, col_z),
            ] {
                let tip = origin + axis * len;
                push_solid_rod(&mut tris, origin, tip - axis * s, u, v, len * 0.014, col);
                push_solid_cube(&mut tris, tip, s, col);
            }
            push_solid_cube(&mut tris, origin, s * 0.72, [0.92, 0.93, 0.96, 0.96]);
        }
        _ => {}
    }

    (tris, lines)
}

pub(super) fn eval_entity_origin(eval: &EvaluatedFrame, id: &str) -> Option<Vec3> {
    if let Some(a) = eval.actors.iter().find(|a| a.entity.id == id) {
        return Some(a.transform.pos());
    }
    if let Some(p) = eval.props.iter().find(|p| p.entity.id == id) {
        return Some(p.transform.pos());
    }
    if let Some(c) = eval.cameras.iter().find(|c| c.entity.id == id) {
        return Some(c.eye);
    }
    None
}

fn push_plane_handle(
    tris: &mut Vec<f32>,
    lines: &mut Vec<f32>,
    o: Vec3,
    a: Vec3,
    b: Vec3,
    col: [f32; 4],
) {
    let p1 = o + a;
    let p2 = o + a + b;
    let p3 = o + b;
    push_quad(tris, o, p1, p2, p3, col);
    let edge = [col[0], col[1], col[2], 0.92];
    push_line(lines, p1, p2, edge);
    push_line(lines, p2, p3, edge);
}

fn push_solid_rod(tris: &mut Vec<f32>, a: Vec3, b: Vec3, u: Vec3, v: Vec3, r: f32, col: [f32; 4]) {
    let segs = 6usize;
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
        let d0 = u * a0.cos() + v * a0.sin();
        let d1 = u * a1.cos() + v * a1.sin();
        push_quad(tris, a + d0 * r, a + d1 * r, b + d1 * r, b + d0 * r, col);
    }
}

fn push_solid_arrow(
    tris: &mut Vec<f32>,
    origin: Vec3,
    axis: Vec3,
    u: Vec3,
    v: Vec3,
    len: f32,
    col: [f32; 4],
) {
    let neck = origin + axis * (len * 0.80);
    let tip = origin + axis * len;
    let shaft_r = len * 0.011;
    let head_r = len * 0.048;
    push_solid_rod(tris, origin, neck, u, v, shaft_r, col);
    let segs = 12usize;
    let dark = [col[0] * 0.82, col[1] * 0.82, col[2] * 0.82, col[3]];
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
        let p0 = neck + (u * a0.cos() + v * a0.sin()) * head_r;
        let p1 = neck + (u * a1.cos() + v * a1.sin()) * head_r;
        push_tri(tris, tip, p0, p1, col);
        push_tri(tris, neck, p1, p0, dark);
    }
}

fn push_ring_arrow(
    tris: &mut Vec<f32>,
    center: Vec3,
    tangent: Vec3,
    radial: Vec3,
    size: f32,
    col: [f32; 4],
) {
    let tip_a = center + tangent * size;
    let tip_b = center - tangent * size;
    let s0 = center + radial * (size * 0.34);
    let s1 = center - radial * (size * 0.34);
    push_tri(tris, tip_a, s0, s1, col);
    push_tri(tris, tip_b, s1, s0, col);
}

fn push_solid_cube(tris: &mut Vec<f32>, c: Vec3, h: f32, col: [f32; 4]) {
    let p = [
        c + Vec3::new(-h, -h, -h),
        c + Vec3::new(h, -h, -h),
        c + Vec3::new(h, h, -h),
        c + Vec3::new(-h, h, -h),
        c + Vec3::new(-h, -h, h),
        c + Vec3::new(h, -h, h),
        c + Vec3::new(h, h, h),
        c + Vec3::new(-h, h, h),
    ];
    for (a, b, c_i, d) in [
        (4, 5, 6, 7),
        (1, 0, 3, 2),
        (5, 1, 2, 6),
        (0, 4, 7, 3),
        (7, 6, 2, 3),
        (0, 1, 5, 4),
    ] {
        push_quad(tris, p[a], p[b], p[c_i], p[d], col);
    }
}

fn push_circle(
    out: &mut Vec<f32>,
    center: Vec3,
    u: Vec3,
    v: Vec3,
    r: f32,
    col: [f32; 4],
    segs: usize,
) {
    let mut prev = center + u * r;
    for i in 1..=segs {
        let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let (sa, ca) = a.sin_cos();
        let cur = center + u * (ca * r) + v * (sa * r);
        push_line(out, prev, cur, col);
        prev = cur;
    }
}
