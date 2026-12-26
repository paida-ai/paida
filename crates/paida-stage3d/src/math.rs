//! Self-contained right-handed Y-up 3D math (1 unit = 1 meter, clip depth [0, 1]).
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::ops::{Add, Div, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec4 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

/// Column-major 4×4 matrix matching WGSL / Metal / Vulkan conventions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4 {
    pub cols: [[f32; 4]; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    pub dir: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Transform3D {
    pub position: [f32; 3],
    /// Intrinsic Y-X-Z Euler angles in degrees (yaw, pitch, roll).
    pub rotation_deg: [f32; 3],
    pub scale: [f32; 3],
}

impl Default for Transform3D {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            rotation_deg: [0.0, 0.0, 0.0],
            scale: [1.0, 1.0, 1.0],
        }
    }
}

impl Transform3D {
    pub fn pos(self) -> Vec3 {
        Vec3::from_array(self.position)
    }
    pub fn scl(self) -> Vec3 {
        Vec3::from_array(self.scale)
    }
    pub fn quat(self) -> Quat {
        Quat::from_euler_deg(self.rotation_deg)
    }
    pub fn matrix(self) -> Mat4 {
        Mat4::from_trs(self.pos(), self.quat(), self.scl())
    }
    pub fn valid(self) -> bool {
        self.position
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 10_000.0)
            && self
                .rotation_deg
                .iter()
                .all(|v| v.is_finite() && v.abs() <= 360_000.0)
            && self
                .scale
                .iter()
                .all(|v| v.is_finite() && (0.01..=1_000.0).contains(v))
    }
}

impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub const fn to_array(self) -> [f32; 2] {
        [self.x, self.y]
    }
}

impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const ONE: Self = Self::new(1.0, 1.0, 1.0);
    pub const X: Self = Self::new(1.0, 0.0, 0.0);
    pub const Y: Self = Self::new(0.0, 1.0, 0.0);
    pub const Z: Self = Self::new(0.0, 0.0, 1.0);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    pub const fn from_array(a: [f32; 3]) -> Self {
        Self::new(a[0], a[1], a[2])
    }
    pub const fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn length_sq(self) -> f32 {
        self.dot(self)
    }
    pub fn length(self) -> f32 {
        self.length_sq().sqrt()
    }
    pub fn normalized(self) -> Self {
        let len = self.length();
        if len > 1e-6 { self / len } else { Self::Y }
    }
    pub fn lerp(self, o: Self, t: f32) -> Self {
        self + (o - self) * t
    }
    pub fn min(self, o: Self) -> Self {
        Self::new(self.x.min(o.x), self.y.min(o.y), self.z.min(o.z))
    }
    pub fn max(self, o: Self) -> Self {
        Self::new(self.x.max(o.x), self.y.max(o.y), self.z.max(o.z))
    }
    pub fn distance(self, o: Self) -> f32 {
        (self - o).length()
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}
impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}
impl Div<f32> for Vec3 {
    type Output = Self;
    fn div(self, s: f32) -> Self {
        Self::new(self.x / s, self.y / s, self.z / s)
    }
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    pub const IDENTITY: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };

    pub fn from_array(a: [f32; 4]) -> Self {
        Self {
            x: a[0],
            y: a[1],
            z: a[2],
            w: a[3],
        }
    }
    pub const fn to_array(self) -> [f32; 4] {
        [self.x, self.y, self.z, self.w]
    }
    pub fn from_axis_angle(axis: Vec3, radians: f32) -> Self {
        let a = axis.normalized();
        let (s, c) = (radians * 0.5).sin_cos();
        Self {
            x: a.x * s,
            y: a.y * s,
            z: a.z * s,
            w: c,
        }
    }
    /// Yaw (Y) then pitch (X) then roll (Z), matching filmmaker camera intuition.
    pub fn from_euler_deg(deg: [f32; 3]) -> Self {
        let qx = Self::from_axis_angle(Vec3::X, deg[0].to_radians());
        let qy = Self::from_axis_angle(Vec3::Y, deg[1].to_radians());
        let qz = Self::from_axis_angle(Vec3::Z, deg[2].to_radians());
        qy.mul_quat(qx).mul_quat(qz).normalized()
    }
    pub fn normalized(self) -> Self {
        let l = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if l > 1e-6 {
            Self {
                x: self.x / l,
                y: self.y / l,
                z: self.z / l,
                w: self.w / l,
            }
        } else {
            Self::IDENTITY
        }
    }
    pub fn mul_quat(self, o: Self) -> Self {
        Self {
            x: self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            y: self.w * o.y - self.x * o.z + self.y * o.w + self.z * o.x,
            z: self.w * o.z + self.x * o.y - self.y * o.x + self.z * o.w,
            w: self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
        }
    }
    pub fn rotate(self, v: Vec3) -> Vec3 {
        let u = Vec3::new(self.x, self.y, self.z);
        let t = u.cross(v) * 2.0;
        v + t * self.w + u.cross(t)
    }
    pub fn slerp(self, mut o: Self, t: f32) -> Self {
        let mut dot = self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w;
        if dot < 0.0 {
            dot = -dot;
            o = Self {
                x: -o.x,
                y: -o.y,
                z: -o.z,
                w: -o.w,
            };
        }
        if dot > 0.9995 {
            return Self {
                x: self.x + (o.x - self.x) * t,
                y: self.y + (o.y - self.y) * t,
                z: self.z + (o.z - self.z) * t,
                w: self.w + (o.w - self.w) * t,
            }
            .normalized();
        }
        let theta = dot.clamp(-1.0, 1.0).acos();
        let sin_t = theta.sin();
        let a = ((1.0 - t) * theta).sin() / sin_t;
        let b = (t * theta).sin() / sin_t;
        Self {
            x: self.x * a + o.x * b,
            y: self.y * a + o.y * b,
            z: self.z * a + o.z * b,
            w: self.w * a + o.w * b,
        }
        .normalized()
    }
    pub fn from_rotation_arc(from: Vec3, to: Vec3) -> Self {
        let f = from.normalized();
        let t = to.normalized();
        let d = f.dot(t).clamp(-1.0, 1.0);
        if d > 0.9999 {
            return Self::IDENTITY;
        }
        if d < -0.9999 {
            let ortho = if f.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
            return Self::from_axis_angle(f.cross(ortho).normalized(), std::f32::consts::PI);
        }
        let c = f.cross(t);
        Self {
            x: c.x,
            y: c.y,
            z: c.z,
            w: 1.0 + d,
        }
        .normalized()
    }
}

