//! Rasterize the same unlit, always-on-top triangles and lines as the GPU.
//! This pass belongs to the editor slot and never changes a captured scene.
use super::CpuSlotCache;
use crate::studio::stage3d::{
    StageWorkspace, gpu_lines::build_gizmo_geometry, pick::ViewportCamera,
};
use paida_core::stage3d::RenderFrameMeta;
use paida_feature_stage3d::{STAGE_MAIN_SLOT, ViewMode};
use std::ops::Range;

#[cfg(test)]
mod tests;

pub(super) fn draw(
    slot: &mut CpuSlotCache,
    mark: u32,
    state: &StageWorkspace,
    frame: &RenderFrameMeta,
) {
    let ui = &state.ui;
    if mark != STAGE_MAIN_SLOT
        || ui.view_mode != ViewMode::Director3D
        || ui.selected_entity.is_none()
    {
        return;
    }
    let Some(eval) = state.eval_frame() else {
        return;
    };
    let cam = ViewportCamera {
        eye: frame.eye,
        target: frame.target,
        fov_deg: frame.fov_deg,
        aspect: frame.width as f32 / frame.height as f32,
        vp: frame.proj.mul_mat4(frame.view),
    };
    build_gizmo_geometry(&eval, cam, ui, &mut slot.gizmo);
    let mut target = Target {
        pixels: &mut slot.scratch.color,
        width: frame.width as usize,
        height: frame.height as usize,
    };
    let project = |v| cam.gizmo_vertex(v, frame.width as f32, frame.height as f32);
    for tri in slot.gizmo.tris.chunks_exact(21) {
        if let (Some(a), Some(b), Some(c)) = (project(tri), project(&tri[7..]), project(&tri[14..]))
        {
            target.triangle([a, b, c], bgra(tri));
        }
    }
    for line in slot.gizmo.lines.chunks_exact(14) {
        if let (Some(a), Some(b)) = (project(line), project(&line[7..])) {
            target.line(a, b, bgra(line));
        }
    }
}

type Point = [f32; 2];

// Each primitive has one straight RGBA color. The stage background is opaque.
fn bgra(v: &[f32]) -> [u8; 4] {
    [v[5], v[4], v[3], v[6]].map(|c| (c * 255.0).round() as u8)
}

fn blend(pixel: &mut [u8], color: [u8; 4]) {
    let alpha = u32::from(color[3]);
    if alpha == 255 {
        pixel.copy_from_slice(&color);
        return;
    }
    for i in 0..3 {
        let sum = u32::from(color[i]) * alpha + u32::from(pixel[i]) * (255 - alpha);
        pixel[i] = ((sum + 127) / 255) as u8;
    }
}

// Half-open coverage at pixel centers. Clip before iterating, even for handles
// projected far beyond the slot by a camera close to the selected object.
fn span(start: f32, end: f32, limit: usize) -> Range<usize> {
    let bound = |v: f32| ((v - 0.5).ceil() as usize).min(limit);
    bound(start)..bound(end)
}

struct Target<'a> {
    pixels: &'a mut [u8],
    width: usize,
    height: usize,
}

impl Target<'_> {
    fn triangle(&mut self, mut points: [Point; 3], color: [u8; 4]) {
        points.sort_unstable_by(|a, b| a[1].total_cmp(&b[1]));
        let [top, middle, bottom] = points;
        for y in span(top[1], bottom[1], self.height) {
            let center = y as f32 + 0.5;
            let edge = |a: Point, b: Point| {
                let t = (center - a[1]) / (b[1] - a[1]);
                a[0] + (b[0] - a[0]) * t
            };
            let a = edge(top, bottom);
            let b = if center < middle[1] {
                edge(top, middle)
            } else {
                edge(middle, bottom)
            };
            let xs = span(a.min(b), a.max(b), self.width);
            let row = y * self.width;
            let range = (row + xs.start) * 4..(row + xs.end) * 4;
            for px in self.pixels[range].chunks_exact_mut(4) {
                blend(px, color);
            }
        }
    }

    fn line(&mut self, mut a: Point, mut b: Point, color: [u8; 4]) {
        let major = usize::from((b[1] - a[1]).abs() > (b[0] - a[0]).abs());
        let other = 1 - major;
        if a[major] > b[major] {
            std::mem::swap(&mut a, &mut b);
        }
        let bounds = [self.width, self.height];
        for i in span(a[major], b[major], bounds[major]) {
            let t = (i as f32 + 0.5 - a[major]) / (b[major] - a[major]);
            let j = a[other] + (b[other] - a[other]) * t;
            if !(0.0..bounds[other] as f32).contains(&j) {
                continue;
            }
            let (x, y) = if major == 0 {
                (i, j as usize)
            } else {
                (j as usize, i)
            };
            let offset = (y * self.width + x) * 4;
            blend(&mut self.pixels[offset..offset + 4], color);
        }
    }
}
