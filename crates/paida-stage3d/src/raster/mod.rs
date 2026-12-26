//! Deterministic pure-Rust CPU depth-buffered rasterizer, equirectangular 360° skybox,
//! ground grid, ID pick map, and depth PNG exporter. Zero GPU or Rune dependencies.
mod kernel;
mod overlay;
pub mod plan2d;

pub use kernel::CpuRasterScratch;
pub use plan2d::{Plan2dItem, Plan2dLayout, build_plan2d};

use crate::{
    glb::LoadedGlb,
    math::{Mat4, Vec3},
    mesh::build_render_scene_lod,
    scene::{BackgroundMode, StageScene},
    timeline::{EvaluatedFrame, evaluate_frame},
};
use image::{GrayImage, Luma, RgbaImage};
use kernel::{StudioBackdrop, rasterize_fused_bands};
use overlay::{draw_ground_grid, draw_overlays};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct RenderOptions {
    pub width: u32,
    pub height: u32,
    pub frame: u32,
    /// When `Some`, render from that camera; when `None` and `use_director_view` is true, use orbit view.
    pub camera_id: Option<String>,
    pub use_director_view: bool,
    pub selected_id: Option<String>,
    pub show_grid: bool,
    pub show_overlays: bool,
    pub show_cameras: bool,
    /// When `true`, uses compact low-poly LOD meshes for fast studio card thumbnails.
    pub low_lod: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            width: 640,
            height: 360,
            frame: 0,
            camera_id: None,
            use_director_view: false,
            selected_id: None,
            show_grid: true,
            show_overlays: true,
            show_cameras: false,
            low_lod: false,
        }
    }
}

pub struct RenderOutput {
    pub rgba: RgbaImage,
    pub depth: Vec<f32>,
    pub pick_ids: Vec<u32>,
    pub id_to_entity: Vec<String>,
    pub view: Mat4,
    pub proj: Mat4,
    pub eye: Vec3,
    pub target: Vec3,
    pub fov_deg: f32,
}

/// Metadata returned by zero-allocation `render_frame_into` (pixels live in `scratch.color`).
pub struct RenderFrameMeta {
    pub width: u32,
    pub height: u32,
    pub id_to_entity: Vec<String>,
    pub view: Mat4,
    pub proj: Mat4,
    pub eye: Vec3,
    pub target: Vec3,
    pub fov_deg: f32,
}

pub fn render_frame(scene: &StageScene, opts: &RenderOptions) -> RenderOutput {
    render_frame_with_assets(scene, opts, &HashMap::new(), None)
}

pub fn render_frame_with_assets(
    scene: &StageScene,
    opts: &RenderOptions,
    models: &HashMap<PathBuf, LoadedGlb>,
    bg_texture: Option<&RgbaImage>,
) -> RenderOutput {
    let mut scratch = CpuRasterScratch::default();
    let meta = render_frame_into(scene, opts, models, bg_texture, &mut scratch, false, true);
    let rgba = RgbaImage::from_raw(meta.width, meta.height, scratch.color)
        .unwrap_or_else(|| RgbaImage::new(meta.width, meta.height));
    RenderOutput {
        rgba,
        depth: scratch.depth,
        pick_ids: scratch.pick_ids,
        id_to_entity: meta.id_to_entity,
        view: meta.view,
        proj: meta.proj,
        eye: meta.eye,
        target: meta.target,
        fov_deg: meta.fov_deg,
    }
}

