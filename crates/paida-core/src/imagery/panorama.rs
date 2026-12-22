//! A perspective camera inside a unit sphere. The source and all exported
//! views use pixel centres. Horizontal filtering wraps at the longitude seam.
use crate::session::Result;
use image::{GrayImage, Rgba, RgbaImage};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Lens {
    /// Turn right in degrees. Angles wrap at 180 degrees.
    pub yaw: f32,
    /// Look up in degrees, from -89 to 89.
    pub pitch: f32,
    /// Horizontal field of view in degrees.
    pub fov: f32,
}
impl Default for Lens {
    fn default() -> Self {
        Self {
            yaw: 0.,
            pitch: 0.,
            fov: 92.,
        }
    }
}
impl Lens {
    pub fn checked(self) -> Result<Self> {
        if !(-89.0..=89.0).contains(&self.pitch)
            || !(24.0..=135.0).contains(&self.fov)
            || !self.yaw.is_finite()
        {
            return Err("视角超出范围，请检查俯仰和视野角度".into());
        }
        Ok(Self {
            yaw: (self.yaw + 180.).rem_euclid(360.) - 180.,
            ..self
        })
    }
    pub fn turn(self, delta: [f32; 2], width: f32) -> Self {
        let degrees = self.fov / width.max(1.);
        Self {
            yaw: (self.yaw - delta[0] * degrees + 180.).rem_euclid(360.) - 180.,
            pitch: (self.pitch + delta[1] * degrees).clamp(-89., 89.),
            ..self
        }
    }
    pub fn zoom(self, factor: f32) -> Self {
        Self {
            fov: (self.fov / factor.clamp(0.2, 5.)).clamp(24., 115.),
            ..self
        }
    }
}

fn mix(p: [u8; 4], q: [u8; 4], f: f32) -> [u8; 4] {
    std::array::from_fn(|i| (p[i] as f32 + (q[i] as f32 - p[i] as f32) * f).round() as u8)
}

#[inline]
fn sample(src: &RgbaImage, x: f32, y: f32, wrap: bool) -> [u8; 4] {
    let (w, h) = src.dimensions();
    let x = if wrap {
        x.rem_euclid(w as f32)
    } else {
        x.clamp(0., (w - 1) as f32)
    };
    let y = y.clamp(0., (h - 1) as f32);
    let left = (x as u32).min(w - 1);
    let top = y as u32;
    let right = if left + 1 < w {
        left + 1
    } else if wrap {
        0
    } else {
        left
    };
    let bottom = (top + 1).min(h - 1);
    let fx = x - left as f32;
    let fy = y - top as f32;
    let p = src.get_pixel(left, top);
    let q = src.get_pixel(right, top);
    let r = src.get_pixel(left, bottom);
    let s = src.get_pixel(right, bottom);
    std::array::from_fn(|i| {
        let a = p[i] as f32 + (q[i] as f32 - p[i] as f32) * fx;
        let b = r[i] as f32 + (s[i] as f32 - r[i] as f32) * fx;
        (a + (b - a) * fy + 0.5) as u8
    })
}

/// Compute an unwarped view. The camera never translates or invents depth.
pub fn project(src: &RgbaImage, view: Lens, w: u32, h: u32) -> RgbaImage {
    let (sp, cp) = view.pitch.to_radians().sin_cos();
    let scale = (view.fov.to_radians() * 0.5).tan() * 2. / w as f32;
    let sw = src.width() as f32 / TAU;
    let sh = src.height() as f32 / PI;
    let cx = (view.yaw / 360. + 0.5) * src.width() as f32 - 0.5;
    let cy = src.height() as f32 * 0.5 - 0.5;
    let mut result = RgbaImage::new(w, h);
    for (iy, row) in result.rows_mut().enumerate() {
        let dy = (h as f32 * 0.5 - iy as f32 - 0.5) * scale;
        let (up, fwd) = (sp + dy * cp, cp - dy * sp);
        for (ix, p) in row.enumerate() {
            let dx = (ix as f32 + 0.5 - w as f32 * 0.5) * scale;
            let x = cx + sw * dx.atan2(fwd);
            let y = cy - sh * up.atan2((fwd * fwd + dx * dx).sqrt());
            *p = Rgba(sample(src, x, y, true));
        }
    }
    result
}

