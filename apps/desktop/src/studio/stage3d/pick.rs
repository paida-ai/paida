//! Deterministic camera math, world-to-viewport projection, ray-cast entity &
//! IK bone picking, and ground-plane drag utilities shared identically by the
//! GPU (`rune::wgpu`) and CPU software render paths.
use paida_core::stage3d::{
    Aabb, BoneId, EvaluatedFrame, Mat4, Ray, StageScene, Vec3, evaluate_frame,
};
use paida_feature_stage3d::{GizmoTool, StageEditorState, ViewMode};

#[derive(Clone, Copy, Debug)]
pub struct ViewportCamera {
    pub eye: Vec3,
    pub target: Vec3,
    pub fov_deg: f32,
    pub aspect: f32,
    pub vp: Mat4,
}

impl ViewportCamera {
    pub(super) fn gizmo_length(self, origin: Vec3) -> f32 {
        ((self.eye - origin).length() * 0.118).clamp(0.42, 1.38)
    }

    pub(super) fn gizmo_vertex(self, v: &[f32], width: f32, height: f32) -> Option<[f32; 2]> {
        let [x, y, z] = self.project(Vec3::new(v[0], v[1], v[2]), width, height)?;
        (x.is_finite() && y.is_finite() && (0.0..=1.0).contains(&z)).then_some([x, y])
    }

    pub fn forward(self) -> Vec3 {
        (self.target - self.eye).normalized()
    }
    pub fn right(self) -> Vec3 {
        let f = self.forward();
        let r = f.cross(Vec3::Y);
        if r.dot(r) < 1e-6 {
            Vec3::X
        } else {
            r.normalized()
        }
    }
    pub fn up(self) -> Vec3 {
        self.right().cross(self.forward()).normalized()
    }

    pub fn project(self, world: Vec3, width: f32, height: f32) -> Option<[f32; 3]> {
        self.vp.project_point(world, width, height)
    }

    pub fn ray_at(self, lx: f32, ly: f32, width: f32, height: f32) -> Ray {
        let nx = (lx / width.max(1.0)) * 2.0 - 1.0;
        let ny = 1.0 - (ly / height.max(1.0)) * 2.0;
        let half_tan = (self.fov_deg.to_radians() * 0.5).tan();
        let dir = (self.forward()
            + self.right() * (nx * self.aspect * half_tan)
            + self.up() * (ny * half_tan))
            .normalized();
        Ray {
            origin: self.eye,
            dir,
        }
    }
}

pub fn resolve_camera(
    scene: &StageScene,
    eval: &EvaluatedFrame,
    view_mode: ViewMode,
    active_cam_override: Option<&str>,
    aspect: f32,
) -> ViewportCamera {
    // Match Mat4::perspective_rh and the software viewport even on ultrawide displays.
    let aspect = aspect.max(1e-3);
    let (eye, target, fov_deg) = if view_mode == ViewMode::Camera {
        let cid = active_cam_override.or(scene.active_camera_id.as_deref());
        if let Some(cam) = eval.camera(cid) {
            (cam.eye, cam.target, cam.fov_deg)
        } else {
            (
                scene.director_view.eye(),
                Vec3::from_array(scene.director_view.target),
                scene.director_view.fov_deg,
            )
        }
    } else {
        (
            scene.director_view.eye(),
            Vec3::from_array(scene.director_view.target),
            scene.director_view.fov_deg,
        )
    };
    let view = Mat4::look_at_rh(eye, target, Vec3::Y);
    let proj = Mat4::perspective_rh(fov_deg.to_radians(), aspect, 0.08, 220.0);
    ViewportCamera {
        eye,
        target,
        fov_deg,
        aspect,
        vp: proj.mul_mat4(view),
    }
}

pub fn resolve_pip_camera(
    scene: &StageScene,
    eval: &EvaluatedFrame,
    active_cam_override: Option<&str>,
    aspect: f32,
) -> ViewportCamera {
    resolve_camera(scene, eval, ViewMode::Camera, active_cam_override, aspect)
}