/// Zero-allocation steady-state raster entry point writing directly into caller-owned
/// `CpuRasterScratch` (supports direct BGRA output and optional pick-ID skipping).
#[allow(clippy::too_many_arguments)]
pub fn render_frame_into(
    scene: &StageScene,
    opts: &RenderOptions,
    models: &HashMap<PathBuf, LoadedGlb>,
    bg_texture: Option<&RgbaImage>,
    scratch: &mut CpuRasterScratch,
    bgra: bool,
    write_pick: bool,
) -> RenderFrameMeta {
    let w = opts.width.clamp(16, 3840);
    let h = opts.height.clamp(16, 3840);
    scratch.prepare(w, h, write_pick);

    let eval = evaluate_frame(scene, opts.frame);
    let (eye, target, fov_deg, view, proj) =
        resolve_camera(scene, &eval, opts, w as f32 / h as f32);
    let vp = proj.mul_mat4(view);

    // Textured skybox/image fills upfront; solid studio gradient fuses into parallel raster bands!
    let fused_backdrop = if let Some(tex) = bg_texture
        && matches!(
            scene.environment.bg_mode,
            BackgroundMode::Image | BackgroundMode::Panorama
        ) {
        fill_textured_background(
            scene,
            &mut scratch.color,
            w,
            h,
            tex,
            eye,
            target,
            fov_deg,
            bgra,
        );
        None
    } else {
        Some(StudioBackdrop {
            bg: scene.environment.bg_color,
            ground: scene.environment.ground_color,
            ground_alpha: if scene.environment.ground_visible {
                scene.environment.ground_opacity.clamp(0.0, 1.0)
            } else {
                0.0
            },
        })
    };

    let rscene = build_render_scene_lod(
        scene,
        &eval,
        models,
        opts.selected_id.as_deref(),
        opts.show_cameras,
        opts.low_lod,
    );
    let key_dir = scene.environment.key_light.direction();
    let key_int = if scene.environment.key_light.enabled {
        scene.environment.key_light.intensity.clamp(0.0, 3.0)
    } else {
        0.0
    };
    let fill_dir = scene.environment.fill_light.direction();
    let fill_int = if scene.environment.fill_light.enabled {
        scene.environment.fill_light.intensity.clamp(0.0, 2.0)
    } else {
        0.0
    };
    let exposure = scene.environment.exposure.clamp(0.4, 2.5);

    rasterize_fused_bands(
        &rscene.instances,
        vp,
        eye,
        key_dir,
        key_int,
        fill_dir,
        fill_int,
        exposure,
        w,
        h,
        fused_backdrop,
        bgra,
        write_pick,
        scratch,
    );

    // Draw grid after fused pass using the populated depth buffer so gridlines never paint over actors
    if opts.show_grid && scene.environment.ground_visible {
        draw_ground_grid(scene, &mut scratch.color, &scratch.depth, vp, w, h, bgra);
    }

    if opts.show_overlays {
        draw_overlays(
            scene,
            &eval,
            vp,
            &mut scratch.color,
            &scratch.depth,
            w,
            h,
            opts.show_cameras,
            bgra,
        );
    }

    RenderFrameMeta {
        width: w,
        height: h,
        id_to_entity: rscene.id_to_entity,
        view,
        proj,
        eye,
        target,
        fov_deg,
    }
}

/// Convert rendered depth buffer into a smooth normalized grayscale depth map (ControlNet compatible:
/// bright = near, dark = far).
pub fn render_depth(output: &RenderOutput) -> GrayImage {
    let (w, h) = output.rgba.dimensions();
    let mut min_d = 1.0f32;
    let mut max_d = 0.0f32;
    for &d in &output.depth {
        if d < 0.9999 {
            min_d = min_d.min(d);
            max_d = max_d.max(d);
        }
    }
    let span = (max_d - min_d).max(1e-4);
    let mut img = GrayImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let d = output.depth[(y * w + x) as usize];
            let v = if d >= 0.9999 {
                0
            } else {
                let norm = 1.0 - ((d - min_d) / span).clamp(0.0, 1.0);
                (16.0 + norm.powf(0.65) * 239.0).round() as u8
            };
            img.put_pixel(x, y, Luma([v]));
        }
    }
    img
}