impl Mat4 {
    pub const IDENTITY: Self = Self {
        cols: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    };

    pub fn from_trs(t: Vec3, r: Quat, s: Vec3) -> Self {
        let x2 = r.x + r.x;
        let y2 = r.y + r.y;
        let z2 = r.z + r.z;
        let xx = r.x * x2;
        let xy = r.x * y2;
        let xz = r.x * z2;
        let yy = r.y * y2;
        let yz = r.y * z2;
        let zz = r.z * z2;
        let wx = r.w * x2;
        let wy = r.w * y2;
        let wz = r.w * z2;
        Self {
            cols: [
                [
                    (1.0 - (yy + zz)) * s.x,
                    (xy + wz) * s.x,
                    (xz - wy) * s.x,
                    0.0,
                ],
                [
                    (xy - wz) * s.y,
                    (1.0 - (xx + zz)) * s.y,
                    (yz + wx) * s.y,
                    0.0,
                ],
                [
                    (xz + wy) * s.z,
                    (yz - wx) * s.z,
                    (1.0 - (xx + yy)) * s.z,
                    0.0,
                ],
                [t.x, t.y, t.z, 1.0],
            ],
        }
    }

    pub fn mul_mat4(self, o: Self) -> Self {
        let mut out = [[0.0f32; 4]; 4];
        for c in 0..4 {
            for r in 0..4 {
                out[c][r] = self.cols[0][r] * o.cols[c][0]
                    + self.cols[1][r] * o.cols[c][1]
                    + self.cols[2][r] * o.cols[c][2]
                    + self.cols[3][r] * o.cols[c][3];
            }
        }
        Self { cols: out }
    }

    pub fn mul_vec4(self, v: Vec4) -> Vec4 {
        Vec4 {
            x: self.cols[0][0] * v.x
                + self.cols[1][0] * v.y
                + self.cols[2][0] * v.z
                + self.cols[3][0] * v.w,
            y: self.cols[0][1] * v.x
                + self.cols[1][1] * v.y
                + self.cols[2][1] * v.z
                + self.cols[3][1] * v.w,
            z: self.cols[0][2] * v.x
                + self.cols[1][2] * v.y
                + self.cols[2][2] * v.z
                + self.cols[3][2] * v.w,
            w: self.cols[0][3] * v.x
                + self.cols[1][3] * v.y
                + self.cols[2][3] * v.z
                + self.cols[3][3] * v.w,
        }
    }

    pub fn transform_point(self, p: Vec3) -> Vec3 {
        let v = self.mul_vec4(Vec4 {
            x: p.x,
            y: p.y,
            z: p.z,
            w: 1.0,
        });
        if v.w.abs() > 1e-6 {
            Vec3::new(v.x / v.w, v.y / v.w, v.z / v.w)
        } else {
            Vec3::new(v.x, v.y, v.z)
        }
    }

    pub fn transform_dir(self, d: Vec3) -> Vec3 {
        let v = self.mul_vec4(Vec4 {
            x: d.x,
            y: d.y,
            z: d.z,
            w: 0.0,
        });
        Vec3::new(v.x, v.y, v.z)
    }

    pub fn look_at_rh(eye: Vec3, target: Vec3, up: Vec3) -> Self {
        let f = (target - eye).normalized();
        let mut s = f.cross(up);
        if s.length_sq() < 1e-6 {
            s = f.cross(Vec3::Z);
        }
        s = s.normalized();
        let u = s.cross(f);
        Self {
            cols: [
                [s.x, u.x, -f.x, 0.0],
                [s.y, u.y, -f.y, 0.0],
                [s.z, u.z, -f.z, 0.0],
                [-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0],
            ],
        }
    }

