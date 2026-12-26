//! Native `rune::wgpu` 3D offscreen renderer (Metal on macOS, DX12 on Windows,
//! Vulkan on Linux) with persistent buffer/bind-group reuse, geometry-key caching
//! (zero mesh rebuild on orbit/pan/zoom), and clean `release_gpu`/`trim_caches`.
use super::{
    gpu_buffers::{
        BgGpuTexture, GeomKey, GridKey, Pipelines, SlotTarget, create_sky_bg, create_slot_target,
        upload_rgba_texture, write_f32_buf,
    },
    gpu_lines::{
        GizmoGeometry, PackedMeshes, build_gizmo_geometry, build_grid_lines,
        build_overlay_lines_into, pack_render_scene_into,
    },
    pick::{ViewportCamera, resolve_camera, resolve_pip_camera},
};
use paida_core::stage3d::{
    BackgroundMode, EvaluatedFrame, LoadedGlb, StageScene, build_render_scene, evaluate_frame,
};
use paida_feature_stage3d::{STAGE_MAIN_SLOT, STAGE_PIP_SLOT, StageEditorState, ViewMode};
use rune::compose::DeviceKey;
use rune::render::EffectSite;
use rune::wgpu;
use std::collections::HashMap;
use std::path::PathBuf;

pub struct StageGpuRenderer {
    device_key: Option<DeviceKey>,
    pipes: Option<Pipelines>,
    slots: HashMap<u32, SlotTarget>,
    bg_tex: Option<BgGpuTexture>,
    packed: PackedMeshes,
    gizmo: GizmoGeometry,
    lines_scratch: Vec<f32>,
    scratch: Vec<u8>,
}

impl Default for StageGpuRenderer {
    fn default() -> Self {
        Self {
            device_key: None,
            pipes: None,
            slots: HashMap::new(),
            bg_tex: None,
            packed: PackedMeshes::default(),
            gizmo: GizmoGeometry::default(),
            lines_scratch: Vec::with_capacity(4096),
            scratch: Vec::with_capacity(64 * 1024),
        }
    }
}

impl StageGpuRenderer {
    pub fn release_gpu(&mut self) {
        self.slots.clear();
        self.bg_tex = None;
        self.pipes = None;
        self.device_key = None;
    }

    pub fn trim_targets(&mut self) -> bool {
        let had = !self.slots.is_empty() || self.bg_tex.is_some();
        self.slots.clear();
        self.bg_tex = None;
        had
    }

