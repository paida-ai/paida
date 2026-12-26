//! Procedural sculpted faceted mannequin, Jimeng geometric & furniture whitebox
//! catalog, and sleek studio cinema camera geometry shared by GPU & CPU renderers.
use crate::{
    glb::LoadedGlb,
    math::{Mat4, Quat, Vec3},
    rig::{BoneId, SkeletonWorld},
    scene::{ActorPreset, PropShape, StageScene},
    timeline::EvaluatedFrame,
};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

#[derive(Clone, Debug, Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub texture_rgba: Option<(u32, u32, Vec<u8>)>,
}

#[derive(Clone, Debug)]
pub struct RenderInstance {
    pub entity_id: String,
    pub pick_id: u32,
    pub model: Mat4,
    pub mesh: MeshData,
    pub is_actor: bool,
    pub is_camera: bool,
    pub highlight: bool,
}

#[derive(Clone, Debug)]
pub struct RenderScene {
    pub instances: Vec<RenderInstance>,
    pub id_to_entity: Vec<String>,
}

/// Fixed media-isolated palette for clay actors (index 0 = Jimeng `#7C7897`).
pub fn actor_clay_color(index: u8) -> [f32; 4] {
    match index % 6 {
        0 => [0.54, 0.52, 0.65, 1.0], // Jimeng signature lavender-slate (#7C7897 lifted)
        1 => [0.46, 0.60, 0.82, 1.0], // Studio cobalt clay
        2 => [0.44, 0.70, 0.65, 1.0], // Studio jade clay
        3 => [0.78, 0.58, 0.48, 1.0], // Warm terracotta clay
        4 => [0.78, 0.70, 0.48, 1.0], // Ochre clay
        _ => [0.68, 0.70, 0.75, 1.0], // Neutral studio clay
    }
}

pub fn actor_clay_hex(index: u8) -> &'static str {
    match index % 6 {
        0 => "#7C7897",
        1 => "#6E90C8",
        2 => "#63A89C",
        3 => "#C48E76",
        4 => "#C4AE76",
        _ => "#AEB2BC",
    }
}

pub fn prop_clay_color(index: u8, shape: PropShape) -> [f32; 4] {
    match shape {
        PropShape::Wall => [0.68, 0.70, 0.73, 1.0],
        PropShape::Door => [0.62, 0.50, 0.40, 1.0],
        PropShape::Window => [0.56, 0.74, 0.86, 0.85],
        PropShape::Desk => [0.64, 0.52, 0.40, 1.0],
        PropShape::Chair => [0.54, 0.57, 0.62, 1.0],
        PropShape::Box
        | PropShape::Cuboid
        | PropShape::Cylinder
        | PropShape::Sphere
        | PropShape::Cone
        | PropShape::Pyramid
        | PropShape::Torus
        | PropShape::Capsule
        | PropShape::Plane
        | PropShape::Disc
        | PropShape::Arch => match index % 6 {
            0 => [0.84, 0.85, 0.87, 1.0],
            1 => [0.70, 0.73, 0.78, 1.0],
            2 => [0.76, 0.69, 0.60, 1.0],
            3 => [0.60, 0.72, 0.70, 1.0],
            4 => [0.76, 0.66, 0.72, 1.0],
            _ => [0.62, 0.60, 0.72, 1.0],
        },
        _ => [0.76, 0.77, 0.79, 1.0],
    }
}

fn basis_from_axis(up: Vec3) -> (Vec3, Vec3) {
    let ref_v = if up.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let side = up.cross(ref_v).normalized();
    let fwd = side.cross(up).normalized();
    (side, fwd)
}

impl MeshData {
    pub fn push_box(&mut self, center: Vec3, size: Vec3, color: [f32; 4]) {
        self.push_box_transformed(Mat4::from_trs(center, Quat::IDENTITY, size), color);
    }