    /// Right-handed perspective with depth mapped to [0, 1] (wgpu / Metal / DX12 / Vulkan).
    pub fn perspective_rh(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Self {
        let f = 1.0 / (fov_y_rad * 0.5).tan().max(1e-4);
        let a = aspect.max(1e-3);
        let nf = 1.0 / (near - far);
        Self {
            cols: [
                [f / a, 0.0, 0.0, 0.0],
                [0.0, f, 0.0, 0.0],
                [0.0, 0.0, far * nf, -1.0],
                [0.0, 0.0, far * near * nf, 0.0],
            ],
        }
    }

    /// Project a world point to screen pixel coordinates `[x, y, depth_01]`.
    pub fn project_point(self, p: Vec3, width: f32, height: f32) -> Option<[f32; 3]> {
        let c = self.mul_vec4(Vec4 {
            x: p.x,
            y: p.y,
            z: p.z,
            w: 1.0,
        });
        if c.w <= 1e-4 {
            return None;
        }
        let nx = c.x / c.w;
        let ny = c.y / c.w;
        let nz = c.z / c.w;
        Some([(nx * 0.5 + 0.5) * width, (0.5 - ny * 0.5) * height, nz])
    }

    pub fn to_cols_array_2d(self) -> [[f32; 4]; 4] {
        self.cols
    }
}

impl Ray {
    pub fn from_screen(
        eye: Vec3,
        target: Vec3,
        up: Vec3,
        fov_y_rad: f32,
        aspect: f32,
        ndc_x: f32,
        ndc_y: f32,
    ) -> Self {
        let f = (target - eye).normalized();
        let mut r = f.cross(up);
        if r.length_sq() < 1e-6 {
            r = f.cross(Vec3::Z);
        }
        r = r.normalized();
        let u = r.cross(f);
        let half_h = (fov_y_rad * 0.5).tan();
        let half_w = half_h * aspect.max(1e-3);
        let dir = (f + r * (ndc_x * half_w) + u * (ndc_y * half_h)).normalized();
        Self { origin: eye, dir }
    }

    pub fn intersect_plane_y(self, y: f32) -> Option<Vec3> {
        if self.dir.y.abs() < 1e-5 {
            return None;
        }
        let t = (y - self.origin.y) / self.dir.y;
        (t > 0.0 && t < 500.0).then(|| self.origin + self.dir * t)
    }

    pub fn intersect_aabb(self, b: Aabb) -> Option<f32> {
        let mut tmin = 0.0f32;
        let mut tmax = 1e6f32;
        for axis in 0..3 {
            let (o, d, lo, hi) = match axis {
                0 => (self.origin.x, self.dir.x, b.min.x, b.max.x),
                1 => (self.origin.y, self.dir.y, b.min.y, b.max.y),
                _ => (self.origin.z, self.dir.z, b.min.z, b.max.z),
            };
            if d.abs() < 1e-6 {
                if o < lo || o > hi {
                    return None;
                }
            } else {
                let mut t1 = (lo - o) / d;
                let mut t2 = (hi - o) / d;
                if t1 > t2 {
                    std::mem::swap(&mut t1, &mut t2);
                }
                tmin = tmin.max(t1);
                tmax = tmax.min(t2);
                if tmin > tmax {
                    return None;
                }
            }
        }
        Some(tmin)
    }
}

/// Smoothstep cubic Hermite interpolation (`t in [0, 1]`).
pub fn smooth_bezier(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Catmull-Rom position & tangent evaluation along a polyline (`u in [0, 1]`).
pub fn sample_spline(points: &[[f32; 3]], closed: bool, u: f32) -> (Vec3, Vec3) {
    if points.is_empty() {
        return (Vec3::ZERO, Vec3::Z);
    }
    if points.len() == 1 {
        return (Vec3::from_array(points[0]), Vec3::Z);
    }
    let n = points.len();
    let segs = if closed { n } else { n - 1 };
    let scaled = u.clamp(0.0, 1.0) * segs as f32;
    let idx = (scaled.floor() as usize).min(segs - 1);
    let t = (scaled - idx as f32).clamp(0.0, 1.0);
    let get = |i: isize| -> Vec3 {
        let k = if closed {
            i.rem_euclid(n as isize) as usize
        } else {
            i.clamp(0, (n - 1) as isize) as usize
        };
        Vec3::from_array(points[k])
    };
    let p0 = get(idx as isize - 1);
    let p1 = get(idx as isize);
    let p2 = get(idx as isize + 1);
    let p3 = get(idx as isize + 2);
    let t2 = t * t;
    let t3 = t2 * t;
    let pos = (p1 * 2.0
        + (p2 - p0) * t
        + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * t2
        + (-p0 + p1 * 3.0 - p2 * 3.0 + p3) * t3)
        * 0.5;
    let tan = ((p2 - p0)
        + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * (2.0 * t)
        + (-p0 + p1 * 3.0 - p2 * 3.0 + p3) * (3.0 * t2))
        * 0.5;
    let dir = if tan.length_sq() > 1e-6 {
        tan.normalized()
    } else {
        (p2 - p1).normalized()
    };
    (pos, dir)
}