    fn ensure_device(&mut self, key: DeviceKey, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.device_key != Some(key) || self.pipes.is_none() {
            self.release_gpu();
            self.pipes = Some(Pipelines::new(device, queue));
            self.device_key = Some(key);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare_slot(
        &mut self,
        device_key: DeviceKey,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        mark: u32,
        width: u32,
        height: u32,
        scene_version: u64,
        view_version: u64,
        scene: &StageScene,
        eval: &EvaluatedFrame,
        ui: &StageEditorState,
        models: &HashMap<PathBuf, LoadedGlb>,
        bg_image: Option<(u64, &paida_core::imagery::RgbaImage)>,
    ) {
        let width = width.clamp(16, 3840);
        let height = height.clamp(16, 3840);
        self.ensure_device(device_key, device, queue);

        if let Some((bg_ver, img)) = bg_image {
            if self.bg_tex.as_ref().is_none_or(|b| b.version != bg_ver) {
                self.bg_tex = Some(upload_rgba_texture(
                    device,
                    queue,
                    img.width(),
                    img.height(),
                    img.as_raw(),
                    bg_ver,
                ));
            }
        } else {
            self.bg_tex = None;
        }

        let is_pip = mark == STAGE_PIP_SLOT;
        let render_key = if is_pip {
            (scene_version, 0)
        } else {
            (scene_version, view_version)
        };

        let needs_alloc = self
            .slots
            .get(&mark)
            .is_none_or(|s| s.width != width || s.height != height);
        if needs_alloc {
            let pipes = self.pipes.as_ref().unwrap();
            let target = create_slot_target(device, pipes, width, height, self.bg_tex.as_ref());
            self.slots.insert(mark, target);
        }

        let target = self.slots.get_mut(&mark).unwrap();
        if target.rendered_key == render_key {
            return;
        }
        target.rendered_key = render_key;

        let pipes = self.pipes.as_ref().unwrap();
        let cur_bg_ver = self.bg_tex.as_ref().map_or(0, |b| b.version);
        if target.sky_bg_ver != cur_bg_ver {
            let bg_view = self
                .bg_tex
                .as_ref()
                .map_or(&pipes.fallback_tex.view, |b| &b.view);
            target.sky_bg = create_sky_bg(device, pipes, &target.sky_ubuf, bg_view);
            target.sky_bg_ver = cur_bg_ver;
        }

        let aspect = width as f32 / height as f32;
        let cam = if is_pip {
            resolve_pip_camera(scene, eval, ui.active_camera_id.as_deref(), aspect)
        } else {
            resolve_camera(
                scene,
                eval,
                ui.view_mode,
                ui.active_camera_id.as_deref(),
                aspect,
            )
        };
        let show_cameras = !is_pip && ui.view_mode != ViewMode::Camera && ui.show_cameras;
        // Show studio ground grid inside PiP as well, matching Jimeng `jm_deep_10_static_actor_selected.png`
        let show_grid = ui.show_grid && scene.environment.ground_visible;
        let show_overlays = !is_pip;
        let show_skel = !is_pip && (ui.show_skeleton || ui.is_pose_mode());
        let selected = if is_pip {
            None
        } else {
            ui.selected_entity.clone()
        };

        let next_grid = GridKey {
            show_grid,
            ground_height_bits: scene.environment.ground_height.to_bits(),
            ground_opacity_bits: scene.environment.ground_opacity.to_bits(),
        };
        if target.grid_key.as_ref() != Some(&next_grid) {
            if show_grid {
                build_grid_lines(
                    scene.environment.ground_height,
                    scene.environment.ground_opacity,
                    &mut self.lines_scratch,
                );
                target
                    .grid_vb
                    .upload_f32(device, queue, &self.lines_scratch, 7, &mut self.scratch);
            } else {
                target.grid_vb.count = 0;
            }
            target.grid_key = Some(next_grid);
        }

        let next_geom = GeomKey {
            scene_version,
            selected: selected.clone(),
            show_cameras,
            show_skeleton: show_skel,
            show_trajectories: show_overlays && ui.show_trajectories,
            show_height_guide: show_overlays && ui.show_height_guide,
            draft_len: if show_overlays {
                ui.drawing_trajectory.len()
            } else {
                0
            },
        };

        // Only rebuild & re-upload meshes/dynamic lines when scene geometry actually changed!
        // Orbit, pan, zoom, and roam skip 100% of mesh building and buffer uploads.
        if target.geom_key.as_ref() != Some(&next_geom) {
            let rscene = build_render_scene(scene, eval, models, selected.as_deref(), show_cameras);
            pack_render_scene_into(&rscene, &mut self.packed);
            target.norm_vb.upload_f32(
                device,
                queue,
                &self.packed.normal_verts,
                10,
                &mut self.scratch,
            );
            target.norm_ib.upload_u32(
                device,
                queue,
                &self.packed.normal_indices,
                &mut self.scratch,
            );
            target
                .sel_vb
                .upload_f32(device, queue, &self.packed.sel_verts, 10, &mut self.scratch);
            target
                .sel_ib
                .upload_u32(device, queue, &self.packed.sel_indices, &mut self.scratch);
            target.shadow_norm_count = self.packed.shadow_norm_count;
            target.shadow_sel_count = self.packed.shadow_sel_count;

            if show_overlays {
                build_overlay_lines_into(
                    scene,
                    eval,
                    next_geom.show_trajectories,
                    show_cameras,
                    show_skel,
                    next_geom.show_height_guide,
                    selected.as_deref(),
                    &ui.drawing_trajectory,
                    &mut self.lines_scratch,
                );
                target
                    .line_vb
                    .upload_f32(device, queue, &self.lines_scratch, 7, &mut self.scratch);
            } else {
                target.line_vb.count = 0;
            }
            target.geom_key = Some(next_geom);
        }

        // Gizmo is screen-distance-scaled to current camera
        if show_overlays && ui.view_mode == ViewMode::Director3D {
            build_gizmo_geometry(eval, cam, ui, &mut self.gizmo);
            target
                .gizmo_tri_vb
                .upload_f32(device, queue, &self.gizmo.tris, 7, &mut self.scratch);
            target
                .gizmo_line_vb
                .upload_f32(device, queue, &self.gizmo.lines, 7, &mut self.scratch);
        } else {
            target.gizmo_tri_vb.count = 0;
            target.gizmo_line_vb.count = 0;
        }

        // Update persistent uniform buffers in-place (zero allocations!)
        let bg_mode = match (scene.environment.bg_mode, self.bg_tex.is_some()) {
            (BackgroundMode::Image, true) => 1.0,
            (BackgroundMode::Panorama, true) => 2.0,
            _ => 0.0,
        };
        let bg_rgb = scene.environment.bg_color;
        let gr_rgb = scene.environment.ground_color;
        let gr_alpha = if scene.environment.ground_visible {
            scene.environment.ground_opacity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let sky_data = [
            cam.eye.x,
            cam.eye.y,
            cam.eye.z,
            bg_mode,
            cam.forward().x,
            cam.forward().y,
            cam.forward().z,
            cam.fov_deg.to_radians(),
            cam.right().x,
            cam.right().y,
            cam.right().z,
            cam.aspect,
            cam.up().x,
            cam.up().y,
            cam.up().z,
            0.0,
            bg_rgb[0] as f32 / 255.0,
            bg_rgb[1] as f32 / 255.0,
            bg_rgb[2] as f32 / 255.0,
            1.0,
            gr_rgb[0] as f32 / 255.0,
            gr_rgb[1] as f32 / 255.0,
            gr_rgb[2] as f32 / 255.0,
            gr_alpha,
        ];
        write_f32_buf(queue, &target.sky_ubuf, &sky_data, &mut self.scratch);

        let kd = scene.environment.key_light.direction();
        let ki = if scene.environment.key_light.enabled {
            scene.environment.key_light.intensity.clamp(0.0, 4.0)
        } else {
            0.0
        };
        let kc = scene.environment.key_light.color;
        let fd = scene.environment.fill_light.direction();
        let fi = if scene.environment.fill_light.enabled {
            scene.environment.fill_light.intensity.clamp(0.0, 3.0)
        } else {
            0.0
        };
        let fc = scene.environment.fill_light.color;
        let rd = scene.environment.rim_light.direction();
        let ri = if scene.environment.rim_light.enabled {
            scene.environment.rim_light.intensity.clamp(0.0, 3.0)
        } else {
            0.0
        };
        let exposure = scene.environment.exposure.clamp(0.4, 2.5);
        let vp_flat = cam.vp.cols.as_flattened();

        let mut mesh_u = [0.0f32; 44];
        mesh_u[..16].copy_from_slice(vp_flat);
        mesh_u[16..44].copy_from_slice(&[
            cam.eye.x,
            cam.eye.y,
            cam.eye.z,
            1.0,
            kd.x,
            kd.y,
            kd.z,
            ki,
            fd.x,
            fd.y,
            fd.z,
            fi,
            rd.x,
            rd.y,
            rd.z,
            ri,
            kc[0] as f32 / 255.0,
            kc[1] as f32 / 255.0,
            kc[2] as f32 / 255.0,
            exposure,
            fc[0] as f32 / 255.0,
            fc[1] as f32 / 255.0,
            fc[2] as f32 / 255.0,
            0.0,
            bg_rgb[0] as f32 / 255.0,
            bg_rgb[1] as f32 / 255.0,
            bg_rgb[2] as f32 / 255.0,
            1.0,
        ]);
        if target.norm_ib.count > 0 {
            write_f32_buf(queue, &target.mesh_ubuf_norm, &mesh_u, &mut self.scratch);
        }
        if target.sel_ib.count > 0 {
            mesh_u[39] = 1.0;
            write_f32_buf(queue, &target.mesh_ubuf_sel, &mesh_u, &mut self.scratch);
        }

        let draw_shadows = scene.environment.ground_visible
            && scene.environment.shadows_enabled
            && scene.environment.key_light.enabled
            && (target.shadow_norm_count > 0 || target.shadow_sel_count > 0);
        if draw_shadows {
            let mut shadow_u = [0.0f32; 24];
            shadow_u[..16].copy_from_slice(vp_flat);
            shadow_u[16..24].copy_from_slice(&[
                kd.x,
                kd.y,
                kd.z,
                scene.environment.ground_height,
                cam.target.x,
                cam.target.z,
                0.44,
                0.0,
            ]);
            write_f32_buf(queue, &target.shadow_ubuf, &shadow_u, &mut self.scratch);
        }

        let mut line_u = [0.0f32; 20];
        line_u[..16].copy_from_slice(vp_flat);
        line_u[16..20].copy_from_slice(&[cam.target.x, cam.target.y, cam.target.z, 1.0]);
        if target.grid_vb.count > 0 || target.line_vb.count > 0 {
            write_f32_buf(queue, &target.line_ubuf, &line_u, &mut self.scratch);
        }
        if target.gizmo_tri_vb.count > 0 || target.gizmo_line_vb.count > 0 {
            line_u[19] = 0.0;
            write_f32_buf(queue, &target.gizmo_ubuf, &line_u, &mut self.scratch);
        }

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("stage3d_offscreen_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: bg_rgb[0] as f64 / 255.0,
                        g: bg_rgb[1] as f64 / 255.0,
                        b: bg_rgb[2] as f64 / 255.0,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0),
                    store: wgpu::StoreOp::Discard,
                }),
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        pass.set_pipeline(&pipes.sky_pipe);
        pass.set_bind_group(0, &target.sky_bg, &[]);
        pass.draw(0..3, 0..1);

        // Floor grid draws before cast shadows and solid meshes so shadows darken the grid
        // naturally and mannequin feet never z-fight with ground gridlines.
        if let Some(gb) = target.grid_vb.buffer() {
            pass.set_pipeline(&pipes.line_pipe);
            pass.set_bind_group(0, &target.line_bg, &[]);
            pass.set_vertex_buffer(0, gb.slice(..));
            pass.draw(0..target.grid_vb.count, 0..1);
        }

        // Stencil-masked directional planar floor shadows (0 overlap artifacts, 0 extra buffers)
        if draw_shadows {
            pass.set_pipeline(&pipes.shadow_pipe);
            pass.set_stencil_reference(0);
            pass.set_bind_group(0, &target.shadow_bg, &[]);
            if target.shadow_norm_count > 0
                && let (Some(vb), Some(ib)) = (target.norm_vb.buffer(), target.norm_ib.buffer())
            {
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..target.shadow_norm_count, 0, 0..1);
            }
            if target.shadow_sel_count > 0
                && let (Some(vb), Some(ib)) = (target.sel_vb.buffer(), target.sel_ib.buffer())
            {
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..target.shadow_sel_count, 0, 0..1);
            }
        }