    pub fn push_box_transformed(&mut self, m: Mat4, color: [f32; 4]) {
        const FACES: [([f32; 3], [[f32; 3]; 4]); 6] = [
            (
                [0., 0., 1.],
                [
                    [-0.5, -0.5, 0.5],
                    [0.5, -0.5, 0.5],
                    [0.5, 0.5, 0.5],
                    [-0.5, 0.5, 0.5],
                ],
            ),
            (
                [0., 0., -1.],
                [
                    [0.5, -0.5, -0.5],
                    [-0.5, -0.5, -0.5],
                    [-0.5, 0.5, -0.5],
                    [0.5, 0.5, -0.5],
                ],
            ),
            (
                [1., 0., 0.],
                [
                    [0.5, -0.5, 0.5],
                    [0.5, -0.5, -0.5],
                    [0.5, 0.5, -0.5],
                    [0.5, 0.5, 0.5],
                ],
            ),
            (
                [-1., 0., 0.],
                [
                    [-0.5, -0.5, -0.5],
                    [-0.5, -0.5, 0.5],
                    [-0.5, 0.5, 0.5],
                    [-0.5, 0.5, -0.5],
                ],
            ),
            (
                [0., 1., 0.],
                [
                    [-0.5, 0.5, 0.5],
                    [0.5, 0.5, 0.5],
                    [0.5, 0.5, -0.5],
                    [-0.5, 0.5, -0.5],
                ],
            ),
            (
                [0., -1., 0.],
                [
                    [-0.5, -0.5, -0.5],
                    [0.5, -0.5, -0.5],
                    [0.5, -0.5, 0.5],
                    [-0.5, -0.5, 0.5],
                ],
            ),
        ];
        const UVS: [[f32; 2]; 4] = [[0., 1.], [1., 1.], [1., 0.], [0., 0.]];
        for (n, corners) in FACES {
            let base = self.vertices.len() as u32;
            let wn = m.transform_dir(Vec3::from_array(n)).normalized().to_array();
            for (c, uv) in corners.into_iter().zip(UVS) {
                let wp = m.transform_point(Vec3::from_array(c)).to_array();
                self.vertices.push(Vertex {
                    pos: wp,
                    normal: wn,
                    uv,
                    color,
                });
            }
            self.indices
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    pub fn push_sphere(
        &mut self,
        center: Vec3,
        radii: Vec3,
        color: [f32; 4],
        segs: u32,
        rings: u32,
    ) {
        let segs = segs.min(24);
        let rings = rings.min(24);
        let mut sc_theta = [(0.0f32, 1.0f32); 25];
        for s in 0..=segs {
            let u = s as f32 / segs as f32;
            sc_theta[s as usize] = (u * std::f32::consts::TAU).sin_cos();
        }
        let base = self.vertices.len() as u32;
        self.vertices.reserve(((rings + 1) * (segs + 1)) as usize);
        self.indices.reserve((rings * segs * 6) as usize);
        let inv_rings = 1.0 / rings as f32;
        let inv_segs = 1.0 / segs as f32;
        for r in 0..=rings {
            let v = r as f32 * inv_rings;
            let (sp, cp) = (v * std::f32::consts::PI).sin_cos();
            let py = center.y + cp * radii.y;
            for s in 0..=segs {
                let u = s as f32 * inv_segs;
                let (st, ct) = sc_theta[s as usize];
                let nx = sp * ct;
                let nz = sp * st;
                self.vertices.push(Vertex {
                    pos: [center.x + nx * radii.x, py, center.z + nz * radii.z],
                    normal: [nx, cp, nz],
                    uv: [u, v],
                    color,
                });
            }
        }
        let stride = segs + 1;
        for r in 0..rings {
            for s in 0..segs {
                let a = base + r * stride + s;
                let b = a + stride;
                self.indices
                    .extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
            }
        }
    }

    /// Flat-shaded faceted elliptical frustum with outward CCW caps — creates
    /// Jimeng's crisp sculptural armor-plate shading planes on torso and limbs.
    #[allow(clippy::too_many_arguments)]
    pub fn push_faceted_frustum(
        &mut self,
        a: Vec3,
        b: Vec3,
        rx_a: f32,
        rz_a: f32,
        rx_b: f32,
        rz_b: f32,
        ref_dir: Option<Vec3>,
        color: [f32; 4],
        segs: u32,
    ) {
        let axis = b - a;
        let len = axis.length();
        if len < 1e-4 {
            return;
        }
        let up = axis / len;
        let (side, fwd) = match ref_dir {
            Some(rd) => {
                let s = up.cross(rd);
                if s.length_sq() < 1e-5 {
                    basis_from_axis(up)
                } else {
                    let s = s.normalized();
                    (s, s.cross(up).normalized())
                }
            }
            None => basis_from_axis(up),
        };
        let ring = |center: Vec3, rx: f32, rz: f32, i: u32| -> Vec3 {
            let ang = ((i % segs) as f32 + 0.5) / segs as f32 * std::f32::consts::TAU;
            let (sn, cs) = ang.sin_cos();
            center + side * (cs * rx) + fwd * (sn * rz)
        };
        for i in 0..segs {
            let p00 = ring(a, rx_a, rz_a, i);
            let p10 = ring(a, rx_a, rz_a, i + 1);
            let p01 = ring(b, rx_b, rz_b, i);
            let p11 = ring(b, rx_b, rz_b, i + 1);
            let n = (p10 - p00).cross(p01 - p00).normalized().to_array();
            let base = self.vertices.len() as u32;
            for p in [p00, p10, p01, p11] {
                self.vertices.push(Vertex {
                    pos: p.to_array(),
                    normal: n,
                    uv: [0.5, 0.5],
                    color,
                });
            }
            self.indices.extend_from_slice(&[
                base,
                base + 1,
                base + 2,
                base + 2,
                base + 1,
                base + 3,
            ]);

            // Top cap (+up) & bottom cap (-up)
            if rx_b.max(rz_b) > 1e-4 {
                let tb = self.vertices.len() as u32;
                let tn = up.to_array();
                for p in [b, p11, p01] {
                    self.vertices.push(Vertex {
                        pos: p.to_array(),
                        normal: tn,
                        uv: [0.5, 0.5],
                        color,
                    });
                }
                self.indices.extend_from_slice(&[tb, tb + 1, tb + 2]);
            }
            if rx_a.max(rz_a) > 1e-4 {
                let bb = self.vertices.len() as u32;
                let bn = (-up).to_array();
                for p in [a, p00, p10] {
                    self.vertices.push(Vertex {
                        pos: p.to_array(),
                        normal: bn,
                        uv: [0.5, 0.5],
                        color,
                    });
                }
                self.indices.extend_from_slice(&[bb, bb + 1, bb + 2]);
            }
        }
    }

    /// Smooth-shaded anatomical elliptical frustum (smooth radial normals + subtle
    /// rounded end-dome blending) for Jimeng's sculpted studio artist mannequin.
    #[allow(clippy::too_many_arguments)]
    pub fn push_smooth_frustum(
        &mut self,
        a: Vec3,
        b: Vec3,
        rx_a: f32,
        rz_a: f32,
        rx_b: f32,
        rz_b: f32,
        ref_dir: Option<Vec3>,
        color: [f32; 4],
        segs: u32,
    ) {
        let axis = b - a;
        let len = axis.length();
        if len < 1e-4 {
            return;
        }
        let up = axis / len;
        let (side, fwd) = match ref_dir {
            Some(rd) => {
                let s = up.cross(rd);
                if s.length_sq() < 1e-5 {
                    basis_from_axis(up)
                } else {
                    let s = s.normalized();
                    (s, s.cross(up).normalized())
                }
            }
            None => basis_from_axis(up),
        };
        let segs = segs.min(24);
        let mut sc = [(0.0f32, 1.0f32); 25];
        for i in 0..=segs {
            let u = i as f32 / segs as f32;
            sc[i as usize] = (u * std::f32::consts::TAU).sin_cos();
        }
        let slope = ((rx_a - rx_b) / len).clamp(-0.6, 0.6);
        let base = self.vertices.len() as u32;
        for i in 0..=segs {
            let u = i as f32 / segs as f32;
            let (sn, cs) = sc[i as usize];
            let dir_n = (side * cs + fwd * sn + up * slope).normalized();
            let pa = a + side * (cs * rx_a) + fwd * (sn * rz_a);
            let pb = b + side * (cs * rx_b) + fwd * (sn * rz_b);
            self.vertices.push(Vertex {
                pos: pa.to_array(),
                normal: dir_n.to_array(),
                uv: [u, 1.0],
                color,
            });
            self.vertices.push(Vertex {
                pos: pb.to_array(),
                normal: dir_n.to_array(),
                uv: [u, 0.0],
                color,
            });
        }
        for i in 0..segs {
            let k = base + i * 2;
            self.indices
                .extend_from_slice(&[k, k + 2, k + 1, k + 1, k + 2, k + 3]);
        }
        // Smooth rounded dome caps reusing precomputed (sin, cos) ring
        let dome_b = b + up * (rx_b.min(rz_b) * 0.28);
        let cb = self.vertices.len() as u32;
        self.vertices.push(Vertex {
            pos: dome_b.to_array(),
            normal: up.to_array(),
            uv: [0.5, 0.5],
            color,
        });
        for i in 0..=segs {
            let (sn, cs) = sc[i as usize];
            let pb = b + side * (cs * rx_b) + fwd * (sn * rz_b);
            let nb = (side * cs + fwd * sn + up * 0.55).normalized();
            self.vertices.push(Vertex {
                pos: pb.to_array(),
                normal: nb.to_array(),
                uv: [0.5, 0.5],
                color,
            });
        }
        for i in 0..segs {
            self.indices
                .extend_from_slice(&[cb, cb + 2 + i, cb + 1 + i]);
        }
        let dome_a = a - up * (rx_a.min(rz_a) * 0.28);
        let ca = self.vertices.len() as u32;
        self.vertices.push(Vertex {
            pos: dome_a.to_array(),
            normal: (-up).to_array(),
            uv: [0.5, 0.5],
            color,
        });
        for i in 0..=segs {
            let (sn, cs) = sc[i as usize];
            let pa = a + side * (cs * rx_a) + fwd * (sn * rz_a);
            let na = (side * cs + fwd * sn - up * 0.55).normalized();
            self.vertices.push(Vertex {
                pos: pa.to_array(),
                normal: na.to_array(),
                uv: [0.5, 0.5],
                color,
            });
        }
        for i in 0..segs {
            self.indices
                .extend_from_slice(&[ca, ca + 1 + i, ca + 2 + i]);
        }
    }

    pub fn push_cylinder(
        &mut self,
        a: Vec3,
        b: Vec3,
        r_a: f32,
        r_b: f32,
        color: [f32; 4],
        segs: u32,
    ) {
        let axis = b - a;
        let len = axis.length();
        if len < 1e-4 {
            return;
        }
        let up = axis / len;
        let (side, fwd) = basis_from_axis(up);
        let base = self.vertices.len() as u32;
        for i in 0..=segs {
            let u = i as f32 / segs as f32;
            let (s, c) = (u * std::f32::consts::TAU).sin_cos();
            let dir = (side * c + fwd * s).normalized();
            let pa = a + dir * r_a;
            let pb = b + dir * r_b;
            self.vertices.push(Vertex {
                pos: pa.to_array(),
                normal: dir.to_array(),
                uv: [u, 1.0],
                color,
            });
            self.vertices.push(Vertex {
                pos: pb.to_array(),
                normal: dir.to_array(),
                uv: [u, 0.0],
                color,
            });
        }
        for i in 0..segs {
            let k = base + i * 2;
            self.indices
                .extend_from_slice(&[k, k + 2, k + 1, k + 1, k + 2, k + 3]);
        }
        // Solid end caps
        if r_b > 1e-4 {
            let cb = self.vertices.len() as u32;
            self.vertices.push(Vertex {
                pos: b.to_array(),
                normal: up.to_array(),
                uv: [0.5, 0.5],
                color,
            });
            for i in 0..=segs {
                let u = i as f32 / segs as f32;
                let (s, c) = (u * std::f32::consts::TAU).sin_cos();
                let p = b + (side * c + fwd * s) * r_b;
                self.vertices.push(Vertex {
                    pos: p.to_array(),
                    normal: up.to_array(),
                    uv: [0.5, 0.5],
                    color,
                });
            }
            for i in 0..segs {
                self.indices
                    .extend_from_slice(&[cb, cb + 2 + i, cb + 1 + i]);
            }
        }
        if r_a > 1e-4 {
            let cb = self.vertices.len() as u32;
            self.vertices.push(Vertex {
                pos: a.to_array(),
                normal: (-up).to_array(),
                uv: [0.5, 0.5],
                color,
            });
            for i in 0..=segs {
                let u = i as f32 / segs as f32;
                let (s, c) = (u * std::f32::consts::TAU).sin_cos();
                let p = a + (side * c + fwd * s) * r_a;
                self.vertices.push(Vertex {
                    pos: p.to_array(),
                    normal: (-up).to_array(),
                    uv: [0.5, 0.5],
                    color,
                });
            }
            for i in 0..segs {
                self.indices
                    .extend_from_slice(&[cb, cb + 1 + i, cb + 2 + i]);
            }
        }
    }

    pub fn push_torus(
        &mut self,
        center: Vec3,
        major_r: f32,
        minor_r: f32,
        arc_rad: f32,
        vertical: bool,
        color: [f32; 4],
        segs: u32,
        tube_segs: u32,
    ) {
        let base = self.vertices.len() as u32;
        for i in 0..=segs {
            let u = i as f32 / segs as f32;
            let th = u * arc_rad;
            let (st, ct) = th.sin_cos();
            let ring_c = if vertical {
                center + Vec3::new(ct * major_r, st * major_r, 0.0)
            } else {
                center + Vec3::new(ct * major_r, 0.0, st * major_r)
            };
            let radial = if vertical {
                Vec3::new(ct, st, 0.0)
            } else {
                Vec3::new(ct, 0.0, st)
            };
            let ortho = if vertical { Vec3::Z } else { Vec3::Y };
            for j in 0..=tube_segs {
                let v = j as f32 / tube_segs as f32;
                let ph = v * std::f32::consts::TAU;
                let (sp, cp) = ph.sin_cos();
                let n = (radial * cp + ortho * sp).normalized();
                let p = ring_c + n * minor_r;
                self.vertices.push(Vertex {
                    pos: p.to_array(),
                    normal: n.to_array(),
                    uv: [u, v],
                    color,
                });
            }
        }
        let stride = tube_segs + 1;
        for i in 0..segs {
            for j in 0..tube_segs {
                let a = base + i * stride + j;
                let b = a + stride;
                if vertical {
                    self.indices
                        .extend_from_slice(&[a, a + 1, b, a + 1, b + 1, b]);
                } else {
                    self.indices
                        .extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
                }
            }
        }
    }

    pub fn push_shadow_disc(&mut self, center: Vec3, rx: f32, rz: f32, color: [f32; 4], segs: u32) {
        let base = self.vertices.len() as u32;
        self.vertices.push(Vertex {
            pos: center.to_array(),
            normal: [0.0, 1.0, 0.0],
            uv: [0.5, 0.5],
            color,
        });
        for i in 0..=segs {
            let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
            let (sa, ca) = a.sin_cos();
            let p = Vec3::new(center.x + ca * rx, center.y, center.z + sa * rz);
            self.vertices.push(Vertex {
                pos: p.to_array(),
                normal: [0.0, 1.0, 0.0],
                uv: [0.5 + ca * 0.5, 0.5 + sa * 0.5],
                color: [color[0], color[1], color[2], color[3] * 0.16],
            });
        }
        for i in 0..segs {
            self.indices
                .extend_from_slice(&[base, base + 1 + i, base + 2 + i]);
        }
    }
}

mod mannequin;
pub use crate::mesh_props::build_prop_mesh;
pub use mannequin::{build_mannequin_mesh, build_mannequin_mesh_lod};

/// Sleek matte charcoal cinema camera silhouette matching Jimeng's studio viewport.
pub fn build_camera_gizmo_mesh(accent: [f32; 4]) -> MeshData {
    let mut m = MeshData::default();
    let body = [0.22, 0.24, 0.28, 1.0];
    let trim = [0.34, 0.37, 0.42, 1.0];
    let hood = [0.14, 0.16, 0.19, 1.0];
    m.push_box(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.15, 0.10, 0.19), body);
    m.push_box(
        Vec3::new(0.0, 0.072, -0.01),
        Vec3::new(0.045, 0.022, 0.12),
        trim,
    );
    m.push_cylinder(
        Vec3::new(0.0, 0.0, -0.095),
        Vec3::new(0.0, 0.0, -0.18),
        0.036,
        0.044,
        hood,
        12,
    );
    m.push_cylinder(
        Vec3::new(0.0, 0.0, -0.175),
        Vec3::new(0.0, 0.0, -0.205),
        0.046,
        0.058,
        accent,
        12,
    );
    m
}

pub fn build_render_scene(
    scene: &StageScene,
    eval: &EvaluatedFrame,
    models: &HashMap<PathBuf, LoadedGlb>,
    selected_id: Option<&str>,
    include_cameras: bool,
) -> RenderScene {
    build_render_scene_lod(scene, eval, models, selected_id, include_cameras, false)
}

pub fn build_render_scene_lod(
    scene: &StageScene,
    eval: &EvaluatedFrame,
    models: &HashMap<PathBuf, LoadedGlb>,
    selected_id: Option<&str>,
    include_cameras: bool,
    low_lod: bool,
) -> RenderScene {
    let cap = eval.actors.len()
        + eval.props.len()
        + if include_cameras {
            eval.cameras.len() + 2
        } else {
            1
        };
    let mut instances = Vec::with_capacity(cap);
    let mut id_to_entity = Vec::with_capacity(cap);
    id_to_entity.push(String::new()); // 0 = empty background

    let gy = scene.environment.ground_height;
    let key_dir = scene.environment.key_light.direction();
    let shadow_shift = Vec3::new(-key_dir.x * 0.34, 0.0, -key_dir.z * 0.34);

    // Soft studio ground contact shadows (controlled by `shadows_enabled`)
    if scene.environment.ground_visible
        && scene.environment.shadows_enabled
        && scene.environment.key_light.enabled
    {
        let mut shadows = MeshData::default();
        let sc = [0.02, 0.02, 0.03, 0.52];
        for a in &eval.actors {
            if !a.entity.visible {
                continue;
            }
            let p = a.transform.pos();
            let rad = 0.36 * a.transform.scale[0].abs().max(0.4);
            shadows.push_shadow_disc(
                Vec3::new(
                    p.x + shadow_shift.x * 0.45,
                    gy + 0.004,
                    p.z + shadow_shift.z * 0.45,
                ),
                rad * 1.12,
                rad * 0.85,
                sc,
                16,
            );
            shadows.push_shadow_disc(
                Vec3::new(
                    p.x + shadow_shift.x * 1.15,
                    gy + 0.003,
                    p.z + shadow_shift.z * 1.15,
                ),
                rad * 0.92,
                rad * 1.55,
                [0.02, 0.02, 0.03, 0.30],
                16,
            );
        }
        for p in &eval.props {
            if !p.entity.visible {
                continue;
            }
            let pos = p.transform.pos();
            let rx = (p.entity.dimensions[0] * p.transform.scale[0].abs() * 0.54).max(0.18);
            let rz = (p.entity.dimensions[2] * p.transform.scale[2].abs() * 0.54).max(0.18);
            shadows.push_shadow_disc(
                Vec3::new(
                    pos.x + shadow_shift.x * 0.6,
                    gy + 0.003,
                    pos.z + shadow_shift.z * 0.6,
                ),
                rx,
                rz,
                [0.02, 0.02, 0.03, 0.40],
                18,
            );
        }
        if !shadows.vertices.is_empty() {
            instances.push(RenderInstance {
                entity_id: "__shadows__".into(),
                pick_id: 0,
                model: Mat4::IDENTITY,
                mesh: shadows,
                is_actor: false,
                is_camera: false,
                highlight: false,
            });
        }
    }

    for actor in &eval.actors {
        if !actor.entity.visible {
            continue;
        }
        let pick_id = id_to_entity.len() as u32;
        id_to_entity.push(actor.entity.id.clone());
        let mut color = actor_clay_color(actor.entity.color_index);
        color[3] = actor.entity.opacity.clamp(0.1, 1.0);
        let (mesh, model) = if let Some(path) = &actor.entity.model_asset
            && let Some(glb) = models.get(path)
        {
            (glb.mesh.clone(), actor.transform.matrix())
        } else {
            (
                build_mannequin_mesh_lod(&actor.skeleton, actor.entity.preset, color, low_lod),
                Mat4::IDENTITY,
            )
        };
        instances.push(RenderInstance {
            entity_id: actor.entity.id.clone(),
            pick_id,
            model,
            mesh,
            is_actor: true,
            is_camera: false,
            highlight: selected_id == Some(actor.entity.id.as_str()),
        });
    }

    for prop in &eval.props {
        if !prop.entity.visible {
            continue;
        }
        let pick_id = id_to_entity.len() as u32;
        id_to_entity.push(prop.entity.id.clone());
        let mut color = prop_clay_color(prop.entity.color_index, prop.entity.shape);
        color[3] *= prop.entity.opacity.clamp(0.1, 1.0);
        let mesh = if let Some(path) = &prop.entity.model_asset
            && let Some(glb) = models.get(path)
        {
            glb.mesh.clone()
        } else {
            build_prop_mesh(prop.entity.shape, prop.entity.dimensions, color)
        };
        instances.push(RenderInstance {
            entity_id: prop.entity.id.clone(),
            pick_id,
            model: prop.transform.matrix(),
            mesh,
            is_actor: false,
            is_camera: false,
            highlight: selected_id == Some(prop.entity.id.as_str()),
        });
    }

    if include_cameras {
        for cam in &eval.cameras {
            if !cam.entity.visible {
                continue;
            }
            let pick_id = id_to_entity.len() as u32;
            id_to_entity.push(cam.entity.id.clone());
            let dir = (cam.target - cam.eye).normalized();
            let yaw = (-dir.x).atan2(-dir.z);
            let pitch = dir.y.clamp(-0.99, 0.99).asin();
            let rot =
                Quat::from_euler_deg([pitch.to_degrees(), yaw.to_degrees(), cam.entity.roll_deg]);
            let active = eval.active_camera_id.as_deref() == Some(cam.entity.id.as_str());
            let selected = selected_id == Some(cam.entity.id.as_str());
            let accent = if active || selected {
                [0.24, 0.78, 0.96, 1.0]
            } else {
                [0.44, 0.47, 0.52, 1.0]
            };
            instances.push(RenderInstance {
                entity_id: cam.entity.id.clone(),
                pick_id,
                model: Mat4::from_trs(cam.eye, rot, Vec3::ONE),
                mesh: build_camera_gizmo_mesh(accent),
                is_actor: false,
                is_camera: true,
                highlight: selected,
            });
            if selected {
                // Jimeng glowing red LookAt Target (`注视点`) sphere
                let mut target_mesh = MeshData::default();
                target_mesh.push_sphere(
                    cam.target,
                    Vec3::new(0.068, 0.068, 0.068),
                    [0.95, 0.25, 0.25, 1.0],
                    10,
                    8,
                );
                instances.push(RenderInstance {
                    entity_id: format!("__target__:{}", cam.entity.id),
                    pick_id: 0,
                    model: Mat4::IDENTITY,
                    mesh: target_mesh,
                    is_actor: false,
                    is_camera: false,
                    highlight: true,
                });
            }
        }
    }

    RenderScene {
        instances,
        id_to_entity,
    }
}
