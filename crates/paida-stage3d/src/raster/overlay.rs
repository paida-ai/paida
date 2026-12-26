//! Ground grid & 3D wireframe overlay drawing on raw RGBA/BGRA buffers with zero depth cloning.
use crate::{
    math::{Mat4, Vec3, sample_spline},
    scene::StageScene,
    timeline::EvaluatedFrame,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_ground_grid(
    scene: &StageScene,
    raw: &mut [u8],
    depth: &[f32],
    vp: Mat4,
    w: u32,
    h: u32,
    bgra: bool,
) {
    let y = scene.environment.ground_height;
    let alpha = (scene.environment.ground_opacity * 1.25).clamp(0.0, 1.0);
    if alpha <= 0.01 {
        return;
    }
    let extent: i32 = if w <= 160 { 6 } else { 14 };
    for i in -extent..=extent {
        let fi = i as f32;
        let col = if i == 0 {
            [116, 120, 128]
        } else if i % 5 == 0 {
            [86, 90, 98]
        } else {
            [62, 65, 72]
        };
        let a = if i == 0 {
            (alpha * 0.90).min(1.0)
        } else if i % 5 == 0 {
            alpha * 0.65
        } else {
            alpha * 0.42
        };
        draw_line_3d(
            Vec3::new(-extent as f32, y, fi),
            Vec3::new(extent as f32, y, fi),
            vp,
            col,
            a,
            raw,
            depth,
            w,
            h,
            bgra,
        );
        draw_line_3d(
            Vec3::new(fi, y, -extent as f32),
            Vec3::new(fi, y, extent as f32),
            vp,
            col,
            a,
            raw,
            depth,
            w,
            h,
            bgra,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_overlays(
    scene: &StageScene,
    eval: &EvaluatedFrame,
    vp: Mat4,
    raw: &mut [u8],
    depth: &[f32],
    w: u32,
    h: u32,
    show_cameras: bool,
    bgra: bool,
) {
    for path in &scene.trajectories {
        if path.points.len() < 2 {
            continue;
        }
        let steps = (path.points.len() * 8).clamp(12, 96);
        let mut prev = sample_spline(&path.points, path.closed, 0.0).0;
        for i in 1..=steps {
            let u = i as f32 / steps as f32;
            let cur = sample_spline(&path.points, path.closed, u).0;
            draw_line_3d_untested(prev, cur, vp, [118, 198, 255], 0.9, raw, w, h, bgra);
            prev = cur;
        }
    }
    for m in &scene.calibration.measurements {
        draw_line_3d_untested(
            Vec3::from_array(m.from),
            Vec3::from_array(m.to),
            vp,
            [248, 196, 98],
            0.95,
            raw,
            w,
            h,
            bgra,
        );
    }
    if scene.environment.show_skeleton {
        for actor in &eval.actors {
            if !actor.entity.visible {
                continue;
            }
            for bone in crate::rig::BoneId::ALL {
                if let Some(parent) = bone.parent() {
                    draw_line_3d_untested(
                        actor.skeleton.positions[&parent],
                        actor.skeleton.positions[&bone],
                        vp,
                        [215, 165, 255],
                        0.95,
                        raw,
                        w,
                        h,
                        bgra,
                    );
                }
            }
        }
    }
    if show_cameras {
        for cam in &eval.cameras {
            if !cam.entity.visible {
                continue;
            }
            let dir = (cam.target - cam.eye).normalized();
            let mut right = dir.cross(Vec3::Y);
            if right.length_sq() < 1e-5 {
                right = dir.cross(Vec3::Z);
            }
            right = right.normalized();
            let up = right.cross(dir).normalized();
            let dist = 1.15f32;
            let half_h = (cam.fov_deg.to_radians() * 0.5).tan() * dist;
            let half_w = half_h * cam.aspect.ratio();
            let center = cam.eye + dir * dist;
            let corners = [
                center - right * half_w + up * half_h,
                center + right * half_w + up * half_h,
                center + right * half_w - up * half_h,
                center - right * half_w - up * half_h,
            ];
            let col = if eval.active_camera_id.as_deref() == Some(cam.entity.id.as_str()) {
                [108, 212, 255]
            } else {
                [172, 178, 192]
            };
            for i in 0..4 {
                draw_line_3d_untested(cam.eye, corners[i], vp, col, 0.85, raw, w, h, bgra);
                draw_line_3d_untested(
                    corners[i],
                    corners[(i + 1) % 4],
                    vp,
                    col,
                    0.85,
                    raw,
                    w,
                    h,
                    bgra,
                );
            }
            draw_line_3d(
                cam.eye,
                cam.target,
                vp,
                [242, 118, 118],
                0.45,
                raw,
                depth,
                w,
                h,
                bgra,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_line_3d(
    a: Vec3,
    b: Vec3,
    vp: Mat4,
    col: [u8; 3],
    alpha: f32,
    raw: &mut [u8],
    depth: &[f32],
    w: u32,
    h: u32,
    bgra: bool,
) {
    let Some(pa) = vp.project_point(a, w as f32, h as f32) else {
        return;
    };
    let Some(pb) = vp.project_point(b, w as f32, h as f32) else {
        return;
    };
    let steps = (pb[0] - pa[0])
        .abs()
        .max((pb[1] - pa[1]).abs())
        .ceil()
        .min(2048.0) as i32;
    if steps <= 0 {
        return;
    }
    let inv_steps = 1.0 / steps as f32;
    let dx = (pb[0] - pa[0]) * inv_steps;
    let dy = (pb[1] - pa[1]) * inv_steps;
    let dz = (pb[2] - pa[2]) * inv_steps;
    let (mut fx, mut fy, mut fz) = (pa[0], pa[1], pa[2]);
    for _ in 0..=steps {
        let x = fx.round() as i32;
        let y = fy.round() as i32;
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h && (0.0..=1.0).contains(&fz) {
            let idx = (y as u32 * w + x as u32) as usize;
            if fz <= depth[idx] + 0.002 {
                blend_px(raw, idx * 4, col, alpha, bgra);
            }
        }
        fx += dx;
        fy += dy;
        fz += dz;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_line_3d_untested(
    a: Vec3,
    b: Vec3,
    vp: Mat4,
    col: [u8; 3],
    alpha: f32,
    raw: &mut [u8],
    w: u32,
    h: u32,
    bgra: bool,
) {
    let Some(pa) = vp.project_point(a, w as f32, h as f32) else {
        return;
    };
    let Some(pb) = vp.project_point(b, w as f32, h as f32) else {
        return;
    };
    let steps = (pb[0] - pa[0])
        .abs()
        .max((pb[1] - pa[1]).abs())
        .ceil()
        .min(2048.0) as i32;
    if steps <= 0 {
        return;
    }
    let inv_steps = 1.0 / steps as f32;
    let dx = (pb[0] - pa[0]) * inv_steps;
    let dy = (pb[1] - pa[1]) * inv_steps;
    let (mut fx, mut fy) = (pa[0], pa[1]);
    for _ in 0..=steps {
        let x = fx.round() as i32;
        let y = fy.round() as i32;
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
            blend_px(
                raw,
                ((y as u32 * w + x as u32) * 4) as usize,
                col,
                alpha,
                bgra,
            );
        }
        fx += dx;
        fy += dy;
    }
}

#[inline(always)]
fn blend_px(raw: &mut [u8], o: usize, col: [u8; 3], alpha: f32, bgra: bool) {
    let inv = 1.0 - alpha;
    let (c0, c1, c2) = if bgra {
        (col[2] as f32, col[1] as f32, col[0] as f32)
    } else {
        (col[0] as f32, col[1] as f32, col[2] as f32)
    };
    raw[o] = (raw[o] as f32 * inv + c0 * alpha) as u8;
    raw[o + 1] = (raw[o + 1] as f32 * inv + c1 * alpha) as u8;
    raw[o + 2] = (raw[o + 2] as f32 * inv + c2 * alpha) as u8;
    raw[o + 3] = 255;
}