fn resolve_camera(
    scene: &StageScene,
    eval: &EvaluatedFrame,
    opts: &RenderOptions,
    aspect: f32,
) -> (Vec3, Vec3, f32, Mat4, Mat4) {
    if opts.use_director_view {
        let eye = scene.director_view.eye();
        let target = Vec3::from_array(scene.director_view.target);
        let fov = scene.director_view.fov_deg.clamp(16.0, 110.0);
        let view = Mat4::look_at_rh(eye, target, Vec3::Y);
        let proj = Mat4::perspective_rh(fov.to_radians(), aspect, 0.08, 220.0);
        return (eye, target, fov, view, proj);
    }
    if let Some(cam) = eval.camera(opts.camera_id.as_deref()) {
        return (
            cam.eye,
            cam.target,
            cam.fov_deg,
            cam.view_matrix(),
            cam.proj_matrix(aspect),
        );
    }
    let eye = Vec3::new(0.0, 1.6, 4.5);
    let target = Vec3::new(0.0, 1.0, 0.0);
    (
        eye,
        target,
        46.0,
        Mat4::look_at_rh(eye, target, Vec3::Y),
        Mat4::perspective_rh(46.0f32.to_radians(), aspect, 0.08, 220.0),
    )
}

#[allow(clippy::too_many_arguments)]
fn fill_textured_background(
    scene: &StageScene,
    raw: &mut [u8],
    w: u32,
    h: u32,
    tex: &RgbaImage,
    eye: Vec3,
    target: Vec3,
    fov_deg: f32,
    bgra: bool,
) {
    let (tw, th) = tex.dimensions();
    let tex_raw = tex.as_raw();
    match scene.environment.bg_mode {
        BackgroundMode::Panorama => {
            let f = (target - eye).normalized();
            let mut r = f.cross(Vec3::Y);
            if r.length_sq() < 1e-6 {
                r = f.cross(Vec3::Z);
            }
            r = r.normalized();
            let u = r.cross(f);
            let half_h = (fov_deg.to_radians() * 0.5).tan();
            let half_w = half_h * (w as f32 / h as f32);
            let (twf, thf) = (tw as f32, th as f32);
            for y in 0..h {
                let ny = 1.0 - 2.0 * (y as f32 + 0.5) / h as f32;
                for x in 0..w {
                    let nx = 2.0 * (x as f32 + 0.5) / w as f32 - 1.0;
                    let dir = (f + r * (nx * half_w) + u * (ny * half_h)).normalized();
                    let lon = dir.x.atan2(dir.z);
                    let lat = dir.y.clamp(-1.0, 1.0).asin();
                    let sx = ((lon / std::f32::consts::TAU + 0.5) * twf).rem_euclid(twf) as u32;
                    let sy =
                        ((0.5 - lat / std::f32::consts::PI) * thf).clamp(0.0, thf - 1.0) as u32;
                    let so = ((sy * tw + sx.min(tw - 1)) * 4) as usize;
                    let dst = ((y * w + x) * 4) as usize;
                    if bgra {
                        raw[dst] = tex_raw[so + 2];
                        raw[dst + 1] = tex_raw[so + 1];
                        raw[dst + 2] = tex_raw[so];
                        raw[dst + 3] = 255;
                    } else {
                        raw[dst..dst + 4].copy_from_slice(&tex_raw[so..so + 4]);
                    }
                }
            }
        }
        BackgroundMode::Image => {
            for y in 0..h {
                let sy = ((y as u64 * th as u64) / h as u64).min(th as u64 - 1) as u32;
                let s_row = (sy * tw) as usize;
                let d_row = (y * w) as usize;
                for x in 0..w {
                    let sx = ((x as u64 * tw as u64) / w as u64).min(tw as u64 - 1) as u32;
                    let so = (s_row + sx as usize) * 4;
                    let dst = (d_row + x as usize) * 4;
                    if bgra {
                        raw[dst] = tex_raw[so + 2];
                        raw[dst + 1] = tex_raw[so + 1];
                        raw[dst + 2] = tex_raw[so];
                        raw[dst + 3] = 255;
                    } else {
                        raw[dst..dst + 4].copy_from_slice(&tex_raw[so..so + 4]);
                    }
                }
            }
        }
        BackgroundMode::Color => {}
    }
}
