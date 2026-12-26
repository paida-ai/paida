//! Dual-backend Rune `Compositor<Studio>` driving the 3D Director Stage
//! viewport and Picture-in-Picture preview on both GPU (`rune::wgpu`) and CPU
//! (`CpuFirst::Only` / `PAIDA_CPU_PREVIEW=1`) paths, with zero overhead when closed.
mod gizmo;
use super::gpu::StageGpuRenderer;
use super::gpu_lines::GizmoGeometry;
use crate::studio::Studio;
use paida_core::stage3d::{CpuRasterScratch, RenderOptions, render_frame_into};
use paida_feature_stage3d::{STAGE_MAIN_SLOT, STAGE_PIP_SLOT, ViewMode};
use rune::compose::{CacheTrim, Compositor, CpuFrame, Frame};
use std::collections::HashMap;

#[derive(Default)]
struct CpuSlotCache {
    key: (u64, u64),
    width: u32,
    height: u32,
    scratch: CpuRasterScratch,
    gizmo: GizmoGeometry,
}

fn cpu_size(width: f32, height: f32, scale: f32) -> (u32, u32) {
    // Fit both limits with the same factor so blitting back to the slot preserves
    // the camera projection used by the logical pointer and label coordinates.
    let scale = if scale > 1.25 { scale * 0.65 } else { scale };
    let fit = scale.min(1280.0 / width).min(960.0 / height);
    (
        ((width * fit).round() as u32).clamp(16, 1280),
        ((height * fit).round() as u32).clamp(16, 960),
    )
}

#[derive(Default)]
pub struct StageCompositor {
    gpu: StageGpuRenderer,
    cpu_slots: HashMap<u32, CpuSlotCache>,
    x_lut_scratch: Vec<usize>,
    active_last_frame: bool,
    playing_or_roaming: bool,
}

impl Compositor<Studio> for StageCompositor {
    fn supports_cpu(&self) -> bool {
        true
    }

    fn animating(&self) -> bool {
        self.playing_or_roaming
    }

    fn draws_own(&self) -> bool {
        self.active_last_frame
    }

    fn release_gpu(&mut self) {
        self.gpu.release_gpu();
    }

    fn trim_caches(&mut self, trim: CacheTrim) -> bool {
        match trim {
            CacheTrim::Rest { all: true } | CacheTrim::MemoryWarning { .. } => {
                self.cpu_slots.clear();
                self.x_lut_scratch.clear();
                self.gpu.trim_targets()
            }
            CacheTrim::Rest { all: false } | CacheTrim::Active => {
                if !self.active_last_frame {
                    self.cpu_slots.clear();
                    self.x_lut_scratch.clear();
                    return self.gpu.trim_targets();
                }
                false
            }
            _ => false,
        }
    }

