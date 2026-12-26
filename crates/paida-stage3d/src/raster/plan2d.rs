//! 2D top-down orthographic plan view projection for precision blocking,
//! real-scale calibration callouts, camera frustum cones, and drag-to-place.
use crate::{
    scene::{GeometrySource, StageScene},
    timeline::evaluate_frame,
};

#[derive(Clone, Debug)]
pub enum Plan2dItem {
    Actor {
        id: String,
        name: String,
        x: f32,
        z: f32,
        yaw_deg: f32,
        color_index: u8,
    },
    Prop {
        id: String,
        name: String,
        x: f32,
        z: f32,
        w: f32,
        d: f32,
        yaw_deg: f32,
        measured: bool,
        has_material: bool,
    },
    Camera {
        id: String,
        name: String,
        x: f32,
        z: f32,
        tx: f32,
        tz: f32,
        fov_deg: f32,
        active: bool,
    },
    Measurement {
        id: String,
        label: String,
        x0: f32,
        z0: f32,
        x1: f32,
        z1: f32,
        distance_m: f32,
        measured: bool,
    },
    Trajectory {
        id: String,
        points: Vec<[f32; 2]>,
    },
}

#[derive(Clone, Debug)]
pub struct Plan2dLayout {
    pub room_size: Option<[f32; 2]>,
    pub center: [f32; 2],
    pub meters_per_span: f32,
    pub items: Vec<Plan2dItem>,
}

impl Plan2dLayout {
    pub fn world_to_screen(&self, x: f32, z: f32, w: f32, h: f32) -> [f32; 2] {
        let scale = w.min(h) / self.meters_per_span.max(1.0);
        [
            w * 0.5 + (x - self.center[0]) * scale,
            h * 0.5 + (z - self.center[1]) * scale,
        ]
    }

    pub fn screen_to_world(&self, sx: f32, sy: f32, w: f32, h: f32) -> [f32; 2] {
        let scale = w.min(h) / self.meters_per_span.max(1.0);
        [
            self.center[0] + (sx - w * 0.5) / scale,
            self.center[1] + (sy - h * 0.5) / scale,
        ]
    }
}

pub fn build_plan2d(scene: &StageScene, frame: u32) -> Plan2dLayout {
    let eval = evaluate_frame(scene, frame);
    let mut min_x = -4.0f32;
    let mut max_x = 4.0f32;
    let mut min_z = -4.0f32;
    let mut max_z = 4.0f32;

    let room_size = scene.calibration.room.as_ref().map(|r| {
        min_x = min_x.min(-r.width_m * 0.5 - 0.8);
        max_x = max_x.max(r.width_m * 0.5 + 0.8);
        min_z = min_z.min(-r.depth_m * 0.5 - 0.8);
        max_z = max_z.max(r.depth_m * 0.5 + 0.8);
        [r.width_m, r.depth_m]
    });

    let mut items = Vec::new();
    for p in &eval.props {
        if !p.entity.visible {
            continue;
        }
        let x = p.transform.position[0];
        let z = p.transform.position[2];
        let w = p.entity.dimensions[0] * p.transform.scale[0];
        let d = p.entity.dimensions[2] * p.transform.scale[2];
        min_x = min_x.min(x - w);
        max_x = max_x.max(x + w);
        min_z = min_z.min(z - d);
        max_z = max_z.max(z + d);
        items.push(Plan2dItem::Prop {
            id: p.entity.id.clone(),
            name: p.entity.name.clone(),
            x,
            z,
            w,
            d,
            yaw_deg: p.transform.rotation_deg[1],
            measured: p.entity.source == GeometrySource::Measured,
            has_material: p.entity.material_node.is_some() || p.entity.material_label.is_some(),
        });
    }
    for a in &eval.actors {
        if !a.entity.visible {
            continue;
        }
        let x = a.transform.position[0];
        let z = a.transform.position[2];
        min_x = min_x.min(x - 1.0);
        max_x = max_x.max(x + 1.0);
        min_z = min_z.min(z - 1.0);
        max_z = max_z.max(z + 1.0);
        items.push(Plan2dItem::Actor {
            id: a.entity.id.clone(),
            name: a.entity.name.clone(),
            x,
            z,
            yaw_deg: a.transform.rotation_deg[1],
            color_index: a.entity.color_index,
        });
    }
    for c in &eval.cameras {
        if !c.entity.visible {
            continue;
        }
        min_x = min_x.min(c.eye.x - 1.0);
        max_x = max_x.max(c.eye.x + 1.0);
        min_z = min_z.min(c.eye.z - 1.0);
        max_z = max_z.max(c.eye.z + 1.0);
        items.push(Plan2dItem::Camera {
            id: c.entity.id.clone(),
            name: c.entity.name.clone(),
            x: c.eye.x,
            z: c.eye.z,
            tx: c.target.x,
            tz: c.target.z,
            fov_deg: c.fov_deg,
            active: eval.active_camera_id.as_deref() == Some(c.entity.id.as_str()),
        });
    }
    for m in &scene.calibration.measurements {
        items.push(Plan2dItem::Measurement {
            id: m.id.clone(),
            label: m.label.clone(),
            x0: m.from[0],
            z0: m.from[2],
            x1: m.to[0],
            z1: m.to[2],
            distance_m: m.distance_m,
            measured: m.source == GeometrySource::Measured,
        });
    }
    for path in &scene.trajectories {
        items.push(Plan2dItem::Trajectory {
            id: path.id.clone(),
            points: path.points.iter().map(|p| [p[0], p[2]]).collect(),
        });
    }

    Plan2dLayout {
        room_size,
        center: [(min_x + max_x) * 0.5, (min_z + max_z) * 0.5],
        meters_per_span: (max_x - min_x).max(max_z - min_z).max(6.0) * 1.15,
        items,
    }
}