        pass.set_pipeline(&pipes.mesh_pipe);
        if let (Some(vb), Some(ib)) = (target.norm_vb.buffer(), target.norm_ib.buffer()) {
            pass.set_bind_group(0, &target.mesh_bg_norm, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..target.norm_ib.count, 0, 0..1);
        }
        if let (Some(vb), Some(ib)) = (target.sel_vb.buffer(), target.sel_ib.buffer()) {
            pass.set_bind_group(0, &target.mesh_bg_sel, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..target.sel_ib.count, 0, 0..1);
        }

        if let Some(lb) = target.line_vb.buffer() {
            pass.set_pipeline(&pipes.line_pipe);
            pass.set_bind_group(0, &target.line_bg, &[]);
            pass.set_vertex_buffer(0, lb.slice(..));
            pass.draw(0..target.line_vb.count, 0..1);
        }

        if let Some(gtb) = target.gizmo_tri_vb.buffer() {
            pass.set_pipeline(&pipes.gizmo_mesh_pipe);
            pass.set_bind_group(0, &target.gizmo_bg, &[]);
            pass.set_vertex_buffer(0, gtb.slice(..));
            pass.draw(0..target.gizmo_tri_vb.count, 0..1);
        }
        if let Some(glb) = target.gizmo_line_vb.buffer() {
            pass.set_pipeline(&pipes.gizmo_line_pipe);
            pass.set_bind_group(0, &target.gizmo_bg, &[]);
            pass.set_vertex_buffer(0, glb.slice(..));
            pass.draw(0..target.gizmo_line_vb.count, 0..1);
        }
    }

    pub fn blit_slot(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pass: &mut wgpu::RenderPass<'_>,
        site: &EffectSite<'_>,
        target_size: (u32, u32),
    ) {
        if !matches!(site.mark, STAGE_MAIN_SLOT | STAGE_PIP_SLOT) {
            return;
        }
        let Some(pipes) = self.pipes.as_mut() else {
            return;
        };
        let Some(slot) = self.slots.get(&site.mark) else {
            return;
        };
        let linearize = if site.srgb_blend {
            0.0
        } else if matches!(
            site.format,
            wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8UnormSrgb
        ) {
            1.0
        } else {
            0.0
        };
        let rx = site.instance.rect[0] - site.origin[0];
        let ry = site.instance.rect[1] - site.origin[1];
        let rw = site.instance.rect[2].max(1.0);
        let rh = site.instance.rect[3].max(1.0);
        let target_w = if site.size[0] > 0 {
            site.size[0] as f32
        } else {
            target_size.0 as f32
        };
        let target_h = if site.size[1] > 0 {
            site.size[1] as f32
        } else {
            target_size.1 as f32
        };
        let u = [rx, ry, rw, rh, target_w, target_h, site.opacity, linearize];
        write_f32_buf(queue, &slot.blit_uniform, &u, &mut self.scratch);
        let pipe = pipes.blit_pipeline(device, site.format);
        let [sx, sy, sw, sh] = site.scissor;
        if sw == 0 || sh == 0 {
            return;
        }
        pass.set_scissor_rect(sx, sy, sw, sh);
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, &slot.blit_bg, &[]);
        pass.draw(0..4, 0..1);
    }
}

pub fn viewport_camera_for(
    scene: &StageScene,
    ui: &StageEditorState,
    aspect: f32,
) -> ViewportCamera {
    let eval = evaluate_frame(scene, ui.current_frame);
    resolve_camera(
        scene,
        &eval,
        ui.view_mode,
        ui.active_camera_id.as_deref(),
        aspect,
    )
}