    fn render(&mut self, f: &mut Frame<'_, Studio>) {
        let open = f.rt.state.stage3d.is_open();
        self.playing_or_roaming = f.rt.state.stage3d.ui.needs_continuous_frames();
        if !open {
            self.active_last_frame = false;
            f.draw_ui();
            return;
        }

        let main_slot = f.effect_slot(STAGE_MAIN_SLOT).map(|s| (s.rect, s.scale));
        let pip_slot = f.effect_slot(STAGE_PIP_SLOT).map(|s| (s.rect, s.scale));

        if main_slot.is_none() && pip_slot.is_none() {
            self.active_last_frame = false;
            f.draw_ui();
            return;
        }
        self.active_last_frame = true;

        let device_key = f.device_key();
        let target_size = f.size;

        if let (Some(scene), Some(eval)) = (
            f.rt.state.stage3d.scene.as_ref(),
            f.rt.state.stage3d.eval_frame(),
        ) {
            let ui = &f.rt.state.stage3d.ui;
            let models = &f.rt.state.stage3d.models_cache;
            let bg =
                f.rt.state
                    .stage3d
                    .bg_cache
                    .as_ref()
                    .map(|(v, _, img)| (*v, img));
            let scene_ver = f.rt.state.stage3d.render_version;
            let view_ver = f.rt.state.stage3d.view_version;

            if let Some((rect, scale)) = main_slot {
                let w = (rect[2] * scale).round().max(16.0) as u32;
                let h = (rect[3] * scale).round().max(16.0) as u32;
                self.gpu.prepare_slot(
                    device_key,
                    f.device,
                    f.queue,
                    f.encoder,
                    STAGE_MAIN_SLOT,
                    w,
                    h,
                    scene_ver,
                    view_ver,
                    scene,
                    &eval,
                    ui,
                    models,
                    bg,
                );
            }
            if let Some((rect, scale)) = pip_slot {
                let w = (rect[2] * scale).round().max(16.0) as u32;
                let h = (rect[3] * scale).round().max(16.0) as u32;
                self.gpu.prepare_slot(
                    device_key,
                    f.device,
                    f.queue,
                    f.encoder,
                    STAGE_PIP_SLOT,
                    w,
                    h,
                    scene_ver,
                    view_ver,
                    scene,
                    &eval,
                    ui,
                    models,
                    bg,
                );
            }
        }

        let device = f.device;
        let queue = f.queue;
        let clear = f.rt.clear_color();
        f.prepare_ui();
        let gpu = &mut self.gpu;
        f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site| {
            gpu.blit_slot(device, queue, pass, site, target_size);
        });
    }

    fn render_cpu(&mut self, f: &mut CpuFrame<'_, Studio>) {
        let open = f.rt.state.stage3d.is_open();
        self.playing_or_roaming = f.rt.state.stage3d.ui.needs_continuous_frames();
        if !open {
            self.active_last_frame = false;
            let _ = f.draw_ui();
            return;
        }

        let main_slot = f.effect_slot(STAGE_MAIN_SLOT).map(|s| (s.rect, s.scale));
        let pip_slot = f.effect_slot(STAGE_PIP_SLOT).map(|s| (s.rect, s.scale));

        if main_slot.is_none() && pip_slot.is_none() {
            self.active_last_frame = false;
            let _ = f.draw_ui();
            return;
        }
        self.active_last_frame = true;

        if let Some(scene) = f.rt.state.stage3d.scene.as_ref() {
            let ui = &f.rt.state.stage3d.ui;
            let models = &f.rt.state.stage3d.models_cache;
            let bg = f.rt.state.stage3d.bg_cache.as_ref().map(|(_, _, img)| img);
            let scene_ver = f.rt.state.stage3d.render_version;
            let view_ver = f.rt.state.stage3d.view_version;

            for (mark, slot_opt, is_pip) in [
                (STAGE_MAIN_SLOT, main_slot, false),
                (STAGE_PIP_SLOT, pip_slot, true),
            ] {
                let Some((rect, scale)) = slot_opt else {
                    continue;
                };
                let (w, h) = cpu_size(rect[2], rect[3], scale);
                let key = if is_pip {
                    (scene_ver, 0)
                } else {
                    (scene_ver, view_ver)
                };

                let slot = self.cpu_slots.entry(mark).or_default();
                if slot.key != key || slot.width != w || slot.height != h {
                    let use_dir = !is_pip && ui.view_mode != ViewMode::Camera;
                    // Zero-allocation direct-BGRA fused-band render (skips pick_ids & swizzle!)
                    let meta = render_frame_into(
                        scene,
                        &RenderOptions {
                            width: w,
                            height: h,
                            frame: ui.current_frame,
                            camera_id: if use_dir {
                                None
                            } else {
                                ui.active_camera_id.clone()
                            },
                            use_director_view: use_dir,
                            selected_id: if is_pip {
                                None
                            } else {
                                ui.selected_entity.clone()
                            },
                            show_grid: ui.show_grid && scene.environment.ground_visible,
                            show_overlays: !is_pip,
                            show_cameras: !is_pip && use_dir && ui.show_cameras,
                            low_lod: false,
                        },
                        models,
                        bg,
                        &mut slot.scratch,
                        true,
                        false,
                    );
                    gizmo::draw(slot, mark, &f.rt.state.stage3d, &meta);
                    slot.key = key;
                    slot.width = w;
                    slot.height = h;
                }
            }
        }

        let cpu_slots = &self.cpu_slots;
        let x_lut = &mut self.x_lut_scratch;
        let _ = f.draw_ui_with(&mut |site| {
            let Some(cached) = cpu_slots.get(&site.mark) else {
                return;
            };
            let [sx, sy, sw, sh] = site.scissor;
            if sw == 0 || sh == 0 || site.instance.rect[2] <= 0.0 || site.instance.rect[3] <= 0.0 {
                return;
            }
            let ox = site.instance.rect[0] - site.origin[0];
            let oy = site.instance.rect[1] - site.origin[1];
            let dst_w = site.instance.rect[2].max(1.0);
            let dst_h = site.instance.rect[3].max(1.0);
            let rx0 = (ox.floor().max(0.0) as u32).max(sx);
            let ry0 = (oy.floor().max(0.0) as u32).max(sy);
            let rx1 = ((ox + dst_w).ceil().max(0.0) as u32).min(sx + sw);
            let ry1 = ((oy + dst_h).ceil().max(0.0) as u32).min(sy + sh);
            if rx0 >= rx1 || ry0 >= ry1 {
                return;
            }
            let src_w = cached.width as usize;
            let src_h = cached.height as usize;
            let raw = &cached.scratch.color;
            let inv_w = (src_w as f32) / dst_w;
            let inv_h = (src_h as f32) / dst_h;
            let col_start = (rx0 - sx) as usize * 4;
            let col_len = (rx1 - rx0) as usize * 4;
            let one_to_one = (dst_w.round() as usize) == src_w && (dst_h.round() as usize) == src_h;
            if one_to_one {
                let src_x0 =
                    ((rx0 as f32 - ox).round().max(0.0) as usize).min(src_w.saturating_sub(1)) * 4;
                for py in ry0..ry1 {
                    let Some(dst_row) = site.target.row_mut(py) else {
                        continue;
                    };
                    let src_y = ((py as f32 - oy).round().max(0.0) as usize).min(src_h - 1);
                    let s0 = src_y * src_w * 4 + src_x0;
                    if s0 + col_len <= raw.len() {
                        dst_row[col_start..col_start + col_len]
                            .copy_from_slice(&raw[s0..s0 + col_len]);
                    }
                }
                return;
            }
            x_lut.clear();
            x_lut.extend((rx0..rx1).map(|px| {
                ((((px as f32 - ox) * inv_w) as isize).clamp(0, (src_w - 1) as isize) as usize) * 4
            }));
            for py in ry0..ry1 {
                let Some(dst_row) = site.target.row_mut(py) else {
                    continue;
                };
                let dst_slice = &mut dst_row[col_start..col_start + col_len];
                let src_y =
                    (((py as f32 - oy) * inv_h) as isize).clamp(0, (src_h - 1) as isize) as usize;
                let row_off = src_y * src_w * 4;
                for (dst_px, &sx_off) in dst_slice.chunks_exact_mut(4).zip(x_lut.iter()) {
                    let s = row_off + sx_off;
                    dst_px.copy_from_slice(&raw[s..s + 4]);
                }
            }
        });
    }
}