/// Project the rectilinear source onto the sphere. Unknown angles remain a
/// labelled, neutral grid in framing mode, or become the AI outpaint mask.
pub fn place(src: &RgbaImage, pose: Lens, width: u32, grid: bool) -> (RgbaImage, GrayImage) {
    place_with_edge(src, pose, width, grid, 0.045)
}
fn place_with_edge(
    src: &RgbaImage,
    pose: Lens,
    width: u32,
    grid: bool,
    edge_width: f32,
) -> (RgbaImage, GrayImage) {
    let (w, h) = (width, width / 2);
    let (sw, sh) = (src.width() as f32, src.height() as f32);
    let f = 0.5 * sw / (pose.fov.to_radians() * 0.5).tan();
    let (sp, cp) = pose.pitch.to_radians().sin_cos();
    let mut out = RgbaImage::new(w, h);
    let mut mask = GrayImage::from_pixel(w, h, image::Luma([255]));
    let longitude: Vec<_> = (0..w)
        .map(|x| (TAU * ((x as f32 + 0.5) / w as f32 - 0.5) - pose.yaw.to_radians()).sin_cos())
        .collect();
    let mut mean = [0u64; 3];
    for p in src.pixels().step_by(16) {
        for i in 0..3 {
            mean[i] += u64::from(p[i]);
        }
    }
    let avg = mean.map(|v| (v / (sw as u64 * sh as u64).div_ceil(16)) as u8);
    for y in 0..h {
        let (sl, cl) = (PI * (0.5 - (y as f32 + 0.5) / h as f32)).sin_cos();
        for (x, &(sy, cy)) in longitude.iter().enumerate() {
            let z = cl * cy * cp + sl * sp;
            let (u, v) = (
                sw * 0.5 + f * cl * sy / z,
                sh * 0.5 - f * (sl * cp - cl * cy * sp) / z,
            );
            let x = x as u32;
            if z > 0. && u >= 0. && v >= 0. && u < sw && v < sh {
                let color = sample(src, u - 0.5, v - 0.5, false);
                out.put_pixel(x, y, Rgba(color));
                let edge = u.min(sw - u).min(v).min(sh - v);
                let weight = (edge / (sw.min(sh) * edge_width).max(1.)).clamp(0., 1.);
                mask.get_pixel_mut(x, y)[0] = 255 - (weight * color[3] as f32).round() as u8;
            } else {
                let val = if grid {
                    let line = if (x * 24) % w < 24 || (y * 12) % h < 12 {
                        14
                    } else {
                        0
                    };
                    let halo = (cl * 13.) as u8 + line;
                    [21 + halo, 27 + halo, 32 + halo, 255]
                } else {
                    [avg[0], avg[1], avg[2], 255]
                };
                out.put_pixel(x, y, Rgba(val));
            }
        }
    }
    (out, mask)
}

pub fn blend_original(background: &mut RgbaImage, source: &RgbaImage, pose: Lens) {
    let (projected, mask) = place_with_edge(source, pose, background.width(), false, 0.14);
    for ((p, q), m) in background
        .pixels_mut()
        .zip(projected.pixels())
        .zip(mask.pixels())
    {
        if m[0] < 255 {
            p.0 = mix(q.0, p.0, m[0] as f32 / 255.);
        }
    }
}

/// Close residual sub-pixel discontinuities after the generative seam pass.
pub fn finish(texture: &mut RgbaImage) {
    let (w, h) = texture.dimensions();
    let strip = (w / 256).max(1);
    let pole = (h / 32).max(1);
    for y in 0..h {
        if y < pole || y >= h - pole {
            let mut sum = [0u32; 4];
            for x in 0..w {
                let p = texture.get_pixel(x, y);
                for i in 0..4 {
                    sum[i] += u32::from(p[i]);
                }
            }
            let mean = sum.map(|s| (s / w) as u8);
            let t = (y.min(h - 1 - y)) as f32 / pole as f32;
            for x in 0..w {
                let p = texture.get_pixel_mut(x, y);
                p.0 = mix(mean, p.0, t);
            }
        }
        for i in 0..strip {
            let a = texture.get_pixel(i, y).0;
            let b = texture.get_pixel(w - 1 - i, y).0;
            let mid = mix(a, b, 0.5);
            let f = i as f32 / strip as f32;
            texture.get_pixel_mut(i, y).0 = mix(mid, a, f);
            texture.get_pixel_mut(w - 1 - i, y).0 = mix(mid, b, f);
        }
    }
}
