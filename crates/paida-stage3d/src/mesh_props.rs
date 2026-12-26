//! Parametric geometric & blocking-prop mesh builders (Jimeng geometric solids +
//! furniture, architecture, nature, and street vehicles) split from `mesh.rs`.
use crate::{math::Vec3, mesh::MeshData, scene::PropShape};

pub fn build_prop_mesh(shape: PropShape, dims: [f32; 3], color: [f32; 4]) -> MeshData {
    let mut m = MeshData::default();
    let [w, h, d] = dims;
    let dark = [color[0] * 0.74, color[1] * 0.74, color[2] * 0.74, color[3]];
    match shape {
        PropShape::Box
        | PropShape::Cuboid
        | PropShape::Wall
        | PropShape::Plane
        | PropShape::GlbModel => {
            m.push_box(Vec3::new(0.0, h * 0.5, 0.0), Vec3::new(w, h, d), color);
        }
        PropShape::Cylinder | PropShape::Disc => {
            m.push_cylinder(
                Vec3::ZERO,
                Vec3::new(0.0, h, 0.0),
                w * 0.5,
                w * 0.5,
                color,
                20,
            );
        }
        PropShape::Sphere => {
            m.push_sphere(
                Vec3::new(0.0, h * 0.5, 0.0),
                Vec3::new(w * 0.5, h * 0.5, d * 0.5),
                color,
                18,
                12,
            );
        }
        PropShape::Cone => {
            m.push_cylinder(
                Vec3::ZERO,
                Vec3::new(0.0, h, 0.0),
                w * 0.5,
                0.002,
                color,
                20,
            );
        }
        PropShape::Pyramid => {
            m.push_faceted_frustum(
                Vec3::ZERO,
                Vec3::new(0.0, h, 0.0),
                w * 0.56,
                d * 0.56,
                0.003,
                0.003,
                Some(Vec3::Z),
                color,
                4,
            );
        }
        PropShape::Torus => {
            let minor = (h * 0.45).clamp(0.05, w * 0.28);
            let major = (w * 0.5 - minor).max(minor * 1.4);
            m.push_torus(
                Vec3::new(0.0, minor, 0.0),
                major,
                minor,
                std::f32::consts::TAU,
                false,
                color,
                24,
                12,
            );
        }
        PropShape::Capsule => {
            let r = (w.min(d) * 0.5).min(h * 0.42);
            let y0 = r;
            let y1 = (h - r).max(r + 0.02);
            m.push_cylinder(
                Vec3::new(0.0, y0, 0.0),
                Vec3::new(0.0, y1, 0.0),
                r,
                r,
                color,
                16,
            );
            m.push_sphere(Vec3::new(0.0, y0, 0.0), Vec3::new(r, r, r), color, 14, 8);
            m.push_sphere(Vec3::new(0.0, y1, 0.0), Vec3::new(r, r, r), color, 14, 8);
        }
        PropShape::Arch => {
            let minor = (d * 0.42).clamp(0.06, w * 0.16);
            let major = (w * 0.5 - minor).max(minor * 1.6);
            let lift = (h - major - minor).max(0.0);
            m.push_torus(
                Vec3::new(0.0, lift, 0.0),
                major,
                minor,
                std::f32::consts::PI,
                true,
                color,
                18,
                10,
            );
            if lift > 0.02 {
                m.push_cylinder(
                    Vec3::new(-major, 0.0, 0.0),
                    Vec3::new(-major, lift, 0.0),
                    minor,
                    minor,
                    color,
                    10,
                );
                m.push_cylinder(
                    Vec3::new(major, 0.0, 0.0),
                    Vec3::new(major, lift, 0.0),
                    minor,
                    minor,
                    color,
                    10,
                );
            }
        }
        PropShape::Door => {
            m.push_box(
                Vec3::new(0.0, h * 0.5, 0.0),
                Vec3::new(w, h, d * 0.6),
                color,
            );
            m.push_box(
                Vec3::new(-w * 0.5 + 0.04, h * 0.5, 0.0),
                Vec3::new(0.08, h, d),
                dark,
            );
            m.push_box(
                Vec3::new(w * 0.5 - 0.04, h * 0.5, 0.0),
                Vec3::new(0.08, h, d),
                dark,
            );
            m.push_box(Vec3::new(0.0, h - 0.04, 0.0), Vec3::new(w, 0.08, d), dark);
            m.push_sphere(
                Vec3::new(w * 0.36, h * 0.48, d * 0.45),
                Vec3::new(0.035, 0.035, 0.035),
                [0.88, 0.82, 0.65, color[3]],
                8,
                6,
            );
        }
        PropShape::Window => {
            let frame = [0.46, 0.49, 0.54, color[3]];
            m.push_box(
                Vec3::new(0.0, h * 0.5, 0.0),
                Vec3::new(w - 0.12, h - 0.12, d * 0.3),
                color,
            );
            m.push_box(Vec3::new(0.0, 0.04, 0.0), Vec3::new(w, 0.08, d), frame);
            m.push_box(Vec3::new(0.0, h - 0.04, 0.0), Vec3::new(w, 0.08, d), frame);
            m.push_box(
                Vec3::new(-w * 0.5 + 0.04, h * 0.5, 0.0),
                Vec3::new(0.08, h, d),
                frame,
            );
            m.push_box(
                Vec3::new(w * 0.5 - 0.04, h * 0.5, 0.0),
                Vec3::new(0.08, h, d),
                frame,
            );
            m.push_box(
                Vec3::new(0.0, h * 0.5, 0.0),
                Vec3::new(0.05, h, d * 0.8),
                frame,
            );
        }
        PropShape::Desk => {
            let top_h = (h * 0.08).clamp(0.035, 0.08);
            let leg_w = (w.min(d) * 0.07).clamp(0.04, 0.08);
            m.push_box(
                Vec3::new(0.0, h - top_h * 0.5, 0.0),
                Vec3::new(w, top_h, d),
                color,
            );
            for sx in [-1.0, 1.0] {
                for sz in [-1.0, 1.0] {
                    m.push_box(
                        Vec3::new(
                            sx * (w * 0.5 - leg_w),
                            (h - top_h) * 0.5,
                            sz * (d * 0.5 - leg_w),
                        ),
                        Vec3::new(leg_w, h - top_h, leg_w),
                        dark,
                    );
                }
            }
        }
        PropShape::RoundTable => {
            let top_h = (h * 0.07).clamp(0.035, 0.07);
            m.push_cylinder(
                Vec3::new(0.0, h - top_h, 0.0),
                Vec3::new(0.0, h, 0.0),
                w * 0.5,
                w * 0.5,
                color,
                22,
            );
            m.push_cylinder(
                Vec3::new(0.0, 0.04, 0.0),
                Vec3::new(0.0, h - top_h, 0.0),
                w * 0.08,
                w * 0.07,
                dark,
                12,
            );
            m.push_cylinder(
                Vec3::ZERO,
                Vec3::new(0.0, 0.04, 0.0),
                w * 0.28,
                w * 0.25,
                dark,
                16,
            );
        }
        PropShape::Chair => {
            let seat_y = h * 0.52;
            let leg_w = 0.04;
            m.push_box(Vec3::new(0.0, seat_y, 0.0), Vec3::new(w, 0.05, d), color);
            m.push_box(
                Vec3::new(0.0, seat_y + (h - seat_y) * 0.5, -d * 0.45),
                Vec3::new(w, h - seat_y, 0.05),
                color,
            );
            for sx in [-1.0, 1.0] {
                for sz in [-1.0, 1.0] {
                    m.push_box(
                        Vec3::new(sx * (w * 0.42), seat_y * 0.5, sz * (d * 0.42)),
                        Vec3::new(leg_w, seat_y, leg_w),
                        dark,
                    );
                }
            }
        }
        PropShape::Sofa => {
            let seat_h = h * 0.44;
            let arm_w = (w * 0.10).clamp(0.14, 0.24);
            m.push_box(
                Vec3::new(0.0, seat_h * 0.5, 0.02),
                Vec3::new(w - arm_w * 2.0, seat_h, d * 0.92),
                color,
            );
            m.push_box(
                Vec3::new(0.0, h * 0.62, -d * 0.36),
                Vec3::new(w, h * 0.72, d * 0.24),
                dark,
            );
            m.push_box(
                Vec3::new(-w * 0.5 + arm_w * 0.5, h * 0.36, 0.0),
                Vec3::new(arm_w, h * 0.64, d),
                dark,
            );
            m.push_box(
                Vec3::new(w * 0.5 - arm_w * 0.5, h * 0.36, 0.0),
                Vec3::new(arm_w, h * 0.64, d),
                dark,
            );
        }
        PropShape::Bed => {
            let base_h = h * 0.62;
            m.push_box(
                Vec3::new(0.0, base_h * 0.5, 0.0),
                Vec3::new(w, base_h, d),
                dark,
            );
            m.push_box(
                Vec3::new(0.0, base_h + h * 0.16, 0.02),
                Vec3::new(w * 0.96, h * 0.32, d * 0.94),
                color,
            );
            m.push_box(
                Vec3::new(0.0, h * 0.92, -d * 0.46),
                Vec3::new(w, h * 1.1, 0.08),
                dark,
            );
            m.push_box(
                Vec3::new(-w * 0.24, base_h + h * 0.38, -d * 0.32),
                Vec3::new(w * 0.36, h * 0.18, d * 0.18),
                [0.92, 0.92, 0.95, color[3]],
            );
            m.push_box(
                Vec3::new(w * 0.24, base_h + h * 0.38, -d * 0.32),
                Vec3::new(w * 0.36, h * 0.18, d * 0.18),
                [0.92, 0.92, 0.95, color[3]],
            );
        }
        PropShape::Pillar => {
            let r = w.min(d) * 0.46;
            m.push_box(Vec3::new(0.0, 0.09, 0.0), Vec3::new(w, 0.18, d), dark);
            m.push_cylinder(
                Vec3::new(0.0, 0.18, 0.0),
                Vec3::new(0.0, h - 0.18, 0.0),
                r,
                r * 0.94,
                color,
                16,
            );
            m.push_box(
                Vec3::new(0.0, h - 0.09, 0.0),
                Vec3::new(w * 1.06, 0.18, d * 1.06),
                dark,
            );
        }
        PropShape::Tree => {
            let trunk_h = h * 0.42;
            let trunk_r = (w * 0.09).clamp(0.08, 0.22);
            let trunk_c = [0.46, 0.36, 0.28, color[3]];
            let leaf_c = [0.46, 0.64, 0.48, color[3]];
            m.push_cylinder(
                Vec3::ZERO,
                Vec3::new(0.0, trunk_h, 0.0),
                trunk_r * 1.25,
                trunk_r,
                trunk_c,
                12,
            );
            m.push_sphere(
                Vec3::new(0.0, h * 0.66, 0.0),
                Vec3::new(w * 0.48, h * 0.32, d * 0.48),
                leaf_c,
                14,
                10,
            );
            m.push_sphere(
                Vec3::new(w * 0.18, h * 0.56, d * 0.12),
                Vec3::new(w * 0.32, h * 0.22, d * 0.32),
                leaf_c,
                12,
                8,
            );
        }
        PropShape::Car => {
            let wheel_r = (h * 0.22).clamp(0.24, 0.36);
            let body_h = h * 0.40;
            let cabin_h = h * 0.38;
            let wheel_c = [0.18, 0.19, 0.22, color[3]];
            m.push_box(
                Vec3::new(0.0, wheel_r + body_h * 0.45, 0.0),
                Vec3::new(w, body_h, d),
                color,
            );
            m.push_box(
                Vec3::new(0.0, wheel_r + body_h + cabin_h * 0.40, -d * 0.05),
                Vec3::new(w * 0.84, cabin_h, d * 0.50),
                dark,
            );
            for sx in [-1.0, 1.0] {
                for sz in [-1.0, 1.0] {
                    m.push_sphere(
                        Vec3::new(sx * (w * 0.46), wheel_r, sz * (d * 0.31)),
                        Vec3::new(0.14, wheel_r, wheel_r),
                        wheel_c,
                        10,
                        8,
                    );
                }
            }
        }
        PropShape::Bench => {
            let seat_y = h * 0.50;
            m.push_box(
                Vec3::new(0.0, seat_y, 0.04),
                Vec3::new(w, 0.06, d * 0.72),
                color,
            );
            m.push_box(
                Vec3::new(0.0, seat_y + h * 0.30, -d * 0.34),
                Vec3::new(w, h * 0.36, 0.06),
                color,
            );
            for sx in [-1.0, 1.0] {
                m.push_box(
                    Vec3::new(sx * (w * 0.42), seat_y * 0.5, 0.0),
                    Vec3::new(0.07, seat_y, d * 0.76),
                    dark,
                );
            }
        }
        PropShape::Stairs => {
            let steps = 5;
            let sh = h / steps as f32;
            let sd = d / steps as f32;
            for i in 0..steps {
                let bh = sh * (i + 1) as f32;
                let z = -d * 0.5 + sd * (i as f32 + 0.5);
                m.push_box(Vec3::new(0.0, bh * 0.5, z), Vec3::new(w, bh, sd), color);
            }
        }
    }
    m
}