pub fn ray_ground_hit(ray: Ray, ground_y: f32) -> Option<Vec3> {
    if ray.dir.y.abs() < 1e-4 {
        return None;
    }
    let t = (ground_y - ray.origin.y) / ray.dir.y;
    if !(0.05..=140.0).contains(&t) {
        return None;
    }
    let p = ray.origin + ray.dir * t;
    if p.x.abs() > 60.0 || p.z.abs() > 60.0 {
        return None;
    }
    Some(p)
}

pub fn pick_entity(scene: &StageScene, ui: &StageEditorState, ray: Ray) -> Option<String> {
    let eval = evaluate_frame(scene, ui.current_frame);
    let mut best_t = f32::MAX;
    let mut best_id: Option<String> = None;

    for a in &eval.actors {
        if !a.entity.visible {
            continue;
        }
        let pos = a.transform.pos();
        let h = a.entity.preset.height_m() * a.transform.scale[1].abs().max(0.2);
        let r = 0.36 * a.transform.scale[0].abs().max(0.2);
        let aabb = Aabb {
            min: Vec3::new(pos.x - r, pos.y, pos.z - r),
            max: Vec3::new(pos.x + r, pos.y + h, pos.z + r),
        };
        if let Some(t) = ray.intersect_aabb(aabb)
            && t < best_t
        {
            best_t = t;
            best_id = Some(a.entity.id.clone());
        }
    }

    for p in &eval.props {
        if !p.entity.visible {
            continue;
        }
        let pos = p.transform.pos();
        let hw = (p.entity.dimensions[0] * p.transform.scale[0].abs() * 0.5).max(0.15);
        let hh = (p.entity.dimensions[1] * p.transform.scale[1].abs()).max(0.15);
        let hd = (p.entity.dimensions[2] * p.transform.scale[2].abs() * 0.5).max(0.15);
        let aabb = Aabb {
            min: Vec3::new(pos.x - hw, pos.y, pos.z - hd),
            max: Vec3::new(pos.x + hw, pos.y + hh, pos.z + hd),
        };
        if let Some(t) = ray.intersect_aabb(aabb)
            && t < best_t
        {
            best_t = t;
            best_id = Some(p.entity.id.clone());
        }
    }

    if ui.view_mode != ViewMode::Camera && ui.show_cameras {
        for c in &eval.cameras {
            if !c.entity.visible {
                continue;
            }
            let v = Vec3::new(0.28, 0.28, 0.28);
            let aabb = Aabb {
                min: c.eye - v,
                max: c.eye + v,
            };
            if let Some(t) = ray.intersect_aabb(aabb)
                && t < best_t
            {
                best_t = t;
                best_id = Some(c.entity.id.clone());
            }
        }
    }

    best_id
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoAxis {
    X,
    Y,
    Z,
}

pub const IK_HANDLES: &[BoneId] = &[
    BoneId::Head,
    BoneId::Chest,
    BoneId::Hips,
    BoneId::LeftShoulder,
    BoneId::RightShoulder,
    BoneId::LeftLowerArm,
    BoneId::RightLowerArm,
    BoneId::LeftHand,
    BoneId::RightHand,
    BoneId::LeftLowerLeg,
    BoneId::RightLowerLeg,
    BoneId::LeftFoot,
    BoneId::RightFoot,
];

/// Test the displayed handle at the current animation frame. The rotation
/// gesture changes yaw and starts on any of the four visible rings.
pub(super) fn pick_handle(
    eval: &EvaluatedFrame,
    cam: ViewportCamera,
    ui: &StageEditorState,
    width: f32,
    height: f32,
    lx: f32,
    ly: f32,
) -> Option<GizmoAxis> {
    use super::gpu_lines::{GizmoGeometry, build_gizmo_geometry, eval_entity_origin};
    if ui.view_mode != ViewMode::Director3D || ui.is_pose_mode() {
        return None;
    }
    match ui.tool {
        GizmoTool::Move | GizmoTool::Select | GizmoTool::Scale => {
            let origin = eval_entity_origin(eval, ui.selected_entity.as_deref()?)?;
            pick_gizmo_axis(origin, cam, width, height, lx, ly)
        }
        GizmoTool::Rotate => {
            let mut geometry = GizmoGeometry::default();
            build_gizmo_geometry(eval, cam, ui, &mut geometry);
            let project = |v| cam.gizmo_vertex(v, width, height);
            for segment in geometry.lines.chunks_exact(14) {
                if let (Some([ax, ay]), Some([bx, by])) = (project(segment), project(&segment[7..]))
                    && point_to_segment_dist(lx, ly, ax, ay, bx, by) < 10.0
                {
                    return Some(GizmoAxis::Y);
                }
            }
            None
        }
        GizmoTool::PoseIk | GizmoTool::Trajectory => None,
    }
}

/// Screen-space hit test against the selected entity's 3D X/Y/Z gizmo shafts.
#[allow(clippy::too_many_arguments)]
pub fn pick_gizmo_axis(
    origin: Vec3,
    cam: ViewportCamera,
    width: f32,
    height: f32,
    lx: f32,
    ly: f32,
) -> Option<GizmoAxis> {
    let len = cam.gizmo_length(origin);
    let [ox, oy, od] = cam.project(origin, width, height)?;
    if !(0.0..=1.0).contains(&od) {
        return None;
    }
    let mut best_d = 14.0f32;
    let mut best_axis = None;
    for (axis, dir) in [
        (GizmoAxis::X, Vec3::X),
        (GizmoAxis::Y, Vec3::Y),
        (GizmoAxis::Z, Vec3::Z),
    ] {
        let Some([tx, ty, td]) = cam.project(origin + dir * len, width, height) else {
            continue;
        };
        if !(0.0..=1.0).contains(&td) {
            continue;
        }
        let d = point_to_segment_dist(lx, ly, ox, oy, tx, ty);
        if d < best_d {
            best_d = d;
            best_axis = Some(axis);
        }
    }
    best_axis
}

fn point_to_segment_dist(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let l2 = vx * vx + vy * vy;
    if l2 < 1.0 {
        return ((px - ax).powi(2) + (py - ay).powi(2)).sqrt();
    }
    let t = (((px - ax) * vx + (py - ay) * vy) / l2).clamp(0.12, 1.05);
    let cx = ax + vx * t;
    let cy = ay + vy * t;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

#[allow(clippy::too_many_arguments)]
pub fn pick_bone_handle(
    scene: &StageScene,
    frame: u32,
    actor_id: &str,
    cam: ViewportCamera,
    width: f32,
    height: f32,
    lx: f32,
    ly: f32,
    radius_px: f32,
) -> Option<BoneId> {
    let eval = evaluate_frame(scene, frame);
    let actor = eval.actors.iter().find(|a| a.entity.id == actor_id)?;
    let mut best_d = radius_px * radius_px;
    let mut hit = None;
    for &bone in IK_HANDLES {
        if let Some(&pos) = actor.skeleton.positions.get(&bone)
            && let Some([sx, sy, depth]) = cam.project(pos, width, height)
            && (0.0..=1.0).contains(&depth)
        {
            let d2 = (sx - lx) * (sx - lx) + (sy - ly) * (sy - ly);
            if d2 <= best_d {
                best_d = d2;
                hit = Some(bone);
            }
        }
    }
    hit
}

pub fn ray_camera_plane_hit(ray: Ray, cam: ViewportCamera, anchor: Vec3) -> Option<Vec3> {
    let n = cam.forward();
    let denom = ray.dir.dot(n);
    if denom.abs() < 1e-4 {
        return None;
    }
    let t = (anchor - ray.origin).dot(n) / denom;
    if !(0.05..=80.0).contains(&t) {
        return None;
    }
    Some(ray.origin + ray.dir * t)
}

pub fn entity_focus_point(scene: &StageScene, frame: u32, entity_id: &str) -> Option<Vec3> {
    let eval = evaluate_frame(scene, frame);
    if let Some(a) = eval.actors.iter().find(|a| a.entity.id == entity_id) {
        return Some(a.transform.pos() + Vec3::new(0.0, a.entity.preset.height_m() * 0.55, 0.0));
    }
    if let Some(p) = eval.props.iter().find(|p| p.entity.id == entity_id) {
        return Some(p.transform.pos() + Vec3::new(0.0, p.entity.dimensions[1] * 0.5, 0.0));
    }
    if let Some(c) = eval.cameras.iter().find(|c| c.entity.id == entity_id) {
        return Some(c.eye);
    }
    None
}
